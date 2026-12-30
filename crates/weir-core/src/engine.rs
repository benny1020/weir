//! Moves runs forward.
//!
//! One rule carries everything else: the result of a step and the move to the
//! next one are saved in the same transaction. Kill the app at any moment and
//! the database still says exactly what was finished.

use std::collections::{BTreeMap, HashMap};
use std::os::unix::fs::DirBuilderExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use anyhow::{Context as _, Result, bail};
use rusqlite::{Transaction, params};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::runtime::{Handle, RuntimeFlavor};
use tokio::sync::{OwnedSemaphorePermit, Semaphore, broadcast, mpsc};
use tokio_util::sync::CancellationToken;

use crate::address;
use crate::agents::{Scene, brings_in, is_test, steers_checks};
use crate::check::{carried, command_secrets, duration, http_secrets, with_defaults};
use crate::expr::{self, text};
use crate::ext::{self, Call, Extension, Waiting, call, split};
use crate::git;
use crate::model::*;
use crate::proc::{self, End, Job, Redact, Track};
use crate::prompt;
use crate::sandbox::{Room, Walls, expand};
use crate::secrets::{Secrets, refused};
use crate::store::{Store, after, now, row};
use crate::talk::Talk;
use crate::work::{self, Guard, Part, Work, inner};
use crate::ws::{Snapshot, Workspace};

/// Where a run stands. Saved with every step.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct State {
    pub at: usize,
    /// Steps left out because the change looked small.
    pub skipped: Vec<String>,
    /// Left-out steps that have to run after all, before `at`.
    pub late: Vec<String>,
    /// Steps that did so. They looked at a change that a later step had made, so they go with it.
    pub caught: Vec<String>,
    /// Files with the marks of a conflict in them, from when the base branch was brought in. Until they are resolved
    /// nothing goes past the step that has to do it.
    pub marked: Vec<String>,
    /// Agent runs up to this one were about code that has been thrown away.
    pub anew: i64,
    pub loops: BTreeMap<String, u32>,
    pub feedback: BTreeMap<String, Vec<String>>,
    /// Conversations that go on when a step is done again, by step and agent.
    pub resume: BTreeMap<String, BTreeMap<String, String>>,
    /// What people chose, handed to every later agent.
    pub choices: Vec<Value>,
    /// What a step that goes from one repository to the next has done so far, by step.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub parts: BTreeMap<String, Vec<Value>>,
    pub event: Value,
}
impl State {
    /// The step a run is at. None once all of them are over.
    pub fn here<'a>(&'a self, steps: &'a [Step]) -> Option<&'a str> {
        self.late.first().map(String::as_str).or_else(|| steps.get(self.at).map(|s| s.id.as_str()))
    }
}

pub enum Outcome {
    Done {
        output: Value,
        artifact: Option<Value>,
        failed: Option<String>,
    },
    Failed(String),
    Sleep(Waiting),
    Ask {
        questions: Value,
        artifact: Value,
    },
    Limit(String),
    /// Something on this computer has to be put right first, such as an expired sign-in.
    Fix(Value),
    Cancelled,
}

pub struct Options {
    pub home: PathBuf,
    pub data: PathBuf,
    pub secrets: Arc<dyn Secrets>,
    pub demo: Value,
    pub tick: Duration,
}

/// A command that the core runs itself, in the sandbox.
pub(crate) struct Line<'a> {
    pub cmd: &'a str,
    pub env: BTreeMap<String, String>,
    /// What must not be seen in what it prints.
    pub hide: Redact,
    pub minutes: f64,
    /// Whose line it is in the log.
    pub source: &'a str,
    /// The repository it runs in. The one that the work is about when nothing is said.
    pub part: Option<&'a Part<'a>>,
}
impl<'a> Line<'a> {
    pub fn new(cmd: &'a str, source: &'a str) -> Self {
        Line { cmd, env: BTreeMap::new(), hide: Redact::new([]), minutes: 15.0, source, part: None }
    }
}

/// What an entry of an extension is called with.
pub(crate) struct Ready {
    /// Its part of the pipeline, with the values of secrets that it names.
    pub config: Value,
    /// What is filled in once for the whole extension.
    pub settings: Obj,
    pub secrets: BTreeMap<String, String>,
    /// Takes the secrets out of whatever it says.
    pub hide: Redact,
}

pub struct Core {
    pub ws: Workspace,
    pub data: PathBuf,
    pub db: Store,
    pub bus: broadcast::Sender<Value>,
    pub secrets: Arc<dyn Secrets>,
    pub demo: Mutex<Value>,
    /// How many agents may work at the same time. Another number is another one: who sits on the old one stays there.
    seats: Mutex<(usize, Arc<Semaphore>)>,
    live: Mutex<HashMap<i64, CancellationToken>>,
    /// Answers that are being written, by message.
    talks: Mutex<HashMap<i64, Talk>>,
    /// One checkout is put back at a time.
    pub(crate) looks: tokio::sync::Mutex<()>,
    /// When people last talked about a run.
    pub(crate) quiet: Mutex<HashMap<i64, std::time::Instant>>,
    /// Pipelines that are deployed, by name and number.
    pub(crate) deployed: Mutex<HashMap<(String, i64), Arc<Snapshot>>>,
    /// Held while an approval is carried out.
    pub(crate) going_on: Mutex<()>,
    /// Triggers that are being asked right now.
    pub(crate) asking: Mutex<std::collections::HashSet<String>>,
    /// How often in a row a trigger could not be asked.
    pub(crate) failing: Mutex<HashMap<String, u32>>,
    logs: mpsc::UnboundedSender<(i64, i64, String, String)>,
    /// Held for as long as this process is the one that moves runs.
    lock: Mutex<Option<std::fs::File>>,
    max_runs: AtomicUsize,
    me: std::sync::Weak<Core>,
    awake: Mutex<Option<std::process::Child>>,
}

const CUT_OFF: &str = "This step was cut off while it was changing something outside. Check whether it went through.";

/// Lets the Mac sleep again when Weir goes away.
impl Drop for Core {
    fn drop(&mut self) {
        self.keep_awake(false)
    }
}

fn claim(path: &std::path::Path) -> Option<std::fs::File> {
    let f = std::fs::OpenOptions::new().create(true).truncate(false).write(true).open(path).ok()?;
    (unsafe { libc::flock(std::os::fd::AsRawFd::as_raw_fd(&f), libc::LOCK_EX | libc::LOCK_NB) } == 0).then_some(f)
}

/// Where the app keeps its runs and records.
pub const DATA: &str = "~/Library/Application Support/Weir";

/// How many bytes can still be written in a folder.
fn room_on_disk(dir: &Path) -> Option<u64> {
    use std::os::unix::ffi::OsStrExt;
    let path = std::ffi::CString::new(dir.as_os_str().as_bytes()).ok()?;
    let mut out = std::mem::MaybeUninit::<libc::statvfs>::zeroed();
    // SAFETY: the path ends in a zero, and `out` has the size that the call fills.
    let said = unsafe { libc::statvfs(path.as_ptr(), out.as_mut_ptr()) };
    if said != 0 {
        return None;
    }
    // SAFETY: the call has filled it.
    let s = unsafe { out.assume_init() };
    Some(u64::from(s.f_bavail) * s.f_frsize)
}

impl Core {
    pub fn open(o: Options) -> Result<Arc<Core>> {
        // What is in them is nobody else's business. A folder that is there already keeps the rights it has.
        for dir in [&o.home, &o.data] {
            std::fs::DirBuilder::new().recursive(true).mode(0o700).create(dir)?;
        }
        let ws = Workspace { home: o.home.canonicalize()? };
        let data = o.data.canonicalize()?;
        let db = Store::open(&data.join("weir.db"))?;
        let s = ws.settings().unwrap_or_default();
        let (tx, rx) = mpsc::unbounded_channel();
        let core = Arc::new_cyclic(|me| Core {
            me: me.clone(),
            awake: Mutex::new(None),
            ws,
            db,
            secrets: o.secrets,
            demo: Mutex::new(o.demo),
            bus: broadcast::channel(4096).0,
            seats: Mutex::new((0, Arc::new(Semaphore::new(1)))),
            live: Default::default(),
            talks: Default::default(),
            looks: Default::default(),
            quiet: Default::default(),
            deployed: Default::default(),
            going_on: Default::default(),
            asking: Default::default(),
            failing: Default::default(),
            logs: tx,
            lock: Mutex::new(claim(&data.join("engine.lock"))),
            max_runs: Default::default(),
            data,
        });
        core.make_room(&s);
        tokio::spawn(write_logs(Arc::downgrade(&core), rx));
        if core.leads() {
            core.recover()?;
            let roots = core.tree_roots();
            std::thread::spawn(move || roots.iter().for_each(|r| git::sweep(r)));
            // This program may be a newer one, or have moved since.
            if core.ws.home.join("weir.yml").exists() {
                let _ = core.write_guide().and_then(|_| core.install_bundled());
            }
        }
        let c = Arc::downgrade(&core);
        tokio::spawn(async move {
            loop {
                tokio::time::sleep(o.tick).await;
                let Some(c) = c.upgrade() else { return };
                match c.take_over().and_then(|leads| if leads { c.tick() } else { Ok(()) }) {
                    Ok(()) => {}
                    Err(e) => c.say(json!({"type": "problem", "text": format!("{e:#}")})),
                }
                let busy = !c.live().is_empty();
                c.keep_awake(busy);
            }
        });
        Ok(core)
    }

    /// While agents work the Mac does not fall asleep on its own. The display may still turn off.
    fn keep_awake(&self, on: bool) {
        let mut held = self.awake.lock().unwrap_or_else(|e| e.into_inner());
        if on == held.is_some() || !cfg!(target_os = "macos") {
            return;
        }
        match held.take() {
            Some(mut c) => {
                let _ = c.kill();
                let _ = c.wait();
            }
            None => {
                *held = std::process::Command::new("/usr/bin/caffeinate")
                    .args(["-i", "-w", &std::process::id().to_string()])
                    .stdin(std::process::Stdio::null())
                    .stdout(std::process::Stdio::null())
                    .stderr(std::process::Stdio::null())
                    .spawn()
                    .ok()
            }
        }
    }

    /// Whether this process moves runs. Another one only adds to the queue.
    pub fn leads(&self) -> bool {
        self.lock.lock().unwrap_or_else(|e| e.into_inner()).is_some()
    }
    /// Takes the place of another Weir that moved the runs and is gone now.
    fn take_over(&self) -> Result<bool> {
        if self.leads() {
            return Ok(true);
        }
        let Some(f) = claim(&self.data.join("engine.lock")) else { return Ok(false) };
        *self.lock.lock().unwrap_or_else(|e| e.into_inner()) = Some(f);
        self.recover()?;
        self.say(json!({"type": "all"}));
        Ok(true)
    }
    pub fn say(&self, v: Value) {
        let _ = self.bus.send(v);
    }
    pub(crate) fn note(&self, run: i64, sr: i64, source: &str, line: String) {
        let _ = self.logs.send((run, sr, source.into(), line));
    }
    fn live(&self) -> std::sync::MutexGuard<'_, HashMap<i64, CancellationToken>> {
        self.live.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// How much goes on at the same time, as the settings say now.
    pub(crate) fn make_room(&self, s: &Settings) {
        self.max_runs.store(s.max_runs.unwrap_or(4).clamp(1, 32), Relaxed);
        let many = s.max_agents.unwrap_or(4).clamp(1, 32);
        let mut seats = self.seats.lock().unwrap_or_else(|e| e.into_inner());
        // The ones who wait for a seat keep their place, unless there is another number of them now.
        if seats.0 != many {
            *seats = (many, Arc::new(Semaphore::new(many)))
        }
    }
    /// A seat for one agent, as soon as there is one.
    pub(crate) async fn seat(&self) -> Result<OwnedSemaphorePermit> {
        let seats = self.seats.lock().unwrap_or_else(|e| e.into_inner()).1.clone();
        Ok(seats.acquire_owned().await?)
    }

    pub(crate) fn talks(&self) -> std::sync::MutexGuard<'_, HashMap<i64, Talk>> {
        self.talks.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Remember each child process, so that the next start can end what a crash left behind.
    pub(crate) fn track(self: &Arc<Self>, sr: i64) -> Track {
        let core = Arc::downgrade(self);
        Arc::new(move |pgid, up| {
            let Some(c) = core.upgrade() else { return };
            let _ = if up {
                c.db.exec(
                    "INSERT OR REPLACE INTO children(pgid, started, step_run_id) VALUES(?1, ?2, ?3)",
                    params![pgid, proc::started(pgid), sr],
                )
            } else {
                c.db.exec("DELETE FROM children WHERE pgid = ?1", [pgid])
            };
        })
    }

    /// After a crash: end leftover processes, then decide step by step what is known.
    fn recover(&self) -> Result<()> {
        for c in self.db.rows("SELECT * FROM children", [])? {
            let pgid = c["pgid"].as_i64().unwrap_or(0) as i32;
            // The same number can belong to a new, unrelated program by now.
            if let (Some(was), Some(is)) = (c["started"].as_str(), proc::started(pgid))
                && was == is
            {
                proc::end_group(pgid)
            }
        }
        self.db.exec("DELETE FROM children", [])?;
        for s in self.db.rows(
            "SELECT s.*, r.snapshot, r.worktree, r.status AS run_status FROM step_runs s \
             JOIN runs r ON r.id = s.run_id WHERE s.status = 'running'",
            [],
        )? {
            let (run, sr) = (s["run_id"].as_i64().unwrap(), s["id"].as_i64().unwrap());
            let snap: Snapshot = serde_json::from_value(s["snapshot"].clone())?;
            let step = snap.pipeline.steps.iter().find(|x| x.id == s["step"].as_str().unwrap_or(""));
            let effect = step.is_some_and(|x| self.changes_outside(&snap, x));
            if let (Some(work), Some(sha), false) = (Work::there(&s, &snap), s["start_sha"].as_str(), effect) {
                let _ = work.reset(sha);
            }
            self.db.tx(|t| {
                t.execute(
                    "UPDATE step_runs SET status = ?2, error = 'the app closed while this step was running', \
                     ended_at = ?3 WHERE id = ?1",
                    params![sr, if effect { "unclear" } else { "interrupted" }, now()],
                )?;
                t.execute(
                    "UPDATE agent_runs SET status = 'interrupted', ended_at = ?2 WHERE step_run_id = ?1 \
                     AND status = 'running'",
                    params![sr, now()],
                )?;
                if effect && s["run_status"] == "running" {
                    open_wait(t, run, step.unwrap(), "unclear", self.cut_off(&snap, step.unwrap()), None)?;
                }
                Ok(())
            })?;
        }
        self.db.exec("UPDATE messages SET status = 'stopped' WHERE status = 'pending'", [])?;
        self.close_lost_looks();
        Ok(())
    }

    pub fn tick(self: &Arc<Self>) -> Result<()> {
        // Runs marked running that nobody is moving: after a restart, or a decision that came in late.
        let mut busy = 0;
        for r in self.db.rows("SELECT id FROM runs WHERE status = 'running'", [])? {
            busy += 1;
            self.drive(r["id"].as_i64().unwrap());
        }
        while busy < self.max_runs.load(Relaxed) {
            // The pipeline with the least going on comes first, so that one with a lot to do does not hold up the others.
            let next = self.db.row(
                "SELECT id FROM runs q WHERE status = 'queued' ORDER BY (SELECT count(*) FROM runs r \
                 WHERE r.status = 'running' AND r.pipeline = q.pipeline), id LIMIT 1",
                [],
            )?;
            let Some(id) = next.and_then(|r| r["id"].as_i64()) else { break };
            if self.db.exec("UPDATE runs SET status = 'running' WHERE id = ?1 AND status = 'queued'", [id])? == 1 {
                self.drive(id)
            }
            busy += 1;
        }
        for w in self.db.rows("SELECT id FROM waits WHERE status = 'approved' AND effective_at <= ?1", [now()])? {
            self.proceed(w["id"].as_i64().unwrap())?;
        }
        for s in self.db.rows(
            "SELECT s.id, s.run_id FROM step_runs s JOIN runs r ON r.id = s.run_id WHERE s.status = 'sleeping' \
             AND s.wake_at <= ?1 AND r.status = 'sleeping'",
            [now()],
        )? {
            let run = s["run_id"].as_i64().unwrap();
            self.db.exec("UPDATE runs SET status = 'running' WHERE id = ?1 AND status = 'sleeping'", [run])?;
            self.drive(run);
        }
        for w in self.db.rows(
            "SELECT w.id, w.run_id, w.kind, r.title FROM waits w JOIN runs r ON r.id = w.run_id \
             WHERE w.status = 'open' AND w.reminded = 0 AND w.due_at <= ?1",
            [after(chrono::Duration::hours(1))],
        )? {
            self.db.exec("UPDATE waits SET reminded = 1 WHERE id = ?1", [w["id"].as_i64()])?;
            self.notify("waiting", &w["title"], w["run_id"].as_i64().unwrap(), w["id"].as_i64(), "due");
        }
        self.close_looks();
        self.triggers()
    }

    /// Start moving a run in the background, once.
    pub fn drive(self: &Arc<Self>, run: i64) {
        if !self.leads() {
            return;
        }
        let token = CancellationToken::new();
        {
            let mut live = self.live();
            if live.contains_key(&run) {
                return;
            }
            live.insert(run, token.clone());
        }
        let core = self.clone();
        tokio::spawn(async move {
            let out = std::panic::AssertUnwindSafe(core.walk(run, &token));
            let out = futures_catch(out).await;
            if let Err(e) = out {
                let _ = core.db.tx(|t| {
                    t.execute(
                        "UPDATE step_runs SET status = 'failed', error = ?2, ended_at = ?3 WHERE run_id = ?1 \
                         AND status = 'running'",
                        params![run, format!("{e:#}"), now()],
                    )?;
                    t.execute(
                        "UPDATE runs SET status = 'failed', error = ?2, ended_at = ?3 WHERE id = ?1 \
                         AND status = 'running'",
                        params![run, format!("{e:#}"), now()],
                    )
                    .map_err(Into::into)
                });
            }
            core.live().remove(&run);
            core.changed(run);
        });
    }

    pub fn changed(&self, run: i64) {
        let Ok(Some(r)) = self.db.row("SELECT id, status, title FROM runs WHERE id = ?1", [run]) else { return };
        self.say(json!({"type": "run", "run": run, "status": r["status"]}));
        match r["status"].as_str() {
            Some("failed") => self.notify("failed", &r["title"], run, None, ""),
            Some("done") => self.notify("done", &r["title"], run, None, ""),
            _ => {}
        }
    }

    /// Tell people about a request, unless the run was stopped in the same moment.
    pub(crate) fn asked(&self, title: &Value, run: i64, wait: i64, what: &str) {
        if self.current_wait(run).is_ok_and(|w| w.is_some_and(|w| w["id"] == wait)) {
            self.notify("waiting", title, run, Some(wait), what)
        }
    }

    pub(crate) fn notify(&self, kind: &str, title: &Value, run: i64, wait: Option<i64>, what: &str) {
        let mut news = json!({"type": "notify", "kind": kind, "title": title, "run": run, "wait": wait, "what": what});
        // The window shows the desktop message, and leaves it out where a pipeline has turned that off.
        if let Ok((_, snap, _)) = self.run(run) {
            let to = &snap.pipeline.notify;
            news["desktop"] = (to.is_empty()
                || to.iter().any(|n| n.uses == "core/desktop" && (n.on.is_empty() || n.on.iter().any(|o| o == kind))))
            .into();
        }
        if let (true, Some(me)) = (self.leads(), self.me.upgrade()) {
            let news = news.clone();
            tokio::spawn(async move {
                if let Err(e) = me.deliver(&news).await {
                    me.say(json!({"type": "problem", "text": format!("{e:#}")}))
                }
            });
        }
        self.say(news);
    }

    pub fn run(&self, id: i64) -> Result<(Value, Snapshot, State)> {
        let r = self
            .db
            .row("SELECT * FROM runs WHERE id = ?1", [id])?
            .with_context(|| format!("run {id} does not exist"))?;
        let snap = serde_json::from_value(r["snapshot"].clone())?;
        let st = serde_json::from_value(r["state"].clone())?;
        Ok((r, snap, st))
    }

    async fn walk(self: &Arc<Self>, id: i64, token: &CancellationToken) -> Result<()> {
        loop {
            if token.is_cancelled() {
                return Ok(());
            }
            let (run, snap, mut st) = self.run(id)?;
            if run["status"] != "running" {
                return Ok(());
            }
            heavy(|| self.prepare_tree(&run, &snap, false))?;
            let (run, ..) = self.run(id)?;
            let steps = &snap.pipeline.steps;
            let idx = match st.late.first() {
                Some(l) => steps.iter().position(|s| &s.id == l).context("a step went missing")?,
                None => st.at,
            };
            let Some(step) = steps.get(idx) else { return self.finish(&run, &snap) };
            let ctx = self.values(&run, &snap, &st)?;
            if let (Some(w), true) = (&step.when, st.late.is_empty())
                && !expr::is_true(w, &ctx)?
            {
                if w.contains("change.small") {
                    st.skipped.push(step.id.clone())
                }
                st.at += 1;
                self.db.tx(|t| {
                    leave_out(t, id, step)?;
                    save_state(t, id, &st)
                })?;
                self.say(json!({"type": "run", "run": id}));
                continue;
            }
            match step.uses.as_str() {
                "core/approval" => {
                    if self.open_approval(&run, &snap, &mut st, step)? {
                        return Ok(());
                    }
                }
                "core/ask" => {
                    let question = text(&expr::fill_all(&step.with["question"], &ctx)?);
                    let options = step.with.get("options").cloned().unwrap_or(json!([]));
                    let q = json!([{"question": question, "options": options}]);
                    let w = self.db.tx(|t| open_wait(t, id, step, "question", json!({"questions": q}), None))?;
                    self.asked(&run["title"], id, w, "question");
                    return Ok(());
                }
                _ => {
                    if self.unclear(id, step)? {
                        return self.ask_whether_it_went(&run, &snap, step);
                    }
                    let open =
                        if self.changes_outside(&snap, step) { self.conflicts(&run, &snap, &st) } else { vec![] };
                    if !open.is_empty() {
                        let m = format!("The marks of a conflict are still in: {}", open.join(", "));
                        let w = self.db.tx(|t| open_wait(t, id, step, "failed", json!({"message": m}), None))?;
                        self.asked(&run["title"], id, w, "failed");
                        return Ok(());
                    }
                    if step.writes_code() && step.is_agent() && heavy(|| self.keep_up(&run, &snap, step, &mut st))? {
                        self.db.tx(|t| save_state(t, id, &st))?;
                        continue;
                    }
                    let sr = self.begin(&run, &snap, step)?;
                    self.say(json!({"type": "run", "run": id}));
                    let scene = Scene { run: &run, snap: &snap, st: &st, step, ctx: &ctx, sr, token };
                    let out = self.perform(&scene).await?;
                    if !self.settle(id, &snap, step, idx, sr, out)? {
                        return Ok(());
                    }
                }
            }
        }
    }

    /// Other people went on while this run was at work. When code is written again their newest is brought in, so that
    /// what is checked from here on is what would be merged. Some projects take nothing else. An agent cannot do that by
    /// itself. It is told where to look when the two do not go together.
    fn keep_up(&self, run: &Value, snap: &Snapshot, step: &Step, st: &mut State) -> Result<bool> {
        let id = run["id"].as_i64().unwrap();
        let (Some(work), Some(base)) = (Work::there(run, snap), work::base(run)) else { return Ok(false) };
        let before = self.db.row(
            "SELECT 1 AS yes FROM step_runs WHERE run_id = ?1 AND step = ?2 AND status != 'skipped' LIMIT 1",
            params![id, step.id],
        )?;
        if before.is_none() {
            return Ok(false);
        }
        let (mut now, mut marked) = (base.to_string(), vec![]);
        for p in work.parts() {
            let Ok(newest) = git::base(&p.home(), &p.repo.base) else { continue };
            if newest == p.at(&now)? || git::holds(&p.dir, &newest) {
                continue;
            }
            let message = format!("Merge {} into weir run {id}", p.repo.base);
            let Some(files) = git::bring_in(&p.dir, &newest, &message)? else { continue };
            now = work.with(&now, p, &newest)?;
            // One after the other, so that it is known how far this has come when the app closes.
            self.db.exec("UPDATE runs SET base_sha = ?2 WHERE id = ?1", params![id, now])?;
            if files.is_empty() {
                continue;
            }
            let files: Vec<String> = files.iter().map(|f| format!("{}{f}", p.front)).collect();
            st.feedback.entry(step.id.clone()).or_default().push(format!(
                "`{}` has moved on, and it conflicts with this change. Both are merged now, with the marks of the \
                 conflict (`<<<<<<<`, `=======`, `>>>>>>>`) in these files. Resolve them so that what both sides wanted \
                 holds:\n- {}",
                p.repo.base,
                files.join("\n- ")
            ));
            marked.extend(files)
        }
        if now == base {
            return Ok(false);
        }
        if !marked.is_empty() {
            st.marked = marked
        }
        Ok(true)
    }

    /// Whether this step was cut off while it was changing something outside, and nobody has said yet how that went.
    fn unclear(&self, run: i64, step: &Step) -> Result<bool> {
        let last = self.db.row(
            "SELECT status FROM step_runs WHERE run_id = ?1 AND step = ?2 AND stale = 0 ORDER BY id DESC LIMIT 1",
            params![run, step.id],
        )?;
        Ok(last.is_some_and(|l| l["status"] == "unclear"))
    }
    fn ask_whether_it_went(&self, run: &Value, snap: &Snapshot, step: &Step) -> Result<()> {
        let id = run["id"].as_i64().unwrap();
        let w = self.db.tx(|t| open_wait(t, id, step, "unclear", self.cut_off(snap, step), None))?;
        self.asked(&run["title"], id, w, "unclear");
        Ok(())
    }

    fn cut_off(&self, snap: &Snapshot, step: &Step) -> Value {
        // One yes cannot say how far it got in each repository.
        json!({"message": CUT_OFF, "each": !snap.along.is_empty() && self.of_host(snap, &step.uses)})
    }

    /// The newest commit of a run. Its branch may have been deleted after a merge, while the commits are still there.
    /// Before a step has ended that is where the run began, and there is none when the work is gone.
    pub(crate) fn work_left(&self, run: &Value, p: &Part) -> Result<Option<String>> {
        let repo = &p.home();
        if let Some(sha) = git::find(repo, &format!("refs/heads/{}", text(&run["branch"]))) {
            return Ok(Some(sha));
        }
        let ends = self.db.rows(
            "SELECT end_sha FROM step_runs WHERE run_id = ?1 AND end_sha IS NOT NULL ORDER BY stale, id DESC",
            [run["id"].as_i64()],
        )?;
        if ends.is_empty() {
            return Ok(work::base(run).and_then(|b| git::find(repo, p.at(b).ok()?)));
        }
        Ok(ends.iter().find_map(|r| git::find(repo, p.at(r["end_sha"].as_str()?).ok()?)))
    }

    /// Where a run works or would work. When nothing is left of its checkouts they come into the folder that is chosen
    /// now: the old one may be gone for good.
    pub(crate) fn place<'a>(&self, run: &Value, snap: &'a Snapshot) -> Option<Work<'a>> {
        Work::there(run, snap)
            .filter(|w| w.parts().iter().any(Part::is_there))
            .or_else(|| Work::fresh(run, snap, &self.trees()))
    }

    /// Every run works in its own checkouts. The user's folders are never touched. `afresh` does without the work so far.
    pub(crate) fn prepare_tree(&self, run: &Value, snap: &Snapshot, afresh: bool) -> Result<()> {
        let up = self.trees();
        let Some(work) = self.place(run, snap) else { return Ok(()) };
        // One that was put back only to be read is on no branch, and work goes onto the branch.
        let ready = |p: &Part| run["worktree"].is_string() && p.is_there() && !git::on_no_branch(&p.dir);
        if work.parts().iter().all(ready) {
            return Ok(());
        }
        std::fs::DirBuilder::new().recursive(true).mode(0o700).create(work.around())?;
        // A disk that fills up in the middle of a run breaks more than this run.
        if let Some(free) = room_on_disk(&up).filter(|free| *free < 1 << 30) {
            bail!("only {} MB are free where the checkouts are made. Make room, then try this again", free >> 20)
        }
        let begun = work::base(run);
        let base = match begun {
            Some(s) => s.to_string(),
            None => work.each(|p| git::base(&p.home(), &p.repo.base))?,
        };
        let branch = branch_of(run);
        for p in work.parts().iter().filter(|p| !ready(p)) {
            // A tree that was lost is rebuilt from the branch, which still has every commit.
            let from = match begun {
                None => p.at(&base)?.to_string(),
                Some(_) => match self.work_left(run, p)? {
                    Some(sha) => sha,
                    None if afresh => p.at(&base)?.to_string(),
                    None => bail!("the work of this run is gone from the repository. Start it over, or as new work"),
                },
            };
            self.check_out(p, &branch, &from)?
        }
        self.keep(run, &work, &branch, &base)
    }

    /// Files that nobody has resolved yet. They must not go anywhere.
    pub(crate) fn conflicts(&self, run: &Value, snap: &Snapshot, st: &State) -> Vec<String> {
        Work::there(run, snap).map_or(vec![], |w| w.unresolved(&st.marked))
    }

    /// The newest base branch of a repository, when all that this run has done in it is in there. It goes on from that:
    /// its own branch would conflict with the very same changes.
    pub(crate) fn merged(&self, run: &Value, p: &Part) -> Result<Option<String>> {
        let Some(base) = work::base(run) else { return Ok(None) };
        let (base, path) = (p.at(base)?, p.home());
        let fresh = git::fetch(&path, &p.repo.base);
        let (Some(work), Ok(newest)) = (self.work_left(run, p)?, git::newest(&path, &p.repo.base)) else {
            return Ok(None);
        };
        if work == base || newest == base {
            return Ok(None);
        }
        // Somebody may have changed the same lines since. Then the step that merged it knows better, as long as this is
        // really the newest state and not one from before the merge.
        let said = self.db.row(
            "SELECT 1 AS yes FROM step_runs m WHERE run_id = ?1 AND json_extract(output, '$.merged') = 1 AND NOT \
             EXISTS (SELECT 1 FROM step_runs c WHERE c.run_id = m.run_id AND c.id > m.id AND c.start_sha != c.end_sha)",
            [run["id"].as_i64()],
        )?;
        Ok(((fresh && said.is_some()) || git::contains(&path, &newest, &work)).then_some(newest))
    }

    /// Starts the branch of a run again in one repository, from another commit.
    pub(crate) fn renew(&self, run: &Value, work: &Work, p: &Part, from: &str) -> Result<()> {
        self.check_out(p, &branch_of(run), from)?;
        let base = work.with(work::base(run).unwrap_or(""), p, from)?;
        self.keep(run, work, &branch_of(run), &base)
    }

    fn check_out(&self, p: &Part, branch: &str, from: &str) -> Result<()> {
        // What is left of one that was only read, or that the app was closed over. Anything else in its place is not ours.
        if git::on_branch(&p.dir).is_some_and(|b| b.is_empty() || b == branch) {
            git::remove_worktree(&p.home(), &p.dir)
        }
        git::add_worktree(&p.home(), &p.dir, branch, from).map_err(|e| {
            if format!("{e:#}").contains("already") {
                return anyhow::anyhow!(
                    "the branch `{branch}` is open in another folder. Switch that folder to another branch first"
                );
            }
            e
        })
    }
    /// Writes down where a run works and what it began with.
    fn keep(&self, run: &Value, work: &Work, branch: &str, base: &str) -> Result<()> {
        self.db.exec(
            "UPDATE runs SET worktree = ?2, branch = ?3, base_sha = ?4 WHERE id = ?1",
            params![run["id"].as_i64(), work.dir().to_string_lossy(), branch, base],
        )?;
        Ok(())
    }

    /// Where programs start in a run.
    pub(crate) fn tree(&self, run: &Value) -> PathBuf {
        match work::dir(run) {
            Some(w) => w,
            None => {
                let own = |root: &PathBuf| root.join(format!("{}-plain", run["id"]));
                // It stays where it was made, wherever new ones are made by now.
                let there = self.tree_roots().iter().map(own).find(|d| d.exists());
                let d = there.unwrap_or_else(|| own(&self.trees()));
                let _ = std::fs::create_dir_all(&d);
                d
            }
        }
    }
    /// Where the checkouts of runs are made.
    pub(crate) fn trees(&self) -> PathBuf {
        // The file can be written by hand, or come from somebody else through Git.
        let chosen = self.ws.settings().map(|s| expand(&s.trees)).unwrap_or_default();
        if self.apart(&chosen) { chosen } else { self.own_trees() }
    }
    /// Where they are when nobody has chosen. `Application Support` has a space in it, and many scripts and build tools
    /// stumble over that, so the app keeps them beside it.
    pub(crate) fn own_trees(&self) -> PathBuf {
        if self.data == expand(DATA) { expand("~/.weir/trees") } else { self.data.join("trees") }
    }
    /// Whether a folder can be for checkouts alone: not around, and not in, what is Weir's own or holds programs. All of
    /// it is closed to every run.
    pub(crate) fn apart(&self, dir: &Path) -> bool {
        let mut own = crate::sandbox::programs();
        own.extend([self.ws.home.clone(), self.data.clone()]);
        dir == self.own_trees()
            || dir.is_absolute()
                && !expand("~/").starts_with(dir)
                && !own.iter().any(|p| p.starts_with(dir) || dir.starts_with(p))
    }
    /// The same, with every other place that still has one: somebody can choose another folder at any time.
    pub(crate) fn tree_roots(&self) -> Vec<PathBuf> {
        let mut out = vec![self.trees(), self.own_trees(), self.data.join("trees")];
        let there = self.db.rows("SELECT DISTINCT worktree FROM runs WHERE worktree IS NOT NULL", []);
        out.extend(there.unwrap_or_default().iter().filter_map(work::root));
        out.sort();
        out.dedup();
        out
    }
    /// The walls around an agent, which has one shell for all repositories of the run, or around a command that runs in
    /// one of them. What a person has opened for a repository is open to its own commands and not to those of another.
    pub(crate) fn walls(&self, run: &Value, snap: &Snapshot, only: Option<&Part>) -> Walls {
        let work = Work::there(run, snap);
        let parts = work.as_ref().map_or(&[][..], Work::parts);
        let first = only.map_or_else(|| self.tree(run), |p| p.dir.clone());
        let mut dirs = vec![first.clone()];
        dirs.extend(parts.iter().map(|p| p.dir.clone()).filter(|d| *d != first));
        let hide = ["weir.db", "weir.db-wal", "weir.db-shm", "engine.lock", "secrets.json", "token", "tmp"]
            .iter()
            .map(|f| self.data.join(f))
            .chain([self.ws.home.clone()])
            .chain(dirs.iter().map(|d| git::pin(d)))
            .collect();
        let named = |list: fn(&Repository) -> &Vec<String>| -> Vec<PathBuf> {
            let of = parts.iter().filter(|p| only.is_none_or(|o| o.id == p.id));
            of.flat_map(|p| list(p.repo)).map(|p| expand(p)).collect()
        };
        Walls {
            along: dirs[1..].to_vec(),
            trees: self.tree_roots(),
            hidden: hide,
            stores: dirs.iter().filter_map(|d| git::store(d)).collect(),
            given: dirs.iter().map(|d| git::given(d)).collect(),
            writable: named(|r| &r.writable),
            readable: named(|r| &r.readable),
            room: Some(self.room(run["id"].as_i64().unwrap_or(0)).open()),
            tree: first,
        }
    }
    pub(crate) fn room(&self, run: i64) -> Room {
        Room::of(&self.data, run)
    }

    fn begin(&self, run: &Value, snap: &Snapshot, step: &Step) -> Result<i64> {
        let id = run["id"].as_i64().unwrap();
        let sha = Work::there(run, snap).and_then(|w| w.head().ok());
        self.db.tx(|t| {
            // A sleeping step wakes up as the same attempt, so its idempotency key stays the same.
            if let Some(s) = row(
                t,
                "SELECT id FROM step_runs WHERE run_id = ?1 AND step = ?2 AND status = 'sleeping' AND stale = 0",
                params![id, step.id],
            )? {
                t.execute("UPDATE step_runs SET status = 'running', wake_at = NULL WHERE id = ?1", [s["id"].as_i64()])?;
                return Ok(s["id"].as_i64().unwrap());
            }
            let n: i64 = t.query_row(
                "SELECT count(*) FROM step_runs WHERE run_id = ?1 AND step = ?2 AND status != 'skipped'",
                params![id, step.id],
                |r| r.get(0),
            )?;
            t.execute(
                "INSERT INTO step_runs(run_id, step, attempt, status, start_sha, started_at) VALUES(?1, ?2, ?3, \
                 'running', ?4, ?5)",
                params![id, step.id, n + 1, sha, now()],
            )?;
            Ok(t.last_insert_rowid())
        })
    }

    /// What `${{ }}` can read.
    pub fn values(&self, run: &Value, snap: &Snapshot, st: &State) -> Result<Value> {
        let id = run["id"].as_i64().unwrap();
        let mut steps = serde_json::Map::new();
        for s in self.db.rows(
            "SELECT step, status, output, error FROM step_runs WHERE run_id = ?1 AND stale = 0 ORDER BY id",
            [id],
        )? {
            steps.insert(
                s["step"].as_str().unwrap().into(),
                json!({"status": s["status"], "output": s["output"], "error": s["error"]}),
            );
        }
        for a in self.artifacts(id)? {
            if let Some(s) = steps.get_mut(a["step"].as_str().unwrap()) {
                let mut d = a["data"].clone();
                if let (Some(m), Some(o)) = (d.as_object_mut(), s["output"].as_object()) {
                    for (k, v) in o {
                        m.entry(k.clone()).or_insert(v.clone());
                    }
                }
                s["output"] = d
            }
        }
        let repo = snap.repository.as_ref();
        let change = self.change(run, snap)?;
        let sha = Work::there(run, snap).and_then(|w| git::head(w.dir()).ok());
        let repository = repo.map(|r| self.about(r, snap.host.as_deref()));
        Ok(json!({
            "steps": steps,
            "inputs": run["inputs"],
            "event": st.event,
            "change": change,
            "run": {
                "id": id,
                "title": run["title"],
                "branch": run["branch"],
                "base": repo.map(|r| r.base.clone()),
                "sha": sha,
                "test": run["test"] == 1,
                "source": run["source"],
                "triggered": run["source"] != "manual",
            },
            "repository": repository,
        }))
    }

    /// `${{ repository.… }}` for one repository.
    pub(crate) fn about(&self, r: &Repository, host: Option<&str>) -> Value {
        // Runs from before there was a choice know only by looking.
        let host = host.map(str::to_string).or_else(|| self.ws.host_of(r).map(|x| x.manifest.name));
        let github = host.as_deref() == Some("github");
        json!({"name": r.name, "base": r.base, "commands": r.commands, "host": host, "github": github})
    }

    /// The newest valid version of each step's artifact.
    pub fn artifacts(&self, run: i64) -> Result<Vec<Value>> {
        self.db.rows(
            "SELECT * FROM artifacts a WHERE run_id = ?1 AND stale = 0 AND version = (SELECT max(version) \
             FROM artifacts b WHERE b.run_id = a.run_id AND b.step = a.step AND b.stale = 0) ORDER BY id",
            [run],
        )
    }

    /// How big the change is. The core works this out from the files, never an agent's word on it.
    pub fn change(&self, run: &Value, snap: &Snapshot) -> Result<Value> {
        let mut real = vec![];
        let rows = self
            .db
            .rows("SELECT step, status, stale, output FROM step_runs WHERE run_id = ?1", [run["id"].as_i64()])?;
        // Until code was written, only the plan can say what will change.
        let coded = rows.iter().any(|r| {
            r["stale"] == 0
                && r["status"] == "done"
                && snap.pipeline.steps.iter().any(|s| r["step"] == s.id.as_str() && s.writes_code())
        });
        if let (Some(work), Some(b), true) = (Work::there(run, snap), work::base(run), coded)
            && work.is_there()
        {
            real = work.changed(b)?;
        }
        // Documents a step saved are records of the work, not the work.
        let saved: Vec<&str> = rows.iter().filter_map(|r| r["output"]["saved"].as_str()).collect();
        real.retain(|c| !saved.contains(&c.path.as_str()));
        let wrote = !real.is_empty();
        let files: Vec<String> = if wrote {
            real.iter().map(|c| c.path.clone()).collect()
        } else {
            self.artifacts(run["id"].as_i64().unwrap())?
                .iter()
                .rev()
                .find_map(|a| {
                    a["data"]["files"]
                        .as_array()
                        .filter(|f| !f.is_empty())
                        .map(|f| f.iter().map(|x| text(&x["path"])).collect())
                })
                .unwrap_or_default()
        };
        let lines: u32 = real.iter().map(|c| c.size()).sum();
        // How much is in them, nobody can say.
        let binary: Vec<&String> = real.iter().filter(|c| c.binary).map(|c| &c.path).collect();
        let guard = self.guard(snap)?;
        let hit: Vec<&String> = files.iter().filter(|f| guard.is_match(f)).collect();
        // What two repositories need from each other is nothing small, however few lines it takes.
        let several = files.iter().any(|f| work::front(f) != work::front(&files[0]));
        let few = files.len() <= snap.settings.small_files.unwrap_or(3) && lines <= 200 && !several;
        // Work that nobody asked for by hand always takes the full path.
        let small = !files.is_empty() && few && hit.is_empty() && binary.is_empty() && run["source"] == "manual";
        // A small change to one of these can do a lot: what the checks do, whose code comes in, what a test expects.
        // New lines in a test are not among them.
        // A script can be called anything. So those that a command names count, and every other script of a shell.
        let commands = work::repositories(snap).flat_map(|(_, r)| r.commands.values().map(String::as_str));
        let runs = snap.pipeline.steps.iter().filter_map(|s| s.with.get("run").and_then(Value::as_str));
        let called: Vec<&str> = commands.chain(runs).flat_map(|c| c.split([' ', '\n', ';', '"', '\'', '='])).collect();
        let script = |f: &str| {
            [".sh", ".bash", ".zsh"].iter().any(|end| f.ends_with(end))
                || called.iter().any(|c| c.strip_prefix("./").unwrap_or(c) == f)
        };
        let steers = files.iter().map(|f| inner(f)).any(|f| steers_checks(f) || brings_in(f) || script(f))
            || real.iter().any(|c| c.removed > 0 && is_test(inner(&c.path)));
        let risk = if !hit.is_empty() || !binary.is_empty() || lines > 800 {
            "high"
        } else if few && !files.is_empty() && !steers {
            "low"
        } else {
            "medium"
        };
        Ok(json!({
            "files": files,
            "lines": lines,
            "protected": hit,
            "binary": binary,
            "small": small,
            "risk": risk,
            "actual": wrote,
        }))
    }

    /// The files that need a closer look, in every repository of a run.
    pub fn guard(&self, snap: &Snapshot) -> Result<Guard> {
        let one = |(front, r): (String, &Repository)| Ok((front, git::globs(&self.protected(snap, Some(r)))?));
        let mut all = work::repositories(snap).map(one).collect::<Result<Vec<_>>>()?;
        if all.is_empty() {
            all.push((String::new(), git::globs(&self.protected(snap, None))?))
        }
        Ok(Guard(all))
    }
    fn protected(&self, snap: &Snapshot, repo: Option<&Repository>) -> Vec<String> {
        let mut v: Vec<String> = [
            ".claude/**",
            ".codex/**",
            "**/CLAUDE.md",
            "**/AGENTS.md",
            ".github/workflows/**",
            ".gitlab-ci.yml",
            // They decide what Git shows and where else it gets code from.
            "**/.gitattributes",
            "**/.gitmodules",
            "**/.env",
            "**/.env.*",
        ]
        .map(String::from)
        .into();
        v.extend(snap.settings.protected.clone());
        v.extend(repo.iter().flat_map(|r| r.protected.clone()));
        v
    }

    pub fn changes_outside(&self, snap: &Snapshot, step: &Step) -> bool {
        match step.uses.as_str() {
            "core/http" => step
                .with
                .get("method")
                .and_then(Value::as_str)
                .is_some_and(|m| !["GET", "HEAD"].contains(&m.to_uppercase().as_str())),
            u if u.starts_with("core/") => false,
            u => split(u)
                .and_then(|(x, e)| {
                    self.ws.extension(x, snap.ext.get(x)?).ok()?.entry(e).map(|(_, e)| e.changes_outside)
                })
                .unwrap_or(true),
        }
    }

    async fn perform(self: &Arc<Self>, s: &Scene<'_>) -> Result<Outcome> {
        let Scene { run, snap, step, ctx, sr, token, .. } = *s;
        let id = run["id"].as_i64().unwrap();
        let out = match step.uses.as_str() {
            "core/agent" => self.agents_step(s).await?,
            "core/command" => {
                // As they are written in the step, whatever the values that were filled in say.
                if let Some(why) = command_secrets(&step.with).into_iter().next() {
                    return Ok(Outcome::Failed(why));
                }
                let mut secrets = BTreeMap::new();
                for (k, name) in carried(&step.with).unwrap_or_default() {
                    let Some(v) = self.secrets.get(name) else {
                        return Ok(Outcome::Failed(format!("secret `{name}` is not saved")));
                    };
                    secrets.insert(k.to_string(), v);
                }
                let work = Work::there(run, snap);
                let written = step.with["run"].as_str().unwrap_or("");
                let mut said = vec![];
                let mut out = Outcome::Cancelled;
                for place in self.places(work.as_ref(), ctx, written) {
                    let cmd = &place.fill(written)?;
                    let mut env = secrets.clone();
                    for (k, v) in step.with.get("env").and_then(Value::as_object).into_iter().flatten() {
                        env.insert(k.clone(), text(&expr::fill_all(v, &place.ctx)?));
                    }
                    let line = Line {
                        env,
                        hide: Redact::new(secrets.values().cloned()),
                        minutes: step.limits.as_ref().and_then(|l| l.minutes).unwrap_or(30.0),
                        part: place.part,
                        ..Line::new(cmd, "command")
                    };
                    let (end, tail) = self.command(run, snap, line, sr, token).await?;
                    said.push(place.under(&tail));
                    let all = said.join("\n\n");
                    out = match end {
                        End::Cancelled => Outcome::Cancelled,
                        End::Exit(0) => {
                            Outcome::Done { output: json!({"code": 0, "text": all}), artifact: None, failed: None }
                        }
                        End::Exit(c) => Outcome::Done {
                            output: json!({"code": c, "text": all}),
                            artifact: None,
                            failed: Some(place.says(&format!("`{cmd}` ended with code {c}\n\n```\n{tail}\n```"))),
                        },
                        End::Timeout => {
                            let why = format!("`{cmd}` did not finish in time\n\n```\n{tail}\n```");
                            Outcome::Failed(place.says(&why))
                        }
                    };
                    if !matches!(out, Outcome::Done { failed: None, .. }) {
                        break;
                    }
                }
                out
            }
            "core/http" => {
                if run["test"] == 1 && self.changes_outside(snap, step) {
                    let would_send = expr::fill_all(&Value::Object(step.with.clone()), ctx)?;
                    Outcome::Done {
                        output: json!({"dry_run": true, "would_send": would_send}),
                        artifact: None,
                        failed: None,
                    }
                } else {
                    self.http(step, ctx, sr, id, token).await?
                }
            }
            "core/wait" => {
                let woke = self
                    .db
                    .row("SELECT output FROM step_runs WHERE id = ?1", [sr])?
                    .is_some_and(|s| s["output"]["slept"] == true);
                let d = duration(step.with["for"].as_str().unwrap_or("")).context("bad `for`")?;
                if woke {
                    Outcome::Done { output: json!({}), artifact: None, failed: None }
                } else {
                    Outcome::Sleep(Waiting { seconds: d.num_seconds() as u64, ..Default::default() })
                }
            }
            _ => self.extension_step(s).await?,
        };
        // Whatever the step left in the tree becomes one commit, or is dropped.
        let Some(work) = Work::there(run, snap) else { return Ok(out) };
        let mut out = out;
        let start: String = self
            .db
            .row("SELECT start_sha FROM step_runs WHERE id = ?1", [sr])?
            .and_then(|s| s["start_sha"].as_str().map(str::to_string))
            .unwrap_or_default();
        match &out {
            Outcome::Done { failed: None, .. } => {
                if !step.writes_code() {
                    work.reset(&work.head()?)?
                }
                work.commit_all(&format!("{}\n\nWeir run {id}, step {}", step.title(), step.id))?;
            }
            Outcome::Sleep(_) => {}
            _ => {
                if !start.is_empty() {
                    work.reset(&start)?
                }
            }
        }
        if let Outcome::Done { artifact: Some(a), output, failed: None } = &mut out
            && let Some(p) = self.save_document(run, snap, step, ctx, a, &[])?
        {
            output["saved"] = p.into()
        }
        Ok(out)
    }

    /// Keep an artifact as a file in the repository that the work is about, with what people decided about it.
    pub(crate) fn save_document(
        &self,
        run: &Value,
        snap: &Snapshot,
        step: &Step,
        ctx: &Value,
        a: &Value,
        choices: &[Value],
    ) -> Result<Option<String>> {
        let (Some(p), Some(work)) = (&step.save_as, Work::there(run, snap)) else { return Ok(None) };
        let rel = text(&expr::fill(p, ctx)?);
        let file = git::inside(work.dir(), &rel).with_context(|| format!("`save_as: {rel}` leaves the repository"))?;
        if self.guard(snap)?.is_match(&rel) {
            bail!("`save_as: {rel}` is a protected path")
        }
        crate::ws::write(&file, &prompt::markdown(a, choices, snap.settings.language != "en"))?;
        git::commit_all(work.dir(), &format!("{}\n\nWeir run {}, step {}", text(&a["title"]), run["id"], step.id))?;
        Ok(Some(rel))
    }

    /// Run a repository command behind the walls. Returns the last lines it printed.
    #[allow(clippy::too_many_arguments)]
    pub(crate) async fn command(
        self: &Arc<Self>,
        run: &Value,
        snap: &Snapshot,
        Line { cmd, env, hide, minutes, source, part }: Line<'_>,
        sr: i64,
        token: &CancellationToken,
    ) -> Result<(End, String)> {
        let id = run["id"].as_i64().unwrap();
        let work = Work::there(run, snap);
        let part = part.or(work.as_ref().map(|w| &w.parts()[0]));
        let walls = self.walls(run, snap, part);
        let env = walls.room.iter().flat_map(Room::env).chain(env).collect();
        self.note(id, sr, source, format!("$ {cmd}"));
        let mut tail = std::collections::VecDeque::new();
        let job = Job {
            argv: walls.wrap(vec!["/bin/sh".into(), "-c".into(), cmd.into()])?,
            dir: walls.tree.clone(),
            env,
            limit: Duration::from_secs_f64((minutes * 60.0).clamp(1.0, 86_400.0)),
            track: Some(self.track(sr)),
            ..Default::default()
        };
        let (mut closed, mut missed) = (None, None);
        let end = proc::run(job, token, |_, l| {
            let l = hide.text(l);
            closed = closed.take().or_else(|| crate::sandbox::closed(&l));
            missed = missed.take().or_else(|| crate::sandbox::refused_by_registry(&l));
            if tail.len() == 80 {
                tail.pop_front();
            }
            tail.push_back(prompt::cut(&l, 2000));
            self.note(id, sr, source, l);
            false
        })
        .await?;
        if end != End::Exit(0) {
            if let Some(path) = closed {
                tail.push_back(format!(
                    "\nThe sandbox keeps `{path}` closed. If this needs it, open it in the settings of the repository."
                ))
            } else if let (Some(file), Some(r)) = (missed, part.map(|p| p.repo))
                && let shut = crate::sandbox::asked_for(&expand(&r.path))
                && let Some(shut) = shut.iter().find(|f| f.contains(file) && !r.readable.contains(f))
            {
                // For the agent as well: it is to leave the code alone.
                tail.push_back(format!(
                    "\nA package registry has refused this command, which says nothing about the code. The sandbox keeps \
                     `{shut}` closed. If the password is in there, a person can give it to this step as a secret, or \
                     open that file in the settings of the repository."
                ))
            }
        }
        Ok((end, tail.into_iter().collect::<Vec<_>>().join("\n")))
    }

    async fn http(
        self: &Arc<Self>,
        step: &Step,
        ctx: &Value,
        sr: i64,
        id: i64,
        token: &CancellationToken,
    ) -> Result<Outcome> {
        // Before anything is filled in, so that no value can say where a secret goes.
        if let Some(why) = http_secrets(&step.with).into_iter().next() {
            return Ok(Outcome::Failed(why));
        }
        let w = expr::fill_all(&Value::Object(step.with.clone()), ctx)?;
        let carries = carried(&step.with).unwrap_or_default();
        let mut url = text(&w["url"]);
        // Where a secret goes was agreed to, up to the gaps in the path.
        if let (false, Some(written)) = (carries.is_empty(), step.with.get("url").and_then(Value::as_str)) {
            let path = address::path_of(written);
            match address::fill_path(path, |v| Ok(text(&expr::fill(v, ctx)?))) {
                Ok(p) => url = p + &text(&expr::fill(&written[path.len()..], ctx)?),
                Err(why) => return Ok(Outcome::Failed(why.to_string())),
            }
        }
        if !(url.starts_with("https://") || url.starts_with("http://")) {
            return Ok(Outcome::Failed("the address has to start with http:// or https://".into()));
        }
        if let Err(why) = address::read(&url) {
            return Ok(Outcome::Failed(why.into()));
        }
        let method = w["method"].as_str().unwrap_or("GET").to_uppercase();
        let mut headers: BTreeMap<String, String> =
            w["headers"].as_object().into_iter().flatten().map(|(k, v)| (k.clone(), text(v))).collect();
        let mut hide = vec![];
        // As they are written in the step, whatever the values that were filled in say.
        for (k, name) in carries {
            let v = self.secrets.get(name).with_context(|| format!("secret `{name}` is not saved"))?;
            hide.push(v.clone());
            headers.insert(k.into(), v);
        }
        let quote =
            |s: &str| format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\"").replace(['\n', '\r'], " "));
        // Through a config on stdin: arguments are visible to every program on the computer.
        let mut conf = format!(
            "url = {}\nrequest = {}\nsilent\nshow-error\ngloboff\nmax-time = 60\n\
             max-filesize = 5000000\nwrite-out = \"\\n%{{http_code}}\"\n",
            quote(&url),
            quote(&method)
        );
        // A redirect would hand the secrets to whatever address the answer names.
        if hide.is_empty() {
            conf += "location\nproto-redir = \"=https\"\n"
        }
        for (k, v) in &headers {
            conf += &format!("header = {}\n", quote(&format!("{k}: {v}")))
        }
        if let Some(b) = w.get("body") {
            let b = if b.is_string() { text(b) } else { b.to_string() };
            if !headers.keys().any(|k| k.eq_ignore_ascii_case("content-type")) {
                conf += "header = \"content-type: application/json\"\n"
            }
            conf += &format!(
                "data-raw = \"{}\"\n",
                b.replace('\\', "\\\\")
                    .replace('"', "\\\"")
                    .replace('\n', "\\n")
                    .replace('\r', "\\r")
                    .replace('\t', "\\t")
            )
        }
        self.note(id, sr, "http", format!("{method} {url}"));
        let mut lines: Vec<String> = vec![];
        let end = proc::run(
            Job {
                argv: ["/usr/bin/curl", "-q", "--config", "-"].map(String::from).into(),
                dir: std::env::temp_dir(),
                stdin: conf.into_bytes(),
                limit: Duration::from_secs(70),
                track: Some(self.track(sr)),
                ..Default::default()
            },
            token,
            |_, l| {
                lines.push(l.into());
                false
            },
        )
        .await?;
        if end == End::Cancelled {
            return Ok(Outcome::Cancelled);
        }
        let code: u32 = lines.pop().and_then(|c| c.trim().parse().ok()).unwrap_or(0);
        let body = Redact::new(hide).text(&lines.join("\n"));
        let body = serde_json::from_str::<Value>(&body).unwrap_or(Value::String(body));
        let failed = (!(200..300).contains(&code))
            .then(|| format!("{method} {url} answered {code}\n\n{}", prompt::cut(&text(&body), 2000)));
        Ok(Outcome::Done { output: json!({"code": code, "body": body}), artifact: None, failed })
    }

    /// The commit a person approved last. None when nobody was asked about the code as it is now: whether it needs that is
    /// for the pipeline to say.
    fn approved(&self, run: i64) -> Result<Value> {
        let row = self.db.row(
            "SELECT json_extract(a.output, '$.sha') AS sha FROM step_runs a WHERE a.run_id = ?1 AND a.stale = 0 \
             AND a.status = 'done' AND json_extract(a.output, '$.sha') IS NOT NULL AND NOT EXISTS ( \
             SELECT 1 FROM step_runs c WHERE c.run_id = a.run_id AND c.id > a.id AND c.stale = 0 \
             AND c.status = 'done' AND c.start_sha != c.end_sha) ORDER BY a.id DESC LIMIT 1",
            [run],
        )?;
        Ok(row.map_or(Value::Null, |r| r["sha"].clone()))
    }

    async fn extension_step(self: &Arc<Self>, s: &Scene<'_>) -> Result<Outcome> {
        let work = Work::there(s.run, s.snap);
        if let Some(work) = work.as_ref().filter(|w| w.several())
            && self.of_host(s.snap, &s.step.uses)
        {
            return self.in_each(s, work).await;
        }
        let report = self.report(s.run, s.snap, s.st)?;
        self.entry(s, &s.step.uses, &s.step.with, work.as_ref().map(|w| &w.parts()[0]), report).await
    }

    /// Calls one entry of an extension for one repository of the run.
    pub(crate) async fn entry(
        self: &Arc<Self>,
        s: &Scene<'_>,
        uses: &str,
        with: &Obj,
        part: Option<&Part<'_>>,
        report: String,
    ) -> Result<Outcome> {
        let Scene { run, snap, st, step, ctx, sr, token } = *s;
        let (name, entry) = split(uses).context("bad step")?;
        if name == crate::host::HOST {
            let why = "this repository is at no code host that is known. Choose one in its settings";
            return Ok(Outcome::Failed(why.into()));
        }
        let x =
            self.ws.extension(name, snap.ext.get(name).context("this extension is not in the deployed version")?)?;
        let (_, e) = x.entry(entry).with_context(|| format!("extension `{name}` no longer has `{entry}`"))?;
        let id = run["id"].as_i64().unwrap();
        // Which secret it gets is written in the step. No value can name another one.
        for (k, _) in e.config.iter().filter(|(_, f)| f.kind == "secret") {
            if let Some(why) = with.get(k).and_then(|n| refused(&expr::text(n), Some(name))) {
                return Ok(Outcome::Failed(why));
            }
        }
        let with = expr::fill_all(&Value::Object(with.clone()), ctx)?;
        let Ready { config, settings, secrets, hide } = match self.ready(&x, e, with.as_object().unwrap()) {
            Ok(r) => r,
            Err(why) => return Ok(Outcome::Failed(why.to_string())),
        };
        let own = self.db.row("SELECT attempt, started_at FROM step_runs WHERE id = ?1", [sr])?.unwrap_or_default();
        // The same key until the step has once succeeded, so that the other side can tell a repeat from new work.
        let turn = self
            .db
            .row(
                "SELECT count(*) AS n FROM step_runs WHERE run_id = ?1 AND step = ?2 AND status = 'done' AND id < ?3",
                params![id, step.id, sr],
            )?
            .map_or(json!(0), |r| r["n"].clone());
        let approved = self.approved(id)?;
        let sha = part.and_then(|p| git::head(&p.dir).ok());
        // Each repository is something of its own to the other side.
        let own_key = part.filter(|p| !p.front.is_empty()).map_or(String::new(), |p| format!("-{}", p.id));
        let params = json!({
            "config": config,
            "settings": settings,
            "dry_run": run["test"] == 1,
            "report": report,
            "context": {
                "run_id": id,
                "step_id": step.id,
                "attempt": own["attempt"],
                "waited": since(&own["started_at"]),
                "idempotency_key": format!("weir-{id}-{}{own_key}-{turn}", step.id),
            },
            "run": {
                "title": run["title"],
                "request": run["inputs"]["request"],
                "branch": run["branch"],
                "base": part.map(|p| &p.repo.base),
                "sha": sha,
                "approved": part.zip(approved.as_str()).and_then(|(p, a)| p.at(a).ok()),
                "dir": part.map(|p| &p.dir),
                "event": st.event,
            },
        });
        let limit =
            Duration::from_secs_f64(step.limits.as_ref().and_then(|l| l.minutes).or(e.minutes).unwrap_or(10.0) * 60.0);
        let mut tries = 0;
        loop {
            tries += 1;
            let mut on = |v: Value| {
                self.note(id, sr, name, hide.text(&v["log"].as_str().map_or_else(|| v.to_string(), str::to_string)))
            };
            match call(
                &x,
                Call {
                    method: format!("run:{entry}"),
                    params: params.clone(),
                    secrets: secrets.clone(),
                    limit,
                    cancel: token,
                    track: Some(self.track(sr)),
                    on: &mut on,
                },
            )
            .await
            {
                Ok(ext::Reply { wait: Some(w), .. }) => {
                    return Ok(Outcome::Sleep(Waiting { reason: hide.text(&w.reason), ..w }));
                }
                Ok(r) => {
                    let mut v = hide.value(&r.result);
                    let artifact = v.as_object_mut().and_then(|o| o.remove("artifact")).filter(Value::is_object);
                    let output = v.get("output").cloned().unwrap_or(v);
                    return Ok(Outcome::Done { output, artifact, failed: None });
                }
                Err(e2) if e2.cancelled => return Ok(Outcome::Cancelled),
                // A step that changes something outside is never repeated on its own.
                Err(e2) if e2.retry && !e.changes_outside && tries < 4 => {
                    self.note(id, sr, name, format!("{} Trying again.", hide.text(&e2.message)));
                    tokio::select! {
                        _ = token.cancelled() => return Ok(Outcome::Cancelled),
                        _ = tokio::time::sleep(Duration::from_secs(2u64.pow(tries))) => {}
                    }
                }
                Err(e2) => return Ok(Outcome::Failed(hide.text(&e2.message))),
            }
        }
    }

    /// Fills in what an entry is called with.
    pub(crate) fn ready(&self, x: &Extension, e: &Entry, with: &Obj) -> Result<Ready> {
        let config = with_defaults(with, &e.config);
        let settings = self.ws.values(&x.manifest)?;
        let secrets = self.ext_secrets(&x.manifest, &config, &e.config);
        let config = self.with_secrets(&x.manifest.name, config, &e.config)?;
        let hide = Redact::new(secrets.values().cloned());
        Ok(Ready { config, settings, secrets, hide })
    }

    pub(crate) fn ext_secrets(
        &self,
        m: &Manifest,
        cfg: &Obj,
        fields: &BTreeMap<String, Field>,
    ) -> BTreeMap<String, String> {
        let mut s: BTreeMap<String, String> = m
            .permissions
            .secrets
            .iter()
            // Its own and nobody else's. One without an owner gets here only through a setting that names it.
            .filter_map(|n| {
                let own = format!("{}/{n}", m.name);
                let may = refused(&own, Some(&m.name)).is_none();
                self.secrets.get(&own).filter(|_| may).map(|v| (n.clone(), v))
            })
            .collect();
        for (k, f) in fields {
            if f.kind == "secret"
                && let Some(n) = cfg.get(k).and_then(Value::as_str).filter(|n| refused(n, Some(&m.name)).is_none())
                && let Some((n, v)) = self.secrets.get(n).map(|v| (n.to_string(), v))
            {
                s.insert(n, v);
            }
        }
        s
    }

    /// What happened so far, as Markdown. Used for pull requests.
    /// What had not passed when a person went on, with the reason and what had been wrong.
    pub(crate) fn overruled(&self, run: i64, snap: &Snapshot) -> Result<Vec<Value>> {
        let rows = self.db.rows(
            "SELECT step, output FROM step_runs WHERE run_id = ?1 AND stale = 0 AND status = 'done' \
             AND json_extract(output, '$.overruled') IS NOT NULL ORDER BY id",
            [run],
        )?;
        let name = |s: &Value| snap.pipeline.steps.iter().find(|x| *s == x.id.as_str()).map(|x| x.title().to_string());
        Ok(rows
            .iter()
            .map(|r| {
                let o = &r["output"]["overruled"];
                json!({"step": r["step"], "name": name(&r["step"]), "reason": o["reason"], "said": o["said"]})
            })
            .collect())
    }

    /// The checks of its harnesses that a run has passed, without those that say that a form was filled in.
    pub(crate) fn passed(&self, run: i64) -> Result<Vec<Value>> {
        let rows =
            self.db.rows("SELECT rounds FROM agent_runs WHERE run_id = ?1 AND status = 'done' ORDER BY id", [run])?;
        let last = rows.iter().filter_map(|r| r["rounds"].as_array()?.last());
        let checks = last.flat_map(|r| r["checks"].as_array().cloned().unwrap_or_default());
        Ok(checks.filter(|c| c["ok"] == true && c["part"] != true).collect())
    }

    pub fn report(&self, run: &Value, snap: &Snapshot, st: &State) -> Result<String> {
        let id = run["id"].as_i64().unwrap();
        let ko = snap.settings.language != "en";
        let h = |k: &'static str, e: &'static str| if ko { k } else { e };
        let mut s = format!("## {}\n\n{}\n", h("요청", "Request"), text(&run["inputs"]["request"]).trim());
        let arts = self.artifacts(id)?;
        if let Some(a) = arts
            .iter()
            .rev()
            .find(|a| snap.pipeline.steps.iter().any(|x| x.id == a["step"].as_str().unwrap() && x.writes_code()))
        {
            s += &format!(
                "\n## {}\n\n{}\n\n{}\n",
                h("한 일", "What changed"),
                text(&a["data"]["conclusion"]),
                prompt::cut(&text(&a["data"]["body"]), 20_000)
            )
        }
        if !st.choices.is_empty() {
            s += &format!("\n## {}\n\n", h("사람이 정한 것", "Decided by people"));
            for c in &st.choices {
                s += &format!("- {}: **{}**\n", text(&c["question"]), text(&c["label"]))
            }
        }
        let overruled = self.overruled(id, snap)?;
        if !overruled.is_empty() {
            s += &format!(
                "\n## {}\n\n",
                h("통과하지 못했지만 사람이 넘긴 것", "What did not pass and a person went on with")
            );
            for o in &overruled {
                s += &format!("- {}: {}\n", text(&o["name"]), text(&o["reason"]))
            }
        }
        let checks = self.passed(id)?;
        if !checks.is_empty() {
            s += &format!("\n## {}\n\n", h("통과한 검사", "Checks that passed"));
            let mut seen = vec![];
            for c in &checks {
                let n = text(&c["name"]);
                if !seen.contains(&n) {
                    s += &format!("- [x] {n}\n");
                    seen.push(n)
                }
            }
        }
        // Of the change itself. What the plan worried about has been dealt with or comes up again here.
        let writes = |s: &str| snap.pipeline.steps.iter().any(|x| x.id == s && x.writes_code());
        let from = arts.iter().rposition(|a| writes(a["step"].as_str().unwrap_or(""))).unwrap_or(0);
        let mut risks: Vec<String> = vec![];
        for r in arts[from..].iter().flat_map(|a| a["data"]["risks"].as_array().into_iter().flatten()) {
            let r = text(&r["text"]);
            if !risks.contains(&r) {
                risks.push(r)
            }
        }
        if !risks.is_empty() {
            s += &format!("\n## {}\n\n", h("남은 위험", "Remaining risks"));
            for r in risks {
                s += &format!("- {r}\n")
            }
        }
        Ok(s)
    }

    /// Save what a step did and where the run goes next, together. False means the run stops here for now.
    fn settle(
        self: &Arc<Self>,
        id: i64,
        snap: &Snapshot,
        step: &Step,
        idx: usize,
        sr: i64,
        out: Outcome,
    ) -> Result<bool> {
        let (run, _, mut st) = self.run(id)?;
        // Once the step has an outcome, the next try starts a conversation of its own.
        st.resume.remove(&step.id);
        let sha = Work::there(&run, snap).and_then(|w| w.head().ok());
        let (observe, effect) = (step.mode == Some(Mode::Observe), self.changes_outside(snap, step));
        let mut told: Option<(i64, &str)> = None;
        let mut held = false;
        let more = self.db.tx(|t| {
            let close = |status: &str, output: Option<&Value>, error: Option<&str>| {
                t.execute(
                    "UPDATE step_runs SET status = ?2, output = ?3, error = ?4, end_sha = ?5, ended_at = ?6 \
                     WHERE id = ?1",
                    params![sr, status, output.map(Value::to_string), error, sha, now()],
                )
            };
            if matches!(out, Outcome::Cancelled) {
                // Whether it still went out is not known, so the next start asks a person before it is done again.
                close(if effect { "unclear" } else { "cancelled" }, None, None)?;
                return Ok(false);
            }
            // Stopped or paused in the same moment: only a finished step still counts.
            if run["status"] != "running" && !matches!(out, Outcome::Done { failed: None, .. }) {
                close("cancelled", None, None)?;
                return Ok(false);
            }
            match out {
                Outcome::Cancelled => unreachable!("dealt with above"),
                Outcome::Sleep(Waiting { seconds, reason, person }) => {
                    let was = row(t, "SELECT output, started_at FROM step_runs WHERE id = ?1", params![sr])?;
                    let was = was.unwrap_or_default();
                    // Once, when somebody has to do something elsewhere, or when it takes so long that something is wrong.
                    let told = was["output"]["told"] == true;
                    let tell = !told && !reason.is_empty() && (person || since(&was["started_at"]) > 2 * 60 * 60);
                    held = tell;
                    t.execute(
                        "UPDATE step_runs SET status = 'sleeping', output = ?2, wake_at = ?3 WHERE id = ?1",
                        params![
                            sr,
                            json!({"slept": true, "reason": reason, "told": told || tell}).to_string(),
                            after(chrono::Duration::seconds(seconds as i64))
                        ],
                    )?;
                    t.execute("UPDATE runs SET status = 'sleeping' WHERE id = ?1 AND status = 'running'", [id])?;
                    Ok(false)
                }
                Outcome::Ask { questions, artifact } => {
                    close("asked", Some(&artifact), None)?;
                    told = Some((
                        open_wait(
                            t,
                            id,
                            step,
                            "question",
                            json!({"questions": questions, "summary": artifact["conclusion"]}),
                            None,
                        )?,
                        "question",
                    ));
                    Ok(false)
                }
                Outcome::Limit(m) => {
                    close("cancelled", None, Some(&m))?;
                    told = Some((open_wait(t, id, step, "limit", json!({"message": m}), None)?, "limit"));
                    Ok(false)
                }
                // Going back or trying again would only fail the same way.
                Outcome::Fix(what) => {
                    close("failed", None, Some(&text(&what["message"])))?;
                    told = Some((open_wait(t, id, step, "failed", what, None)?, "failed"));
                    Ok(false)
                }
                Outcome::Done { output, artifact, failed } if failed.is_none() || observe => {
                    let mut output = output;
                    if let (Some(f), Some(o)) = (&failed, output.as_object_mut()) {
                        o.insert("observed".into(), f.clone().into());
                    }
                    close("done", Some(&output), None)?;
                    if let Some(a) = artifact {
                        add_artifact(t, id, &step.id, &a, "agent")?;
                    }
                    st.feedback.remove(&step.id);
                    st.parts.remove(&step.id);
                    if step.writes_code() {
                        // A command has no harness that has looked at them.
                        st.marked = self.conflicts(&run, snap, &st)
                    }
                    advance(&mut st);
                    save_state(t, id, &st)?;
                    Ok(true)
                }
                Outcome::Done { output, artifact, failed } => {
                    let m = failed.unwrap_or_default();
                    close("failed", Some(&output), Some(&m))?;
                    if let Some(a) = artifact {
                        add_artifact(t, id, &step.id, &a, "agent")?;
                    }
                    let more = failed_step(t, id, snap, step, idx, &mut st, No::Said(m), &mut told)?;
                    // Not an error but a reviewer's "no". Having heard it often enough, a person may overrule it.
                    let said_no: i64 = t.query_row(
                        "SELECT count(*) FROM step_runs WHERE run_id = ?1 AND step = ?2 AND status = 'failed' \
                         AND json_extract(output, '$.verdict') = 'fail'",
                        params![id, step.id],
                        |r| r.get(0),
                    )?;
                    if let (Some((w, _)), true, true) = (&told, step.is_agent(), said_no > 1) {
                        t.execute("UPDATE waits SET payload = json_set(payload, '$.overrule', 1) WHERE id = ?1", [w])?;
                    }
                    Ok(more)
                }
                Outcome::Failed(m) => {
                    close("failed", None, Some(&m))?;
                    if observe {
                        advance(&mut st);
                        save_state(t, id, &st)?;
                        return Ok(true);
                    }
                    let no = if step.is_agent() { No::Broke(m) } else { No::Said(m) };
                    failed_step(t, id, snap, step, idx, &mut st, no, &mut told)
                }
            }
        })?;
        if let Some((w, what)) = told {
            self.asked(&run["title"], id, w, what)
        }
        if held {
            self.notify("waiting", &run["title"], id, None, "outside")
        }
        self.say(json!({"type": "run", "run": id}));
        // The change turned out bigger than the plan said: the steps that were left out run now.
        if more && step.writes_code() {
            let (run, _, mut st) = self.run(id)?;
            if !st.skipped.is_empty() && st.late.is_empty() && self.change(&run, snap)?["small"] == false {
                st.late = std::mem::take(&mut st.skipped);
                let new: Vec<_> = st.late.iter().filter(|s| !st.caught.contains(s)).cloned().collect();
                st.caught.extend(new);
                self.db.tx(|t| {
                    audit(
                        t,
                        Some(id),
                        "weir",
                        "full path",
                        json!({"reason": "the change is bigger than expected", "steps": st.late}),
                    )?;
                    save_state(t, id, &st)
                })?;
            }
        }
        Ok(more)
    }

    fn finish(self: &Arc<Self>, run: &Value, snap: &Snapshot) -> Result<()> {
        let id = run["id"].as_i64().unwrap();
        self.db.exec(
            "UPDATE runs SET status = 'done', ended_at = ?2 WHERE id = ?1 AND status = 'running'",
            params![id, now()],
        )?;
        // The branch keeps the commits, so the folder can go, unless someone talks about it with an agent.
        if let (Some(work), false) = (Work::there(run, snap), self.looked_at(id)) {
            heavy(|| work.remove())
        }
        self.room(id).clear();
        Ok(())
    }

    /// Stop whatever is running for this run and wait until it has let go. False when it has not after ten seconds.
    pub async fn halt(&self, run: i64) -> bool {
        let Some(token) = self.live().get(&run).cloned() else { return true };
        token.cancel();
        for _ in 0..200 {
            if !self.live().contains_key(&run) {
                return true;
            }
            tokio::time::sleep(Duration::from_millis(50)).await
        }
        false
    }
}

/// The branch of a run. One that has begun keeps the name it had.
fn branch_of(run: &Value) -> String {
    let own = |k: &str| run[k].as_str().unwrap_or("");
    match own("branch") {
        "" => git::branch(run["id"].as_i64().unwrap_or(0), own("title"), own("created_at")),
        name => name.into(),
    }
}

/// Seconds since a time in the record.
fn since(at: &Value) -> i64 {
    let then = at.as_str().and_then(|t| chrono::DateTime::parse_from_rfc3339(t).ok());
    then.map_or(0, |t| (chrono::Utc::now() - t.to_utc()).num_seconds().max(0))
}

/// Work that keeps a thread busy for long, such as a checkout of a large repository. The others go on beside it.
fn heavy<T>(work: impl FnOnce() -> T) -> T {
    let many = Handle::try_current().is_ok_and(|h| h.runtime_flavor() == RuntimeFlavor::MultiThread);
    if many { tokio::task::block_in_place(work) } else { work() }
}

pub(crate) fn advance(st: &mut State) {
    if st.late.is_empty() {
        st.at += 1
    } else {
        st.late.remove(0);
    }
}
pub(crate) fn save_state(t: &Transaction, id: i64, st: &State) -> Result<()> {
    t.execute("UPDATE runs SET state = ?2 WHERE id = ?1", params![id, serde_json::to_string(st)?])?;
    Ok(())
}
pub(crate) fn audit(t: &Transaction, run: Option<i64>, who: &str, what: &str, detail: Value) -> Result<()> {
    t.execute(
        "INSERT INTO audit(at, run_id, who, what, detail) VALUES(?1, ?2, ?3, ?4, ?5)",
        params![now(), run, who, what, detail.to_string()],
    )?;
    Ok(())
}

pub(crate) fn add_artifact(t: &Transaction, run: i64, step: &str, data: &Value, by: &str) -> Result<i64> {
    let v: i64 = t.query_row(
        "SELECT coalesce(max(version), 0) + 1 FROM artifacts WHERE run_id = ?1 AND step = ?2",
        params![run, step],
        |r| r.get(0),
    )?;
    t.execute(
        "INSERT INTO artifacts(run_id, step, version, data, by, created_at) VALUES(?1, ?2, ?3, ?4, ?5, ?6)",
        params![run, step, v, data.to_string(), by, now()],
    )?;
    Ok(v)
}

pub(crate) fn open_wait(
    t: &Transaction,
    run: i64,
    step: &Step,
    kind: &str,
    payload: Value,
    due: Option<String>,
) -> Result<i64> {
    t.execute("UPDATE waits SET status = 'void' WHERE run_id = ?1 AND status IN ('open', 'approved')", [run])?;
    t.execute(
        "INSERT INTO waits(run_id, step, kind, status, payload, created_at, due_at) VALUES(?1, ?2, ?3, 'open', \
         ?4, ?5, ?6)",
        params![run, step.id, kind, payload.to_string(), now(), due],
    )?;
    let w = t.last_insert_rowid();
    if t.execute("UPDATE runs SET status = 'waiting' WHERE id = ?1 AND status = 'running'", [run])? == 0 {
        // Somebody stopped it. A question nobody can answer must not stay behind.
        t.execute("UPDATE waits SET status = 'void' WHERE id = ?1", [w])?;
    }
    Ok(w)
}

/// Its condition does not hold.
pub(crate) fn leave_out(t: &Transaction, run: i64, step: &Step) -> Result<()> {
    t.execute(
        "INSERT INTO step_runs(run_id, step, attempt, status, output, started_at, ended_at) \
         VALUES(?1, ?2, 1, 'skipped', ?3, ?4, ?4)",
        params![run, step.id, json!({"when": step.when}).to_string(), now()],
    )?;
    Ok(())
}

/// Results from these steps on no longer count. They stay readable in the history.
pub(crate) fn stale(t: &Transaction, run: i64, steps: &[Step]) -> Result<()> {
    for s in steps {
        t.execute("UPDATE step_runs SET stale = 1 WHERE run_id = ?1 AND step = ?2", params![run, s.id])?;
        t.execute("UPDATE artifacts SET stale = 1 WHERE run_id = ?1 AND step = ?2", params![run, s.id])?;
    }
    Ok(())
}

/// Why a step has not passed.
enum No {
    /// It has looked at the work and turned it down.
    Said(String),
    /// Its agent has not come to an answer.
    Broke(String),
}

#[allow(clippy::too_many_arguments)]
fn failed_step(
    t: &Transaction,
    id: i64,
    snap: &Snapshot,
    step: &Step,
    idx: usize,
    st: &mut State,
    no: No,
    told: &mut Option<(i64, &str)>,
) -> Result<bool> {
    let mut f = step.on_fail.clone().unwrap_or(OnFail { back_to: None, max: 0, then: Then::Ask });
    let (message, broke) = match no {
        No::Said(m) => (m, false),
        // Nobody else can help that, so only this step is done again.
        No::Broke(m) => {
            f.back_to = None;
            (m, true)
        }
    };
    // Counted apart, or an agent that breaks down would use up the rounds of a review.
    let count = if broke { format!("{}: broke", step.id) } else { step.id.clone() };
    let used = st.loops.entry(count.clone()).or_default();
    if *used < f.max {
        *used += 1;
        let to = f.back_to.clone().unwrap_or_else(|| step.id.clone());
        let b = snap.pipeline.steps.iter().position(|s| s.id == to).context("`back_to` names a missing step")?;
        st.feedback.entry(to).or_default().push(prompt::sent_back(step, &message));
        stale(t, id, &snap.pipeline.steps[b..=idx])?;
        // Those from there on come in their own order again.
        st.caught.retain(|c| snap.pipeline.steps[..b].iter().any(|s| &s.id == c));
        // Steps that ran late do so again after the code step, if they are still needed.
        if !st.late.is_empty() {
            st.skipped = snap
                .pipeline
                .steps
                .iter()
                .filter(|s| s.when.as_deref().is_some_and(|w| w.contains("change.small")))
                .map(|s| s.id.clone())
                .collect();
            st.late.clear()
        }
        st.at = b;
        save_state(t, id, st)?;
        return Ok(true);
    }
    save_state(t, id, st)?;
    if f.then == Then::Stop {
        t.execute(
            "UPDATE runs SET status = 'failed', error = ?2, ended_at = ?3 WHERE id = ?1",
            params![id, message, now()],
        )?;
        return Ok(false);
    }
    *told = Some((
        open_wait(
            t,
            id,
            step,
            "failed",
            json!({
                "message": message,
                "tries": st.loops.get(&count).copied().unwrap_or(0) + 1,
                "broke": broke,
            }),
            None,
        )?,
        "failed",
    ));
    Ok(false)
}

async fn futures_catch<F: Future<Output = Result<()>>>(f: std::panic::AssertUnwindSafe<F>) -> Result<()> {
    let mut f = Box::pin(f.0);
    std::future::poll_fn(move |cx| {
        match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| f.as_mut().poll(cx))) {
            Ok(p) => p,
            Err(p) => std::task::Poll::Ready(Err(anyhow::anyhow!(
                "internal error: {}",
                p.downcast_ref::<String>()
                    .map(String::as_str)
                    .or(p.downcast_ref::<&str>().copied())
                    .unwrap_or("unknown")
            ))),
        }
    })
    .await
}

/// Lines are saved and sent in batches, so a chatty command cannot flood the window.
async fn write_logs(core: std::sync::Weak<Core>, mut rx: mpsc::UnboundedReceiver<(i64, i64, String, String)>) {
    let mut batch = Vec::with_capacity(512);
    while rx.recv_many(&mut batch, 2000).await > 0 {
        let Some(c) = core.upgrade() else { return };
        let at = now();
        let _ = c.db.tx(|t| {
            let mut s =
                t.prepare_cached("INSERT INTO logs(run_id, step_run_id, source, line, at) VALUES(?1, ?2, ?3, ?4, ?5)")?;
            for (run, sr, source, line) in &batch {
                s.execute(params![run, sr, source, prompt::cut(line, 20_000), at])?;
            }
            Ok(())
        });
        let mut runs: Vec<(i64, i64)> = batch.iter().map(|b| (b.0, b.1)).collect();
        runs.sort();
        runs.dedup();
        for (run, sr) in runs {
            c.say(json!({"type": "log", "run": run, "step_run": sr}))
        }
        batch.clear();
        drop(c);
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

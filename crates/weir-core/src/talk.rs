//! Talking with the agents of a run: while it waits for a decision, while it works, and long after it has ended.
//!
//! Talking changes nothing. What an agent offers is carried out only when a person presses the button for it.
//! While an answer is written it is sent to the window as the events of AG-UI (<https://docs.ag-ui.com>).

use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::{Context as _, Result, bail};
use rusqlite::params;
use serde_json::{Value, json};
use tokio_util::sync::CancellationToken;

use crate::agents::{Ask, Scene};
use crate::engine::*;
use crate::expr::text;
use crate::git;
use crate::model::*;
use crate::people::{me, said};
use crate::prompt::{self, cut};
use crate::runner::{self, Done, Note, Trouble, chat_schema};
use crate::store::now;
use crate::ws::Snapshot;

/// How long the checkout of an ended run stays after the last answer.
const LINGER: Duration = Duration::from_secs(600);
const PARTS: usize = 300;

/// An answer that is being written.
pub(crate) struct Talk {
    run: i64,
    token: CancellationToken,
    /// Whether an approval waits for it.
    holds: bool,
    text: String,
    parts: Vec<Value>,
}

/// One agent in one step of one run. Each has a conversation of its own.
struct Thread<'a> {
    run: i64,
    step: &'a str,
    agent: &'a str,
}
impl Thread<'_> {
    fn id(&self) -> String {
        format!("run-{}/{}/{}", self.run, self.step, self.agent)
    }
}

/// What an answer comes to.
struct Answer {
    reply: String,
    proposal: Option<Value>,
    cost: Option<f64>,
    tokens: u64,
}

impl Core {
    /// Say something to an agent. Returns the number of the message its answer goes into.
    pub fn talk(self: &Arc<Self>, run: i64, step: &str, agent: &str, body: &str, quote: Option<&str>) -> Result<i64> {
        if body.trim().is_empty() {
            bail!("write something first")
        }
        let (_, snap, _) = self.run(run)?;
        let place = snap.pipeline.steps.iter().find(|s| s.id == step).context("no such step")?;
        if !place.agents.iter().any(|u| u.uses == agent) {
            bail!("this agent has no part in that step")
        }
        match self.silent(run, step, agent)? {
            Some("not-yet") => bail!("this agent has not worked on this run yet"),
            Some(_) => bail!("the agent is working right now. Talk to it when it is done"),
            None => {}
        }
        if !self.leads() {
            // It could not be stopped from there when the run goes back to a step.
            bail!("another Weir is moving the runs. Talk to the agent there")
        }
        if self.answering(run, step, Some(agent))? {
            bail!("the agent is still answering")
        }
        let m = self.db.tx(|t| {
            let open: i64 = t.query_row(
                "SELECT count(*) FROM messages WHERE run_id = ?1 AND step = ?2 AND agent = ?3 AND status = 'pending'",
                params![run, step, agent],
                |r| r.get(0),
            )?;
            if open > 0 {
                bail!("the agent is still answering")
            }
            t.execute(
                "INSERT INTO messages(run_id, step, agent, role, body, quote, status, created_at) \
                 VALUES(?1, ?2, ?3, 'person', ?4, ?5, 'sent', ?6)",
                params![run, step, agent, body, quote, now()],
            )?;
            t.execute(
                "INSERT INTO messages(run_id, step, agent, role, body, status, created_at) \
                 VALUES(?1, ?2, ?3, 'agent', '', 'pending', ?4)",
                params![run, step, agent, now()],
            )?;
            Ok(t.last_insert_rowid())
        })?;
        let token = CancellationToken::new();
        let holds = self.approval_of(&snap, &Thread { run, step, agent })?.is_some();
        self.talks().insert(m, Talk { run, token: token.clone(), holds, text: String::new(), parts: vec![] });
        let (core, step, agent) = (self.clone(), step.to_string(), agent.to_string());
        let (body, quote) = (body.to_string(), quote.map(str::to_string));
        tokio::spawn(async move {
            let to = Thread { run, step: &step, agent: &agent };
            core.event(run, m, json!({"type": "RUN_STARTED", "threadId": to.id(), "runId": m.to_string()}));
            let r = core.answer(&to, m, &body, quote.as_deref(), &token).await;
            core.end(&to, m, r);
        });
        self.say(json!({"type": "chat", "run": run}));
        Ok(m)
    }

    /// Whether an answer is on its way. One that nobody is writing any more does not count, and is closed.
    pub(crate) fn answering(&self, run: i64, step: &str, agent: Option<&str>) -> Result<bool> {
        let open = self.db.rows(
            "SELECT id FROM messages WHERE run_id = ?1 AND step = ?2 AND (?3 IS NULL OR agent = ?3) \
             AND status = 'pending'",
            params![run, step, agent],
        )?;
        let mut on = false;
        for m in open.iter().filter_map(|m| m["id"].as_i64()) {
            if !self.leads() || self.talks().contains_key(&m) {
                on = true
            } else {
                self.db.exec("UPDATE messages SET status = 'stopped' WHERE id = ?1 AND status = 'pending'", [m])?;
            }
        }
        Ok(on)
    }

    /// Why an agent cannot be talked to right now.
    fn silent(&self, run: i64, step: &str, agent: &str) -> Result<Option<&'static str>> {
        let runs = self.db.rows(
            "SELECT status FROM agent_runs WHERE run_id = ?1 AND step = ?2 AND agent = ?3",
            params![run, step, agent],
        )?;
        Ok(if runs.is_empty() {
            Some("not-yet")
        } else if runs.iter().any(|r| r["status"] == "running") {
            Some("working")
        } else {
            None
        })
    }

    /// The open approval that a conversation belongs to. There a change can be applied to the document at once.
    fn approval_of(&self, snap: &Snapshot, to: &Thread) -> Result<Option<Value>> {
        let first = snap.pipeline.steps.iter().find(|s| s.id == to.step).and_then(|s| s.agents.first());
        Ok(self.current_wait(to.run)?.filter(|w| {
            w["status"] == "open"
                && w["kind"] == "approval"
                && w["payload"]["chat_with"] == to.step
                && first.is_some_and(|u| u.uses == to.agent)
        }))
    }

    async fn answer(
        self: &Arc<Self>,
        to: &Thread<'_>,
        m: i64,
        body: &str,
        quote: Option<&str>,
        token: &CancellationToken,
    ) -> Result<Answer> {
        let (mut run, snap, st) = self.run(to.run)?;
        let step = snap.pipeline.steps.iter().find(|s| s.id == to.step).context("step")?;
        let u = step.agents.iter().find(|u| u.uses == to.agent).context("agent")?;
        let mut agent = self.placed(&snap, u)?;
        let approval = self.approval_of(&snap, to)?;
        // An approval waits for this answer, so it may not take as long as real work.
        agent.limits.get_or_insert_default().minutes = Some(if approval.is_some() { 5.0 } else { 10.0 });
        // Nobody can tell which of its own tools and servers only read, and talking has to change nothing: not the
        // checkout, which may belong to another step by now, and nothing outside either.
        agent.tools.clear();
        agent.mcp.clear();
        let last = self
            .db
            .row(
                "SELECT * FROM agent_runs WHERE run_id = ?1 AND step = ?2 AND agent = ?3 AND status != 'running' \
                 ORDER BY id DESC LIMIT 1",
                params![to.run, to.step, to.agent],
            )?
            .context("that agent has not worked yet")?;
        let doc = self.artifacts(to.run)?.into_iter().find(|a| a["step"] == to.step);
        let code = self.open_look(&mut run, &snap).await;
        let ctx = self.values(&run, &snap, &st)?;
        let sr = last["step_run_id"].as_i64().unwrap();
        let s = Scene { run: &run, snap: &snap, st: &st, step, ctx: &ctx, sr, token };

        let words = format!("{}{body}", quote.map_or(String::new(), |q| format!("> {}\n\n", q.replace('\n', "\n> "))));
        let now_doc = doc.as_ref().map(|a| {
            format!(
                "# The document as it is now (version {})\n\n{}\n\n{}",
                a["version"],
                text(&a["data"]["conclusion"]),
                text(&a["data"]["body"])
            )
        });
        let ask = match &approval {
            Some(_) => format!("{}\n\n{}", now_doc.clone().unwrap_or_default(), reading(step, &words)),
            None => format!("{}\n\n{}", self.since(&run, &snap, &st, step, &last, code)?, looking_back(&words)),
        };
        // What was said before this agent did the step again, which its present session knows nothing of.
        let talk = self.db.rows(
            "SELECT role, body, created_at FROM messages WHERE run_id = ?1 AND step = ?2 AND agent = ?3 AND id < ?4 \
             AND status NOT IN ('pending', 'failed') AND body != '' ORDER BY id",
            params![to.run, to.step, to.agent, m - 1],
        )?;
        let going = self.db.row(
            "SELECT id FROM agent_runs WHERE run_id = ?1 AND session = ?2 AND id < ?3 LIMIT 1",
            params![to.run, last["session"].as_str(), last["id"].as_i64()],
        )?;
        let known = going.is_some()
            || talk.iter().any(|x| x["role"] == "agent" && x["created_at"].as_str() > last["started_at"].as_str());
        let before = if talk.is_empty() {
            String::new()
        } else {
            let said: Vec<_> = talk.iter().map(|m| format!("{}: {}", text(&m["role"]), text(&m["body"]))).collect();
            format!("# Conversation so far\n\n{}\n\n", cut(&said.join("\n\n"), 40_000))
        };
        let changed = doc.as_ref().is_some_and(|a| a["by"] != "agent") && approval.is_none();
        let say = format!(
            "{}{}{ask}",
            if known { "" } else { &before },
            if changed && !known { format!("{}\n\n", now_doc.clone().unwrap_or_default()) } else { String::new() }
        );
        // Everything needed is in the database, for when the command line tool has forgotten the session.
        let whole = || {
            let mut out = format!("{}\n\n", text(&last["prompt"]));
            if last["result"].is_object() {
                out += &format!("# What you handed in\n\n{}\n\n", prompt::artifact("", &last["result"]))
            }
            if changed {
                out += &format!("{}\n\n", now_doc.clone().unwrap_or_default())
            }
            format!("{out}{before}{ask}")
        };

        let (system, key, ar) = (text(&last["system"]), format!("{}:chat", to.step), last["id"].as_i64().unwrap());
        let turn = self.db.row(
            "SELECT count(*) AS n FROM messages WHERE run_id = ?1 AND step = ?2 AND agent = ?3 AND role = 'agent' \
             AND status NOT IN ('pending', 'failed')",
            params![to.run, to.step, to.agent],
        )?;
        let question = |say: String, resume: Option<String>| (say, resume);
        let mut next = match last["session"].as_str() {
            Some(name) if code != Code::Gone => question(say, Some(name.into())),
            _ => question(whole(), None),
        };
        let mut on = |n: Note| self.hear(m, n);
        let d: Done = loop {
            let (say, resume) = next;
            let resumed = resume.is_some();
            let q = Ask {
                key: &key,
                turn: turn.as_ref().map_or(0, |t| t["n"].as_i64().unwrap_or(0)),
                schema: chat_schema(),
                write: false,
                live: true,
                limits: agent.limits.as_ref(),
                system: &system,
                say: &say,
                resume,
                ar,
            };
            match self.ask(&s, &agent, u, q, &mut on).await? {
                Err(Trouble::SessionGone) if resumed => next = question(whole(), None),
                Err(t) => return Err(Stopped(t).into()),
                Ok(d) => break d,
            }
        };
        if d.session.is_some() {
            self.db.exec("UPDATE agent_runs SET session = ?2 WHERE id = ?1", params![ar, d.session])?;
        }
        // Only while the approval is still open. After that the checkout belongs to the next step.
        if let (Some(_), Some(_), Some(w)) = (&approval, self.approval_of(&snap, to)?, run["worktree"].as_str()) {
            git::reset(w.as_ref(), &git::head(w.as_ref())?)?
        }
        Ok(Answer {
            reply: text(&d.result["reply"]),
            proposal: offer(&d.result, doc.as_ref(), step, approval.is_some()),
            cost: d.cost_usd,
            tokens: d.tokens,
        })
    }

    /// What has happened since the agent did its part, as it was not there to see it.
    fn since(&self, run: &Value, snap: &Snapshot, st: &State, step: &Step, last: &Value, code: Code) -> Result<String> {
        let id = run["id"].as_i64().unwrap();
        let status = match run["status"].as_str().unwrap_or("") {
            "done" => "It has finished.",
            "waiting" => "It waits for a person.",
            "failed" => "It ended in a failure.",
            "rejected" => "A person rejected it, so it ended.",
            "stopped" => "A person stopped it.",
            "paused" => "A person paused it.",
            _ => "It is still going on, with other steps.",
        };
        let mut out = format!("# Where things stand\n\nThe run \"{}\". {status}", text(&run["title"]));
        if let Some(e) = run["error"].as_str() {
            out += &format!(" Reason: {}", cut(e, 1500))
        }
        if let Some(e) = last["error"].as_str() {
            out += &format!("\n\nYour own part ended without a result: {}", cut(e, 3000))
        }
        let mine = snap.pipeline.steps.iter().position(|s| s.id == step.id).unwrap_or(0);
        let runs = self.db.rows(
            "SELECT step, status, error FROM step_runs WHERE run_id = ?1 AND stale = 0 AND status != 'skipped' \
             ORDER BY id",
            [id],
        )?;
        let docs = self.artifacts(id)?;
        let mut later = String::new();
        for s in &snap.pipeline.steps[mine + 1..] {
            let Some(r) = runs.iter().rev().find(|r| r["step"] == s.id.as_str()) else { continue };
            let said = docs.iter().find(|a| a["step"] == s.id.as_str()).map(|a| text(&a["data"]["conclusion"]));
            let what = r["error"].as_str().map(str::to_string).or(said).unwrap_or_default();
            later += &format!("\n- {} ({}): {}. {}", s.title(), s.id, text(&r["status"]), cut(&what, 400));
        }
        if !later.is_empty() {
            out += &format!("\n\nSteps after yours:\n{later}")
        }
        if !st.choices.is_empty() {
            out += "\n\nDecided by people:\n";
            for c in &st.choices {
                out += &format!("\n- {} → {}", text(&c["question"]), cut(&text(&c["label"]), 600))
            }
        }
        out += match code {
            Code::None => "",
            Code::Gone => "\n\nThe code of this run can no longer be read. Say so if the question needs it.",
            Code::Here if ["running", "queued", "sleeping"].contains(&run["status"].as_str().unwrap_or("")) => {
                "\n\nThe folder you are in is where the run works right now, so files may change while you read them."
            }
            Code::Here => "\n\nThe folder you are in shows the code as the run left it, with the work of later steps.",
        };
        Ok(out)
    }

    /// The folder of a finished run is gone. For a conversation it is put back in the same place, on no branch.
    async fn open_look(&self, run: &mut Value, snap: &Snapshot) -> Code {
        let Some(repo) = &snap.repository else { return Code::None };
        let Some(dir) = run["worktree"].as_str().map(std::path::PathBuf::from) else { return Code::None };
        let _one = self.looks.lock().await;
        if dir.join(".git").exists() {
            return Code::Here;
        }
        let (id, path) = (run["id"].as_i64().unwrap(), crate::sandbox::expand(&repo.path));
        let mut at = vec![format!("refs/heads/{}", text(&run["branch"]))];
        let ends = self.db.rows(
            "SELECT DISTINCT end_sha FROM step_runs WHERE run_id = ?1 AND end_sha IS NOT NULL ORDER BY id DESC",
            [id],
        );
        at.extend(ends.unwrap_or_default().iter().map(|r| text(&r["end_sha"])));
        at.push(text(&run["base_sha"]));
        // The branch may have been deleted after the merge, while its commits are still there.
        let sha = at
            .iter()
            .find_map(|x| git::git(&path, &["rev-parse", "--verify", "--quiet", &format!("{x}^{{commit}}")]).ok());
        if sha.is_some_and(|sha| git::add_look(&path, &dir, &sha).is_ok()) {
            return Code::Here;
        }
        run["worktree"] = Value::Null;
        Code::Gone
    }

    /// Take away the folders that were put back only to talk.
    pub(crate) fn close_looks(&self) {
        let Ok(_one) = self.looks.try_lock() else { return };
        let busy: Vec<i64> = self.talks().values().map(|t| t.run).collect();
        let due: Vec<i64> = {
            let mut quiet = self.quiet.lock().unwrap_or_else(|e| e.into_inner());
            let due = quiet
                .iter()
                .filter(|(r, since)| !busy.contains(r) && since.elapsed() > LINGER)
                .map(|(r, _)| *r)
                .collect::<Vec<_>>();
            quiet.retain(|r, _| !due.contains(r));
            due
        };
        for run in due {
            self.close_look(run)
        }
    }
    fn close_look(&self, run: i64) {
        let Ok((r, snap, _)) = self.run(run) else { return };
        if let (Some(repo), Some(w), true) = (&snap.repository, r["worktree"].as_str(), r["status"] == "done") {
            git::remove_worktree(&crate::sandbox::expand(&repo.path), w.as_ref())
        }
    }
    /// What a crash left behind.
    pub(crate) fn close_lost_looks(&self) {
        for e in std::fs::read_dir(self.data.join("trees")).into_iter().flatten().flatten() {
            if let Some(run) = e.file_name().to_str().and_then(|n| n.parse().ok()) {
                self.close_look(run)
            }
        }
    }
    /// Whether somebody reads in the checkout of a run. If so it is taken away later.
    pub(crate) fn looked_at(&self, run: i64) -> bool {
        let yes = self.talks().values().any(|t| t.run == run);
        if yes {
            self.quiet.lock().unwrap_or_else(|e| e.into_inner()).insert(run, Instant::now());
        }
        yes
    }

    fn event(&self, run: i64, m: i64, e: Value) {
        self.say(json!({"type": "talk", "run": run, "message": m, "event": e}))
    }

    /// Something the agent does while it answers: kept for a window that is opened in the middle, and sent on.
    fn hear(&self, m: i64, n: Note) {
        let mut out = vec![];
        let run = {
            let mut talks = self.talks();
            let Some(t) = talks.get_mut(&m) else { return };
            let (at, id) = (t.parts.len(), m.to_string());
            if at >= PARTS && !matches!(n, Note::Draft(_) | Note::Result { .. }) {
                return;
            }
            let part = json!({"at": at});
            match n {
                Note::Draft(text) => {
                    if t.text.is_empty() {
                        out.push(json!({"type": "TEXT_MESSAGE_START", "messageId": id, "role": "assistant"}))
                    }
                    // A second try starts over. The place tells the window from where on the text is new.
                    let from = if text.starts_with(&t.text) { t.text.len() } else { 0 };
                    if text.len() > from {
                        out.push(json!({
                            "type": "TEXT_MESSAGE_CONTENT",
                            "messageId": id,
                            "delta": &text[from..],
                            "metadata": {"at": text[..from].encode_utf16().count()},
                        }));
                    }
                    t.text = text
                }
                Note::Say(text) => {
                    out.push(json!({
                        "type": "TEXT_MESSAGE_CHUNK",
                        "messageId": format!("{id}-{at}"),
                        "role": "assistant",
                        "delta": text,
                        "metadata": part,
                    }));
                    t.parts.push(json!({"kind": "say", "text": text}))
                }
                Note::Think(text) => {
                    let id = format!("{id}-{at}");
                    out.push(json!({"type": "REASONING_START", "messageId": id}));
                    out.push(json!({
                        "type": "REASONING_MESSAGE_CHUNK",
                        "messageId": id,
                        "delta": text,
                        "metadata": part,
                    }));
                    out.push(json!({"type": "REASONING_END", "messageId": id}));
                    t.parts.push(json!({"kind": "think", "text": text}))
                }
                Note::Tool { id: call, text } => {
                    let call = if call.is_empty() { format!("{id}-{at}") } else { call };
                    let name = text.split_whitespace().next().unwrap_or("tool").replace('$', "Bash");
                    out.push(json!({
                        "type": "TOOL_CALL_START",
                        "toolCallId": call,
                        "toolCallName": name,
                        "parentMessageId": id,
                        "metadata": part,
                    }));
                    let args = json!({"text": text}).to_string();
                    out.push(json!({"type": "TOOL_CALL_ARGS", "toolCallId": call, "delta": args}));
                    out.push(json!({"type": "TOOL_CALL_END", "toolCallId": call}));
                    t.parts.push(json!({"kind": "tool", "id": call, "text": text}))
                }
                Note::Result { id: call, ok, text } => {
                    if let Some(p) = t.parts.iter_mut().find(|p| p["id"] == call.as_str()) {
                        p["ok"] = ok.into();
                        p["result"] = text.clone().into();
                        out.push(json!({
                            "type": "TOOL_CALL_RESULT",
                            "messageId": format!("{call}-result"),
                            "toolCallId": call,
                            "content": text,
                            "role": "tool",
                            "metadata": {"ok": ok},
                        }))
                    }
                }
                Note::Log(_) | Note::Session(_) => {}
            }
            t.run
        };
        for e in out {
            self.event(run, m, e)
        }
    }

    fn end(&self, to: &Thread, m: i64, r: Result<Answer>) {
        let (text, mut parts) = self.talks().get(&m).map(|t| (t.text.clone(), t.parts.clone())).unwrap_or_default();
        let ids = |kind: &str| json!({"type": kind, "threadId": to.id(), "runId": m.to_string()});
        let (status, body, answer, mut last) = match r {
            Ok(a) => {
                // Some models say the answer aloud before they hand it in.
                parts.retain(|p| p["kind"] != "say" || !a.reply.contains(p["text"].as_str().unwrap_or("").trim()));
                let mut e = ids("RUN_FINISHED");
                e["outcome"] = match &a.proposal {
                    None => json!({"type": "success"}),
                    Some(p) => json!({"type": "interrupt", "interrupts": [{
                        "id": m.to_string(),
                        "reason": "weir:change",
                        "message": p["task"].as_str().unwrap_or("A change to the document"),
                        "metadata": p,
                    }]}),
                };
                ("ready", a.reply.clone(), Some(a), e)
            }
            Err(e) if matches!(e.downcast_ref(), Some(Stopped(Trouble::Cancelled))) => {
                ("stopped", text.clone(), None, ids("RUN_FINISHED"))
            }
            Err(e) => {
                let code = match e.downcast_ref() {
                    Some(Stopped(Trouble::SignIn(_))) => "sign-in",
                    Some(Stopped(Trouble::Model(_))) => "model",
                    Some(Stopped(Trouble::Quota(_))) => "quota",
                    Some(Stopped(Trouble::Timeout)) => "timeout",
                    _ => "other",
                };
                parts.push(json!({"kind": "trouble", "code": code}));
                let mut out = ids("RUN_ERROR");
                out["message"] = format!("{e:#}").into();
                out["code"] = code.into();
                ("failed", format!("{e:#}"), None, out)
            }
        };
        if !text.is_empty() {
            self.event(to.run, m, json!({"type": "TEXT_MESSAGE_END", "messageId": m.to_string()}))
        }
        let (proposal, cost, tokens) =
            answer.map_or((None, None, 0), |a| (a.proposal.map(|p| p.to_string()), a.cost, a.tokens as i64));
        let kept = self.db.exec(
            "UPDATE messages SET status = ?2, body = ?3, proposal = ?4, parts = ?5, cost_usd = ?6, tokens = ?7, \
             ended_at = ?8 WHERE id = ?1",
            params![m, status, body, proposal, Value::Array(parts).to_string(), cost, tokens, now()],
        );
        if let Err(e) = kept {
            last = ids("RUN_ERROR");
            last["message"] = format!("{e:#}").into()
        }
        self.quiet.lock().unwrap_or_else(|e| e.into_inner()).insert(to.run, Instant::now());
        self.talks().remove(&m);
        self.event(to.run, m, last);
        self.say(json!({"type": "chat", "run": to.run}));
    }

    /// Stop waiting for one answer. What was written so far stays.
    pub fn hush(&self, message: i64) {
        if let Some(t) = self.talks().get(&message) {
            t.token.cancel()
        }
    }
    /// End every conversation about a run and wait until they have let go of its checkout.
    pub(crate) async fn hush_all(&self, run: i64) -> Result<()> {
        let mine =
            |c: &Self| -> usize { c.talks().values().filter(|t| t.run == run).map(|t| t.token.cancel()).count() };
        for _ in 0..200 {
            if mine(self) == 0 {
                return Ok(());
            }
            tokio::time::sleep(Duration::from_millis(50)).await
        }
        bail!("an answer in a conversation does not stop. Try again in a moment")
    }

    /// Accept a proposed change. The steps that check the document run again before anyone can approve it.
    pub async fn apply(self: &Arc<Self>, message: i64) -> Result<Value> {
        let m = self.db.row("SELECT * FROM messages WHERE id = ?1", [message])?.context("message")?;
        if m["status"] != "ready" || m["proposal"].is_null() {
            bail!("there is nothing to apply")
        }
        let id = m["run_id"].as_i64().unwrap();
        let (run, snap, mut st) = self.run(id)?;
        let (step, agent) = (text(&m["step"]), text(&m["agent"]));
        let Some(w) = self.approval_of(&snap, &Thread { run: id, step: &step, agent: &agent })? else {
            bail!("this is not waiting for you any more")
        };
        let pos = |s: &Value| snap.pipeline.steps.iter().position(|x| *s == x.id.as_str());
        let (a, b) = (pos(&m["step"]).context("step")?, pos(&w["step"]).context("step")?);
        let art = self.artifacts(id)?.into_iter().find(|x| x["step"] == m["step"]).context("document")?;
        let p = &m["proposal"];
        if p["version"] != art["version"] {
            bail!("the document changed since this was proposed")
        }
        if self.talks().values().any(|t| t.run == id && t.holds) {
            bail!("the agent is still answering. Read the answer first")
        }
        let asked = self.db.row(
            "SELECT body FROM messages WHERE run_id = ?1 AND step = ?2 AND agent = ?3 AND role = 'person' \
             AND id < ?4 ORDER BY id DESC LIMIT 1",
            params![id, step, agent, message],
        )?;
        if let Some(words) = asked.as_ref().and_then(|m| m["body"].as_str()) {
            said(&snap, &mut st, &snap.pipeline.steps[a], words)
        }
        let checks = &snap.pipeline.steps[a + 1..=b];
        if let Some(edits) = p["edits"].as_array() {
            let new = edit(&art["data"], edits).context("the text to change is no longer there")?;
            self.save_document(&run, &snap, &snap.pipeline.steps[a], &self.values(&run, &snap, &st)?, &new, &[])?;
            self.db.tx(|t| {
                let v = add_artifact(t, id, art["step"].as_str().unwrap(), &new, &me())?;
                t.execute("UPDATE messages SET status = 'applied' WHERE id = ?1", [message])?;
                t.execute("UPDATE waits SET status = 'void' WHERE id = ?1", [w["id"].as_i64()])?;
                stale(t, id, checks)?;
                if st.late.is_empty() {
                    st.at = a + 1
                } else {
                    let rest = st.late.split_off(1);
                    st.late = checks.iter().map(|s| s.id.clone()).collect();
                    st.late.extend(rest)
                }
                for s in checks {
                    st.loops.remove(&s.id);
                }
                audit(
                    t,
                    Some(id),
                    &me(),
                    "changed the document",
                    json!({"step": art["step"], "version": v, "edits": edits}),
                )?;
                save_state(t, id, &st)?;
                t.execute("UPDATE runs SET status = 'running' WHERE id = ?1", [id]).map_err(Into::into)
            })?;
        } else {
            let task = text(&p["task"]);
            st.feedback
                .entry(snap.pipeline.steps[a].id.clone())
                .or_default()
                .push(format!("Agreed with a person: {task}"));
            for s in &snap.pipeline.steps[a..=b] {
                st.loops.remove(&s.id);
            }
            self.db.tx(|t| {
                t.execute("UPDATE messages SET status = 'applied' WHERE id = ?1", [message])?;
                t.execute("UPDATE waits SET status = 'void' WHERE id = ?1", [w["id"].as_i64()])?;
                stale(t, id, &snap.pipeline.steps[a..=b])?;
                st.at = a;
                st.late.clear();
                audit(
                    t,
                    Some(id),
                    &me(),
                    "asked for a change",
                    json!({"step": snap.pipeline.steps[a].id, "task": task}),
                )?;
                save_state(t, id, &st)?;
                t.execute("UPDATE runs SET status = 'running' WHERE id = ?1", [id]).map_err(Into::into)
            })?;
        }
        self.drive(id);
        self.changed(id);
        Ok(json!({"run": id}))
    }

    pub fn dismiss(&self, message: i64) -> Result<()> {
        self.db.exec("UPDATE messages SET status = 'dismissed' WHERE id = ?1 AND status = 'ready'", [message]).map(drop)
    }

    /// Every message of a run, without the work behind the answers.
    pub fn messages(&self, run: i64) -> Result<Vec<Value>> {
        self.db.rows(
            "SELECT id, step, agent, role, body, quote, proposal, status, created_at FROM messages \
             WHERE run_id = ?1 ORDER BY id",
            [run],
        )
    }

    /// One conversation, with what is being written right now.
    pub fn conversation(&self, run: i64, step: &str, agent: &str) -> Result<Value> {
        let (r, snap, _) = self.run(run)?;
        let place = snap.pipeline.steps.iter().find(|s| s.id == step).context("no such step")?;
        let a = snap.agents.get(agent).context("no such agent")?;
        let mut messages = self.db.rows(
            "SELECT * FROM messages WHERE run_id = ?1 AND step = ?2 AND agent = ?3 ORDER BY id",
            params![run, step, agent],
        )?;
        for m in messages.iter_mut().filter(|m| m["status"] == "pending") {
            if let Some(t) = self.talks().get(&m["id"].as_i64().unwrap_or(0)) {
                m["body"] = t.text.clone().into();
                m["parts"] = Value::Array(t.parts.clone())
            }
        }
        let work = self.db.row(
            "SELECT id, status, error, result, started_at, ended_at FROM agent_runs WHERE run_id = ?1 AND step = ?2 \
             AND agent = ?3 ORDER BY id DESC LIMIT 1",
            params![run, step, agent],
        )?;
        let approval = self.approval_of(&snap, &Thread { run, step, agent })?;
        Ok(json!({
            "run": {"id": run, "title": r["title"], "status": r["status"], "pipeline": r["pipeline"]},
            "step": {"id": step, "name": place.title(), "code": place.writes_code()},
            "agent": {"id": agent, "name": a.name, "model": a.model, "runner": a.runner, "color": a.color,
                "connection": a.connection, "update": runner::update_command(&a.runner)},
            "work": work.map(|w| json!({
                "id": w["id"],
                "status": w["status"],
                "error": w["error"],
                "title": w["result"]["title"],
                "conclusion": w["result"]["conclusion"],
                "started_at": w["started_at"],
                "ended_at": w["ended_at"],
            })),
            "messages": messages,
            "approval": approval.map(|w| w["id"].clone()),
            "silent": self.silent(run, step, agent)?,
        }))
    }
}

/// Whether the code of a run can be read during a conversation.
#[derive(Clone, Copy, PartialEq)]
enum Code {
    Here,
    Gone,
    /// The run has no repository.
    None,
}

/// An agent that could not answer. Keeps the kind, so that the window can say what to do.
#[derive(Debug)]
struct Stopped(Trouble);
impl std::fmt::Display for Stopped {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.0.fmt(f)
    }
}
impl std::error::Error for Stopped {}

/// What a person says beside an open approval.
fn reading(step: &Step, words: &str) -> String {
    let how = if step.writes_code() {
        "You cannot change files during this conversation. When a change is wanted, describe it in \
         `task` so that it can be carried out after the person agrees. Leave `edits` empty."
    } else {
        "When a change to the document is wanted, put it in `edits`: \
         `find` is text copied exactly from the current body or conclusion, long enough to appear once, \
         and `replace` is what it becomes. If the change is too large for that, leave `edits` empty and \
         describe it in `task`."
    };
    format!(
        "A person is reading your result and says:\n\n{words}\n\n\
         Answer in `reply`, briefly and honestly. If they only ask something, just answer. \
         Do not agree with something that is wrong: say why. {how} Nothing changes until the person \
         accepts it, and you cannot approve anything."
    )
}

/// What a person says when they look at a run in the history.
fn looking_back(words: &str) -> String {
    format!(
        "A person looks at this run and says to you:\n\n{words}\n\n\
         Answer in `reply`, in plain words and no longer than the question needs. Markdown is fine. \
         When you are not sure, read the files again instead of guessing, and say where you found it. \
         Do not agree with something that is wrong: say why. \
         You cannot change files, run commands or approve anything in this conversation. \
         When the person wants something changed, describe it in `task`, complete enough to be carried out by \
         someone who has not read this conversation. It is carried out only if the person agrees. \
         Otherwise leave `task` empty. Always leave `edits` empty."
    )
}

/// The change an answer proposes, in the form in which it can be carried out.
fn offer(result: &Value, doc: Option<&Value>, step: &Step, approval: bool) -> Option<Value> {
    let edits: Vec<Value> = result["edits"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|e| e["find"].as_str().is_some_and(|f| !f.is_empty()) && e["find"] != e["replace"])
        .cloned()
        .collect();
    let version = doc.map_or(Value::Null, |a| a["version"].clone());
    let fits = approval && !step.writes_code() && !edits.is_empty();
    if fits && doc.is_some_and(|a| edit(&a["data"], &edits).is_some()) {
        return Some(json!({"version": version, "edits": edits}));
    }
    let task = text(&result["task"]).trim().to_string();
    if edits.is_empty() && task.is_empty() {
        return None;
    }
    let mut out = json!({"version": version});
    if approval && task.is_empty() {
        // Too large to apply as it is, so the edits become the task.
        let changes: Vec<String> =
            edits.iter().map(|e| format!("Change \"{}\" to \"{}\"", text(&e["find"]), text(&e["replace"]))).collect();
        out["task"] = changes.join("\n").into()
    } else if !task.is_empty() {
        out["task"] = task.into()
    } else {
        // Shown as what goes and what comes. The window puts it into words when the step is done again.
        out["edits"] = json!(edits)
    }
    Some(out)
}

/// Replace each passage, which has to appear exactly once across the readable parts.
pub fn edit(doc: &Value, edits: &[Value]) -> Option<Value> {
    let mut d = doc.clone();
    for e in edits {
        let (find, new) = (e["find"].as_str()?, e["replace"].as_str()?);
        let hits: Vec<&str> =
            ["conclusion", "body"].into_iter().filter(|k| d[*k].as_str().is_some_and(|t| t.contains(find))).collect();
        if hits.is_empty()
            || d["conclusion"].as_str().unwrap_or("").matches(find).count()
                + d["body"].as_str().unwrap_or("").matches(find).count()
                != 1
        {
            return None;
        }
        d[hits[0]] = d[hits[0]].as_str()?.replacen(find, new, 1).into();
    }
    Some(d)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_edit_has_to_match_exactly_one_place() {
        let d = json!({"conclusion": "Do A.", "body": "Do B. Do C. Do C."});
        let e = |f: &str, r: &str| vec![json!({"find": f, "replace": r})];
        assert_eq!(edit(&d, &e("Do B.", "Skip B.")).unwrap()["body"], "Skip B. Do C. Do C.");
        assert_eq!(edit(&d, &e("Do A.", "x")).unwrap()["conclusion"], "x");
        assert!(edit(&d, &e("Do C.", "x")).is_none() && edit(&d, &e("Do Z.", "x")).is_none());
    }
}

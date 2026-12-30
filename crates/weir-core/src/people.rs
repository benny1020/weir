//! Where people decide: approvals, questions and failures.
//!
//! Nothing in here can be reached by an extension or the command line. An
//! approval names the exact versions and commit that were on screen, and is
//! refused when either has moved.

use std::sync::Arc;

use anyhow::{Context as _, Result, bail};
use rusqlite::params;
use serde_json::{Value, json};

use crate::agents::{is_test, steers_checks};
use crate::check::duration;
use crate::engine::*;
use crate::expr::{self, text};
use crate::git;
use crate::model::*;
use crate::store::{after, now, row};
use crate::work::{self, Part, Work, inner};
use crate::ws::Snapshot;

pub fn me() -> String {
    std::env::var("USER").ok().filter(|u| !u.is_empty()).unwrap_or_else(|| "me".into())
}

/// What a person says holds for every later agent as well, or a reviewer would send it back as unfounded.
pub(crate) fn said(snap: &Snapshot, st: &mut State, step: &Step, words: &str) {
    let about = if snap.settings.language == "en" {
        format!("What a person said about {}", step.title())
    } else {
        format!("{}에 대해 사람이 한 말", step.title())
    };
    let words = crate::prompt::cut(words.trim(), 4000);
    // No step: it still holds when that step is done again.
    st.choices.push(json!({"question": about, "label": words, "step": ""}))
}

/// Whether this step is left out whatever happens, such as a merge in a repository without GitHub.
fn never(s: &Step, ctx: &Value) -> bool {
    let Some(w) = s.when.as_deref() else { return false };
    let fixed = expr::paths(w).is_ok_and(|p| !p.is_empty() && p.iter().all(|q| q[0] == "repository"));
    fixed && !expr::is_true(w, ctx).unwrap_or(true)
}

const UNDONE: &str = "Your last try did not finish, so the files were set back to how they were before it. \
    What you changed in it is not there any more.";

/// Where a step that is taken back began.
struct Began {
    sha: Option<String>,
    stays: bool,
}

/// How to do a step again.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Redo {
    /// On top of the work that is there. The agents of the step go on in their own conversation.
    OnTop,
    /// From the commit before the step, as if it had never been done.
    Before,
    /// Everything from the beginning, on an empty branch.
    Start,
}
impl Redo {
    pub fn of(v: &Value) -> Result<Redo> {
        Ok(match v.as_str() {
            None | Some("top") => Redo::OnTop,
            Some("before") => Redo::Before,
            Some("start") => Redo::Start,
            Some(x) => bail!("`{x}` is not a way to run again"),
        })
    }
}

impl Core {
    /// Returns false when nobody has to approve this change.
    pub(crate) fn open_approval(
        self: &Arc<Self>,
        run: &Value,
        snap: &Snapshot,
        st: &mut State,
        step: &Step,
    ) -> Result<bool> {
        let id = run["id"].as_i64().unwrap();
        let change = self.change(run, snap)?;
        let later = self.not_yet(id, snap)?;
        let free = match step.seats {
            Some(Seats::Count(0)) => true,
            // Work that came from outside always gets a person, however small it is. So does a check that has not passed.
            Some(Seats::Risk) => change["risk"] == "low" && run["source"] == "manual" && later.is_empty(),
            _ => false,
        };
        if free {
            advance(st);
            self.db.tx(|t| {
                t.execute(
                    "INSERT INTO step_runs(run_id, step, attempt, status, output, started_at, ended_at) \
                     VALUES(?1, ?2, 1, 'done', ?3, ?4, ?4)",
                    params![id, step.id, json!({"approved": "not needed", "risk": change["risk"]}).to_string(), now()],
                )?;
                audit(
                    t,
                    Some(id),
                    "weir",
                    "no approval needed",
                    json!({"step": step.id, "risk": change["risk"], "files": change["files"]}),
                )?;
                save_state(t, id, st)
            })?;
            return Ok(false);
        }
        let idx = snap.pipeline.steps.iter().position(|s| s.id == step.id).unwrap();
        let shown: Vec<Value> = self
            .artifacts(id)?
            .into_iter()
            .filter(|a| if step.show.is_empty() { true } else { step.show.iter().any(|s| a["step"] == s.as_str()) })
            .collect();
        let decisions: Vec<Value> = shown
            .iter()
            .flat_map(|a| {
                a["data"]["decisions"].as_array().cloned().unwrap_or_default().into_iter().enumerate().map(
                    |(i, mut d)| {
                        d["key"] = format!("{}/{i}", text(&a["step"])).into();
                        d["step"] = a["step"].clone();
                        d
                    },
                )
            })
            .filter(|d| {
                d["options"].as_array().is_some_and(|o| o.len() > 1)
                    && !st.choices.iter().any(|c| c["question"] == d["question"])
            })
            .collect();
        let mut look = vec![];
        let work = Work::there(run, snap);
        if let (Some(work), Some(b)) = (&work, work::base(run)) {
            let guard = self.guard(snap)?;
            for c in work.changed(b)? {
                let why = if guard.is_match(&c.path) {
                    "protected"
                } else if is_test(inner(&c.path)) && c.kind != "add" {
                    "test"
                } else if steers_checks(inner(&c.path)) {
                    "checks"
                } else if c.binary {
                    "binary"
                } else {
                    continue;
                };
                look.push(json!({"path": c.path, "why": why}));
            }
        }
        // Time to take it back, when something outside changes before anyone is asked again.
        let ctx = self.values(run, snap, st)?;
        let ahead: Vec<&Step> = snap.pipeline.steps[idx + 1..].iter().filter(|s| !never(s, &ctx)).collect();
        let next = ahead.iter().take_while(|s| !s.is_approval()).any(|s| self.changes_outside(snap, s));
        let undo = step.undo_window.unwrap_or(if next { 60 } else { 0 });
        let artifacts: Vec<Value> = shown
            .iter()
            .map(|a| json!({"step": a["step"], "version": a["version"], "title": a["data"]["title"]}))
            .collect();
        let sha = work.and_then(|w| w.head().ok());
        let payload = json!({
            "artifacts": artifacts,
            "sha": sha,
            "decisions": decisions,
            "must_view": look,
            "undo": undo,
            "change": change,
            "overruled": self.overruled(id, snap)?,
            "later": later,
            "chat_with": step.chat_with,
            "next": ahead.first().map(|s| s.title()),
        });
        let due = step.due.as_deref().and_then(duration).map(after);
        let w = self.db.tx(|t| open_wait(t, id, step, "approval", payload, due))?;
        self.asked(&run["title"], id, w, "approval");
        self.say(json!({"type": "run", "run": id}));
        Ok(true)
    }

    fn wait(&self, id: i64) -> Result<Value> {
        self.db.row("SELECT * FROM waits WHERE id = ?1", [id])?.with_context(|| format!("request {id} does not exist"))
    }

    /// A person's decision. Only the app's own window calls this.
    pub async fn decide(self: &Arc<Self>, wait: i64, d: &Value) -> Result<Value> {
        let w = self.wait(wait)?;
        if w["status"] != "open" {
            bail!("this was already decided or is out of date")
        }
        let id = w["run_id"].as_i64().unwrap();
        let (run, snap, mut st) = self.run(id)?;
        let step = snap.pipeline.steps.iter().find(|s| w["step"] == s.id.as_str()).context("step")?.clone();
        let act = d["action"].as_str().unwrap_or("");
        let close = |t: &rusqlite::Transaction, status: &str| -> Result<()> {
            if t.execute(
                "UPDATE waits SET status = ?2, decision = ?3, decided_at = ?4 WHERE id = ?1 AND status = 'open'",
                params![wait, status, d.to_string(), now()],
            )? != 1
            {
                bail!("this was already decided")
            }
            Ok(())
        };
        let go = |t: &rusqlite::Transaction, st: &State| -> Result<()> {
            save_state(t, id, st)?;
            t.execute("UPDATE runs SET status = 'running', error = NULL WHERE id = ?1", [id])?;
            Ok(())
        };
        match (w["kind"].as_str().unwrap_or(""), act) {
            ("approval", "approve") => {
                // Only the agent of the document. Others can be talked to without holding anything up.
                if self.answering(id, w["payload"]["chat_with"].as_str().unwrap_or(""), None)? {
                    bail!("the agent is still answering. Read the answer first")
                }
                let p = &w["payload"];
                let latest = self.artifacts(id)?;
                for a in p["artifacts"].as_array().into_iter().flatten() {
                    if !latest.iter().any(|l| l["step"] == a["step"] && l["version"] == a["version"]) {
                        bail!("the document changed after it was shown. Look at the new version first")
                    }
                }
                if d["versions"].is_array()
                    && d["versions"]
                        != p["artifacts"]
                            .as_array()
                            .unwrap()
                            .iter()
                            .map(|a| json!([a["step"], a["version"]]))
                            .collect::<Value>()
                {
                    bail!("the document on screen is not the newest one")
                }
                let sha = Work::there(&run, &snap).and_then(|w| w.head().ok());
                if p["sha"] != json!(sha) {
                    bail!("the code changed after it was shown. Look at it again first")
                }
                let mut picked = vec![];
                for q in p["decisions"].as_array().into_iter().flatten() {
                    let key = text(&q["key"]);
                    let c = &d["choices"][&key];
                    let label = q["options"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .find(|o| o["id"] == *c)
                        .map(|o| text(&o["label"]))
                        .or_else(|| c["text"].as_str().filter(|t| !t.trim().is_empty()).map(str::to_string));
                    let Some(label) = label else { bail!("choose an answer first: {}", text(&q["question"])) };
                    picked.push(json!({"question": q["question"], "label": label, "step": w["step"]}));
                }
                let seen: Vec<String> = d["viewed"].as_array().into_iter().flatten().map(text).collect();
                if let Some(m) =
                    p["must_view"].as_array().into_iter().flatten().find(|m| !seen.contains(&text(&m["path"])))
                {
                    bail!("look at {} first", text(&m["path"]))
                }
                if let Some(n) = d["note"].as_str().filter(|n| !n.trim().is_empty()) {
                    picked.push(json!({"question": step.title(), "label": n, "step": w["step"]}))
                }
                let undo = p["undo"].as_i64().unwrap_or(0);
                self.db.tx(|t| {
                    if t.execute(
                        "UPDATE waits SET status = 'approved', decision = ?2, decided_at = ?3, effective_at = ?4 \
                         WHERE id = ?1 AND status = 'open'",
                        params![
                            wait,
                            json!({"action": "approve", "choices": picked, "by": me()}).to_string(),
                            now(),
                            after(chrono::Duration::seconds(undo))
                        ],
                    )? != 1
                    {
                        bail!("this was already decided")
                    }
                    audit(
                        t,
                        Some(id),
                        &me(),
                        "approve",
                        json!({"step": step.id, "artifacts": p["artifacts"], "sha": sha, "choices": picked}),
                    )
                })?;
                if undo == 0 {
                    self.proceed(wait)?;
                }
            }
            ("approval", "reject") => {
                let why = d["reason"].as_str().filter(|r| !r.trim().is_empty()).context("say why")?;
                self.db.tx(|t| {
                    close(t, "rejected")?;
                    audit(
                        t,
                        Some(id),
                        &me(),
                        "reject",
                        json!({"step": step.id, "reason": why, "artifacts": w["payload"]["artifacts"]}),
                    )?;
                    t.execute(
                        "UPDATE runs SET status = 'rejected', error = ?2, ended_at = ?3 WHERE id = ?1",
                        params![id, why, now()],
                    )
                    .map_err(Into::into)
                })?;
                self.room(id).clear();
            }
            ("question", "answer") => {
                let mut said = vec![];
                for (i, q) in w["payload"]["questions"].as_array().into_iter().flatten().enumerate() {
                    let a = text(&d["answers"][i]);
                    if a.trim().is_empty() {
                        bail!("answer every question: {}", text(&q["question"]))
                    }
                    st.choices.push(json!({"question": q["question"], "label": a, "step": w["step"]}));
                    said.push(json!([q["question"], a]));
                }
                if step.uses == "core/ask" {
                    self.db.tx(|t| {
                        t.execute(
                            "INSERT INTO step_runs(run_id, step, attempt, status, output, started_at, ended_at) \
                             VALUES(?1, ?2, 1, 'done', ?3, ?4, ?5)",
                            params![
                                id,
                                step.id,
                                json!({"answer": text(&d["answers"][0]), "text": text(&d["answers"][0])}).to_string(),
                                w["created_at"].as_str(),
                                now()
                            ],
                        )
                        .map(drop)
                        .map_err(Into::into)
                    })?;
                    advance(&mut st);
                }
                self.db.tx(|t| {
                    close(t, "done")?;
                    audit(t, Some(id), &me(), "answer", json!({"step": step.id, "answers": said}))?;
                    go(t, &st)
                })?;
            }
            ("failed" | "unclear" | "limit", "retry") => {
                if let Some(n) = d["note"].as_str().filter(|n| !n.trim().is_empty()) {
                    st.feedback.entry(step.id.clone()).or_default().push(format!("From a person: {n}"));
                    said(&snap, &mut st, &step, n)
                }
                st.loops.retain(|k, _| k != &step.id && k != &format!("{}: broke", step.id));
                let more = d["add_usd"].as_f64().unwrap_or(0.0).clamp(0.0, 1000.0);
                if w["kind"] == "limit" && more <= 0.0 && self.over_budget(id, &snap)?.is_some() {
                    bail!("say how much more this run may use")
                }
                self.db.tx(|t| {
                    close(t, "done")?;
                    t.execute("UPDATE step_runs SET stale = 1 WHERE run_id = ?1 AND step = ?2", params![id, step.id])?;
                    t.execute("UPDATE runs SET extra_usd = extra_usd + ?2 WHERE id = ?1", params![id, more])?;
                    audit(
                        t,
                        Some(id),
                        &me(),
                        "try again",
                        json!({"step": step.id, "kind": w["kind"], "note": d["note"], "add_usd": more}),
                    )?;
                    go(t, &st)
                })?;
            }
            // "It did go through" or "go on without it".
            ("failed" | "unclear", "skip") => {
                let why = d["note"].as_str().unwrap_or("").trim();
                let overrule = w["payload"]["overrule"] == 1;
                let open = self.conflicts(&run, &snap, &st);
                if step.writes_code() && !open.is_empty() {
                    bail!("the marks of a conflict are still in {}, so this step cannot be skipped", open.join(", "))
                }
                // One yes cannot say how far it got in each of them.
                if w["kind"] == "unclear" && !snap.along.is_empty() && self.of_host(&snap, &step.uses) {
                    bail!("this step goes from one repository to the next, so try it again. It does nothing twice")
                }
                if step.lock && w["kind"] == "failed" && !overrule {
                    bail!("the team standard requires this step, so it cannot be skipped")
                }
                let mut output = json!({"confirmed_by": me(), "kind": w["kind"]});
                // Something did not hold, and a person goes on all the same. The last approval shows it once more.
                if w["kind"] == "failed" {
                    if why.is_empty() {
                        bail!("say why it goes on although this did not pass")
                    }
                    said(&snap, &mut st, &step, why);
                    output["overruled"] = json!({"reason": why, "said": w["payload"]["message"]})
                }
                advance(&mut st);
                self.db.tx(|t| {
                    close(t, "done")?;
                    t.execute(
                        "INSERT INTO step_runs(run_id, step, attempt, status, output, started_at, ended_at) \
                         VALUES(?1, ?2, 1, 'done', ?3, ?4, ?4)",
                        params![id, step.id, output.to_string(), now()],
                    )?;
                    audit(
                        t,
                        Some(id),
                        &me(),
                        match (overrule, w["kind"] == "unclear") {
                            (true, _) => "overruled the review",
                            (_, true) => "confirmed",
                            _ => "skipped",
                        },
                        json!({"step": step.id, "message": w["payload"]["message"], "reason": why}),
                    )?;
                    go(t, &st)
                })?;
            }
            (_, "stop") => self.stop(id).await?,
            (_, "restart") => {
                return self
                    .restart(
                        id,
                        d["step"].as_str().context("which step")?,
                        d["note"].as_str().unwrap_or(""),
                        Redo::of(&d["how"])?,
                    )
                    .await;
            }
            (k, a) => bail!("`{a}` is not something you can do here ({k})"),
        }
        self.drive(id);
        self.changed(id);
        Ok(json!({"run": id}))
    }

    /// The time to take an approval back is over: the run goes on. The engine looks for these all the time and a person
    /// may press the button in the same moment, so only the process that moves the runs does it, and one at a time.
    pub(crate) fn proceed(self: &Arc<Self>, wait: i64) -> Result<()> {
        if !self.leads() {
            return Ok(());
        }
        let _one = self.going_on.lock().unwrap_or_else(|e| e.into_inner());
        let w = self.wait(wait)?;
        if w["status"] != "approved" {
            return Ok(());
        }
        let id = w["run_id"].as_i64().unwrap();
        let (run, snap, mut st) = self.run(id)?;
        let chosen = w["decision"]["choices"].as_array().cloned().unwrap_or_default();
        // The saved plan gets the decisions as well, so the repository tells the whole story.
        if !chosen.is_empty() {
            let ctx = self.values(&run, &snap, &st)?;
            for a in self.artifacts(id)? {
                let Some(step) = snap.pipeline.steps.iter().find(|s| a["step"] == s.id.as_str() && s.save_as.is_some())
                else {
                    continue;
                };
                if w["payload"]["artifacts"].as_array().into_iter().flatten().any(|x| x["step"] == a["step"]) {
                    self.save_document(&run, &snap, step, &ctx, &a["data"], &chosen)?;
                }
            }
        }
        st.choices.extend(chosen);
        advance(&mut st);
        let gone = self.db.tx(|t| {
            if t.execute("UPDATE waits SET status = 'done' WHERE id = ?1 AND status = 'approved'", [wait])? != 1 {
                return Ok(true);
            }
            let approved = json!({
                "approved": w["decision"]["by"],
                "artifacts": w["payload"]["artifacts"],
                "sha": w["payload"]["sha"],
            });
            t.execute(
                "INSERT INTO step_runs(run_id, step, attempt, status, output, started_at, ended_at) \
                 VALUES(?1, ?2, 1, 'done', ?3, ?4, ?5)",
                params![
                    id,
                    w["step"].as_str(),
                    approved.to_string(),
                    w["created_at"].as_str(),
                    w["decided_at"].as_str()
                ],
            )?;
            save_state(t, id, &st)?;
            t.execute("UPDATE runs SET status = 'running' WHERE id = ?1", [id])?;
            Ok(false)
        })?;
        if !gone {
            self.drive(id);
            self.changed(id)
        }
        Ok(())
    }

    pub fn undo(&self, wait: i64) -> Result<()> {
        let w = self.wait(wait)?;
        self.db.tx(|t| {
            if t.execute(
                "UPDATE waits SET status = 'open', decision = NULL, decided_at = NULL, effective_at = NULL \
                 WHERE id = ?1 AND status = 'approved' AND effective_at > ?2",
                params![wait, now()],
            )? != 1
            {
                bail!("it already went on")
            }
            audit(t, w["run_id"].as_i64(), &me(), "took the approval back", json!({"step": w["step"]}))
        })?;
        self.changed(w["run_id"].as_i64().unwrap());
        Ok(())
    }
    pub fn go_now(self: &Arc<Self>, wait: i64) -> Result<()> {
        // From here on it can no longer be taken back.
        if self
            .db
            .exec("UPDATE waits SET effective_at = ?2 WHERE id = ?1 AND status = 'approved'", params![wait, now()])?
            != 1
        {
            bail!("this is not approved")
        }
        self.proceed(wait)
    }

    pub async fn stop(&self, run: i64) -> Result<()> {
        // The state first: while it still says running, the engine would pick the run up again.
        if self.db.exec(
            "UPDATE runs SET status = 'stopped', ended_at = ?2 WHERE id = ?1 \
             AND status NOT IN ('done', 'rejected', 'stopped')",
            params![run, now()],
        )? == 0
        {
            return Ok(());
        }
        self.halt(run).await;
        let _ = self.hush_all(run).await;
        self.db.tx(|t| {
            t.execute("UPDATE waits SET status = 'void' WHERE run_id = ?1 AND status IN ('open', 'approved')", [run])?;
            t.execute(
                "UPDATE step_runs SET status = 'cancelled', ended_at = ?2 WHERE run_id = ?1 \
                 AND status IN ('running', 'sleeping')",
                params![run, now()],
            )?;
            audit(t, Some(run), &me(), "stop", json!({}))
        })?;
        self.room(run).clear();
        self.changed(run);
        Ok(())
    }
    pub async fn pause(&self, run: i64) -> Result<()> {
        if self.db.exec("UPDATE runs SET status = 'paused' WHERE id = ?1 AND status IN ('running', 'queued')", [run])?
            == 0
        {
            bail!("only a working run can be paused")
        }
        self.halt(run).await;
        self.changed(run);
        Ok(())
    }
    pub fn resume(self: &Arc<Self>, run: i64) -> Result<()> {
        if self.db.exec("UPDATE runs SET status = 'running' WHERE id = ?1 AND status = 'paused'", [run])? == 0 {
            bail!("this run is not paused")
        }
        self.drive(run);
        self.changed(run);
        Ok(())
    }

    /// Go back to a step and run again from there, also when the run has long ended. Approvals and results from
    /// there on no longer count.
    pub async fn restart(self: &Arc<Self>, run: i64, from: &str, note: &str, how: Redo) -> Result<Value> {
        let (was, snap, st) = self.run(run)?;
        let to = snap.pipeline.steps.iter().position(|s| s.id == from).context("no such step")?;
        if to > st.at {
            // Or going "back" would be a way past an approval.
            bail!("the run has not come to this step yet")
        }
        self.db.exec("UPDATE runs SET status = 'paused' WHERE id = ?1", [run])?;
        if !self.halt(run).await {
            // It would set the files back to where it began, after they were set back to somewhere else.
            bail!("the step that is going on has not stopped yet. The run is paused, so try again in a moment")
        }
        // The conversations as well: they read in the checkout that is set back now.
        let r = match self.hush_all(run).await {
            Ok(()) => self.go_back(run, from, note, how),
            Err(e) => Err(e),
        };
        if r.is_err() && !["running", "queued", "sleeping"].contains(&was["status"].as_str().unwrap_or("")) {
            // Nothing has changed, so it stays what it was.
            self.db.exec("UPDATE runs SET status = ?2 WHERE id = ?1", params![run, was["status"].as_str()])?;
        }
        let done = r?;
        self.drive(run);
        self.changed(run);
        Ok(done)
    }

    /// The commit where nothing of the later steps is left: where the first of them began, as far as that is still in
    /// the checkout. What a step in front of them has changed since then is kept, except for those that `caught` up.
    fn began(
        &self,
        run: i64,
        (front, back): (&[Step], &[Step]),
        caught: &[String],
        holds: &dyn Fn(&str) -> bool,
    ) -> Result<Began> {
        let runs = self.db.rows(
            "SELECT step, start_sha, end_sha, stale FROM step_runs WHERE run_id = ?1 AND start_sha IS NOT NULL \
             ORDER BY id",
            [run],
        )?;
        let is = |r: &Value, list: &[Step]| list.iter().any(|s| r["step"] == s.id.as_str());
        let changed = |r: &Value| r["end_sha"].is_string() && r["end_sha"] != r["start_sha"];
        let own = |r: &Value| is(r, front) && !caught.iter().any(|c| r["step"] == c.as_str());
        let kept = runs.iter().rposition(|r| r["stale"] == 0 && own(r) && changed(r)).map_or(0, |x| x + 1);
        let (before, since) = runs.split_at(kept);
        let mut starts = since.iter().filter(|r| is(r, back)).filter_map(|r| r["start_sha"].as_str());
        Ok(Began {
            sha: starts.find(|sha| holds(sha)).map(str::to_string),
            // The step in front was changed on top of what these had done, so that cannot be taken out from under it.
            stays: before.iter().any(|r| is(r, back) && changed(r) && r["end_sha"].as_str().is_some_and(holds)),
        })
    }

    /// `stays`: code of the step is still there although it was to be taken back. `merged`: all of it was in the base
    /// branch already, so it goes on from there.
    fn go_back(&self, run: i64, from: &str, note: &str, how: Redo) -> Result<Value> {
        let (r, snap, mut st) = self.run(run)?;
        let i = snap.pipeline.steps.iter().position(|s| s.id == from).context("no such step")?;
        let i = if how == Redo::Start { 0 } else { i };
        let (front, after_it) = snap.pipeline.steps.split_at(i);
        let mut stays = false;
        // What was merged already, for whoever goes on: that repository starts again from its newest state.
        let mut merged: Vec<String> = vec![];
        let mut whole = false;
        if let Some(work) = self.place(&r, &snap) {
            let mut new: Vec<&Part> = vec![];
            for p in work.parts() {
                if let Some(newest) = self.merged(&r, p)? {
                    self.renew(&self.run(run)?.0, &work, p, &newest)?;
                    let place = if work.several() { format!(" in `{}`", p.repo.name) } else { String::new() };
                    merged.push(format!(
                        "What this run did{place} was merged into `{}`, and it goes on from the newest state of that \
                         branch. Look at the files before you change them: others may have changed or reverted parts \
                         of it since.",
                        p.repo.base
                    ));
                    new.push(p)
                }
            }
            whole = new.len() == work.parts().len();
            if !whole {
                self.prepare_tree(&self.run(run)?.0, &snap, how == Redo::Start)?;
                let (r, ..) = self.run(run)?;
                let work = Work::there(&r, &snap).context("the repository is gone")?;
                let base = work::base(&r).unwrap_or("").to_string();
                let is_new = |p: &Part| new.iter().any(|n| n.front == p.front);
                let holds = |all: &str| {
                    let old = |p: &&Part| !is_new(p);
                    work.parts().iter().filter(old).all(|p| p.at(all).is_ok_and(|sha| git::holds(&p.dir, sha)))
                };
                let sha = match how {
                    // Only what a stopped step left lying about goes.
                    Redo::OnTop => Some(work.head()?),
                    Redo::Before => {
                        let b = self.began(run, (front, after_it), &st.caught, &holds)?;
                        stays = b.stays;
                        b.sha
                    }
                    Redo::Start => Some(base.clone()),
                };
                if let Some(sha) = sha {
                    work.reset(&work.each(|p| if is_new(p) { git::head(&p.dir) } else { Ok(p.at(&sha)?.into()) })?)?
                }
                // The base may have been brought in later than that.
                let fork = work.each(|p| match p.at(&base)? {
                    b if git::holds(&p.dir, b) => Ok(b.into()),
                    b => git::git(&p.dir, &["merge-base", "HEAD", b]),
                })?;
                if fork != base {
                    self.db.exec("UPDATE runs SET base_sha = ?2 WHERE id = ?1", params![run, fork])?;
                }
            }
        }
        let ids: Vec<&str> = after_it.iter().map(|s| s.id.as_str()).collect();
        st.at = i;
        st.skipped.retain(|s| !ids.contains(&s.as_str()));
        for s in std::mem::take(&mut st.late) {
            if !st.caught.contains(&s) {
                st.caught.push(s)
            }
        }
        // What they said was about the change that is made anew. If that is large again, they come again.
        let caught: Vec<&Step> = front.iter().filter(|s| st.caught.contains(&s.id)).collect();
        st.skipped.extend(caught.iter().map(|s| s.id.clone()));
        st.caught.clear();
        st.loops.clear();
        st.choices.retain(|c| !ids.contains(&c["step"].as_str().unwrap_or("")));
        for s in after_it {
            st.feedback.remove(&s.id);
            st.parts.remove(&s.id);
        }
        if how == Redo::Start {
            st.choices.clear()
        }
        let step = &snap.pipeline.steps[i];
        st.marked = self.conflicts(&self.run(run)?.0, &snap, &st);
        if how != Redo::OnTop {
            let last = self.db.row("SELECT max(id) AS id FROM agent_runs WHERE run_id = ?1", [run])?;
            st.anew = last.and_then(|l| l["id"].as_i64()).unwrap_or(0)
        }
        // Whoever turned the work down has said why. A person who sends it back does not have to repeat it.
        let no = self.current_wait(run)?.filter(|w| {
            let p = &w["payload"];
            w["kind"] == "failed" && p["need"].is_null() && p["broke"] != true && w["step"] != step.id.as_str()
        });
        if let (Some(w), true) = (no, how != Redo::Start) {
            let who = snap.pipeline.steps.iter().find(|s| w["step"] == s.id.as_str());
            let why = who.map(|s| crate::prompt::sent_back(s, &text(&w["payload"]["message"])));
            st.feedback.entry(step.id.clone()).or_default().extend(why)
        }
        if !merged.is_empty() {
            st.feedback.entry(step.id.clone()).or_default().extend(merged)
        }
        st.resume.clear();
        if how == Redo::OnTop {
            // Reviewers of later steps start afresh. Only who does the work remembers it.
            let mine = self.db.rows(
                "SELECT agent, session FROM agent_runs WHERE run_id = ?1 AND step = ?2 AND session IS NOT NULL \
                 ORDER BY id",
                params![run, step.id],
            )?;
            let mine: std::collections::BTreeMap<_, _> =
                mine.iter().map(|a| (text(&a["agent"]), text(&a["session"]))).collect();
            let last = self.db.row(
                "SELECT status FROM step_runs WHERE run_id = ?1 AND step = ?2 ORDER BY id DESC LIMIT 1",
                params![run, step.id],
            )?;
            if step.writes_code() && !mine.is_empty() && last.is_some_and(|l| l["status"] != "done") {
                // The conversation remembers changes that are no longer there.
                st.feedback.entry(step.id.clone()).or_default().push(UNDONE.into())
            }
            if !mine.is_empty() {
                st.resume.insert(step.id.clone(), mine);
            }
        }
        if !note.trim().is_empty() {
            let where_ = if how == Redo::OnTop { ", to be changed in the work that is there" } else { "" };
            st.feedback.entry(step.id.clone()).or_default().push(format!("From a person{where_}: {note}"));
            said(&snap, &mut st, step, note)
        }
        self.db.tx(|t| {
            t.execute("UPDATE waits SET status = 'void' WHERE run_id = ?1 AND status IN ('open', 'approved')", [run])?;
            t.execute(
                "UPDATE step_runs SET status = 'cancelled', ended_at = ?2 WHERE run_id = ?1 \
                 AND status IN ('running', 'sleeping')",
                params![run, now()],
            )?;
            stale(t, run, after_it)?;
            for s in &caught {
                stale(t, run, std::slice::from_ref(s))?;
                leave_out(t, run, s)?
            }
            audit(
                t,
                Some(run),
                &me(),
                if how == Redo::Start { "start over" } else { "run again" },
                json!({"from": step.id, "note": note, "on_top": how == Redo::OnTop}),
            )?;
            save_state(t, run, &st)?;
            t.execute("UPDATE runs SET status = 'running', error = NULL, ended_at = NULL WHERE id = ?1", [run])
                .map(drop)
                .map_err(Into::into)
        })?;
        Ok(json!({"run": run, "stays": stays, "merged": whole}))
    }

    pub fn open_waits(&self) -> Result<Vec<Value>> {
        self.db.rows(
            "SELECT w.id, w.run_id, w.step, w.kind, w.status, w.payload, w.created_at, w.due_at, w.effective_at, \
             r.title, r.pipeline, r.repository, r.along, r.test FROM waits w JOIN runs r ON r.id = w.run_id \
             WHERE w.status IN ('open', 'approved') ORDER BY coalesce(w.due_at, '9999'), w.id",
            [],
        )
    }
    pub fn current_wait(&self, run: i64) -> Result<Option<Value>> {
        self.db.tx(|t| {
            row(
                t,
                "SELECT * FROM waits WHERE run_id = ?1 AND status IN ('open', 'approved') ORDER BY id DESC LIMIT 1",
                [run],
            )
        })
    }
}

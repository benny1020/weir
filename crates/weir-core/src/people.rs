//! Where people decide: approvals, questions, failures, and the chat beside them.
//!
//! Nothing in here can be reached by an extension or the command line. An
//! approval names the exact versions and commit that were on screen, and is
//! refused when either has moved.

use std::sync::Arc;

use anyhow::{Context as _, Result, bail};
use rusqlite::params;
use serde_json::{Value, json};
use tokio_util::sync::CancellationToken;

use crate::agents::{Scene, is_test, steers_checks};
use crate::check::duration;
use crate::engine::*;
use crate::expr::{self, text};
use crate::git;
use crate::model::*;
use crate::runner::{Trouble, chat_schema};
use crate::store::{after, now, row};
use crate::ws::Snapshot;

pub fn me() -> String {
    std::env::var("USER").ok().filter(|u| !u.is_empty()).unwrap_or_else(|| "me".into())
}

/// What a person says holds for every later agent as well, or a reviewer would send it back as unfounded.
fn said(snap: &Snapshot, st: &mut State, step: &Step, words: &str) {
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
        let free = match step.seats {
            Some(Seats::Count(0)) => true,
            // Work that came from outside always gets a person, however small it is.
            Some(Seats::Risk) => change["risk"] == "low" && run["source"] == "manual",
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
        if let (Some(w), Some(b)) = (run["worktree"].as_str(), run["base_sha"].as_str()) {
            let guard = git::globs(&self.protected(snap))?;
            for c in git::changed(w.as_ref(), b)? {
                let why = if guard.is_match(&c.path) {
                    "protected"
                } else if is_test(&c.path) && c.kind != "add" {
                    "test"
                } else if steers_checks(&c.path) {
                    "checks"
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
        let sha = run["worktree"].as_str().and_then(|w| git::head(w.as_ref()).ok());
        let payload = json!({
            "artifacts": artifacts,
            "sha": sha,
            "decisions": decisions,
            "must_view": look,
            "undo": undo,
            "change": change,
            "overruled": self.overruled(id, snap)?,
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
                if self.db.row("SELECT id FROM messages WHERE run_id = ?1 AND status = 'pending'", [id])?.is_some() {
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
                let sha = run["worktree"].as_str().and_then(|t| git::head(t.as_ref()).ok());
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
                st.loops.remove(&step.id);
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
                if step.lock && w["kind"] == "failed" && !overrule {
                    bail!("the team standard requires this step, so it cannot be skipped")
                }
                let mut output = json!({"confirmed_by": me(), "kind": w["kind"]});
                if overrule {
                    if why.is_empty() {
                        bail!("say why you go on although the review says no")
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
                        d["clean"] == true,
                    )
                    .await;
            }
            (k, a) => bail!("`{a}` is not something you can do here ({k})"),
        }
        self.drive(id);
        self.changed(id);
        Ok(json!({"run": id}))
    }

    /// The time to take an approval back is over: the run goes on.
    pub(crate) fn proceed(self: &Arc<Self>, wait: i64) -> Result<()> {
        let w = self.wait(wait)?;
        let id = w["run_id"].as_i64().unwrap();
        let (run, snap, mut st) = self.run(id)?;
        let chosen = w["decision"]["choices"].as_array().cloned().unwrap_or_default();
        // The saved plan gets the decisions as well, so the repository tells the whole story.
        if !chosen.is_empty() && w["status"] == "approved" {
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
        if self.wait(wait)?["status"] != "approved" {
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
        self.db.tx(|t| {
            t.execute("UPDATE waits SET status = 'void' WHERE run_id = ?1 AND status IN ('open', 'approved')", [run])?;
            t.execute(
                "UPDATE step_runs SET status = 'cancelled', ended_at = ?2 WHERE run_id = ?1 \
                 AND status IN ('running', 'sleeping')",
                params![run, now()],
            )?;
            audit(t, Some(run), &me(), "stop", json!({}))
        })?;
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

    /// Run again from a step. Approvals and results from there on no longer count.
    pub async fn restart(self: &Arc<Self>, run: i64, from: &str, note: &str, clean: bool) -> Result<Value> {
        let (_, snap, st) = self.run(run)?;
        let to = snap.pipeline.steps.iter().position(|s| s.id == from).context("no such step")?;
        if to > st.at {
            // Or going "back" would be a way past an approval.
            bail!("the run has not come to this step yet")
        }
        self.db.exec("UPDATE runs SET status = 'paused' WHERE id = ?1", [run])?;
        self.halt(run).await;
        let (r, snap, mut st) = self.run(run)?;
        let i = snap.pipeline.steps.iter().position(|s| s.id == from).context("no such step")?;
        let i = if clean { 0 } else { i };
        let after_it = &snap.pipeline.steps[i..];
        if snap.repository.is_some() {
            // Back to the commit from before the first of these steps.
            let ids: Vec<&str> = after_it.iter().map(|s| s.id.as_str()).collect();
            let first = self
                .db
                .rows(
                    "SELECT step, start_sha FROM step_runs WHERE run_id = ?1 AND stale = 0 AND start_sha IS NOT NULL \
                     ORDER BY id",
                    [run],
                )?
                .into_iter()
                .find(|s| ids.contains(&s["step"].as_str().unwrap_or("")));
            let sha = if clean {
                r["base_sha"].as_str().map(str::to_string)
            } else {
                first.and_then(|s| s["start_sha"].as_str().map(str::to_string))
            };
            self.prepare_tree(&r, &snap)?;
            let (r, ..) = self.run(run)?;
            if let (Some(w), Some(sha)) = (r["worktree"].as_str(), sha) {
                git::reset(w.as_ref(), &sha)?;
            }
        }
        let ids: Vec<&str> = after_it.iter().map(|s| s.id.as_str()).collect();
        st.at = i;
        st.late.clear();
        st.skipped.retain(|s| !ids.contains(&s.as_str()));
        st.loops.clear();
        st.choices.retain(|c| !ids.contains(&c["step"].as_str().unwrap_or("")));
        for s in after_it {
            st.feedback.remove(&s.id);
        }
        if !note.trim().is_empty() {
            let step = &snap.pipeline.steps[i];
            st.feedback.entry(step.id.clone()).or_default().push(format!("From a person: {note}"));
            if clean {
                st.choices.clear()
            }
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
            audit(
                t,
                Some(run),
                &me(),
                if clean { "start over" } else { "run again" },
                json!({"from": snap.pipeline.steps[i].id, "note": note}),
            )?;
            save_state(t, run, &st)?;
            t.execute("UPDATE runs SET status = 'running', error = NULL, ended_at = NULL WHERE id = ?1", [run])
                .map_err(Into::into)
        })?;
        self.drive(run);
        self.changed(run);
        Ok(json!({"run": run}))
    }

    /// Say something about the document. The agent that wrote it answers, and may propose a change.
    pub fn chat(self: &Arc<Self>, wait: i64, body: &str, quote: Option<&str>) -> Result<i64> {
        let w = self.wait(wait)?;
        if w["status"] != "open" || w["kind"] != "approval" {
            bail!("this is not waiting for you any more")
        }
        if body.trim().is_empty() {
            bail!("write something first")
        }
        let id = w["run_id"].as_i64().unwrap();
        let with = w["payload"]["chat_with"].as_str().context("this approval has no agent to talk to")?.to_string();
        if self.db.row("SELECT id FROM messages WHERE run_id = ?1 AND status = 'pending'", [id])?.is_some() {
            bail!("the agent is still answering")
        }
        let m = self.db.tx(|t| {
            t.execute(
                "INSERT INTO messages(run_id, step, role, body, quote, status, created_at) VALUES(?1, ?2, \
                 'person', ?3, ?4, 'sent', ?5)",
                params![id, with, body, quote, now()],
            )?;
            t.execute(
                "INSERT INTO messages(run_id, step, role, body, status, created_at) VALUES(?1, ?2, 'agent', '', \
                 'pending', ?3)",
                params![id, with, now()],
            )?;
            Ok(t.last_insert_rowid())
        })?;
        let (core, body, quote) = (self.clone(), body.to_string(), quote.map(str::to_string));
        let token = CancellationToken::new();
        self.talks().insert(id, token.clone());
        tokio::spawn(async move {
            let r = core.answer(id, &with, &body, quote.as_deref(), &token).await;
            let (status, text, proposal) = match r {
                Ok((t, p)) => ("ready", t, p),
                Err(e) => ("failed", format!("{e:#}"), None),
            };
            let _ = core.db.exec(
                "UPDATE messages SET status = ?2, body = ?3, proposal = ?4 WHERE id = ?1",
                params![m, status, text, proposal.map(|p| p.to_string())],
            );
            core.talks().remove(&id);
            core.say(json!({"type": "chat", "run": id}));
        });
        self.say(json!({"type": "chat", "run": id}));
        Ok(m)
    }

    async fn answer(
        self: &Arc<Self>,
        id: i64,
        with: &str,
        body: &str,
        quote: Option<&str>,
        token: &CancellationToken,
    ) -> Result<(String, Option<Value>)> {
        let (run, snap, st) = self.run(id)?;
        let step = snap.pipeline.steps.iter().find(|s| s.id == with).context("step")?;
        let u = step.agents.first().context("no agent")?;
        let mut agent = self.placed(&snap, u)?;
        // The approval waits for this answer, so it may not take as long as real work.
        agent.limits.get_or_insert_default().minutes = Some(5.0);
        let last = self
            .db
            .row(
                "SELECT * FROM agent_runs WHERE run_id = ?1 AND step = ?2 AND agent = ?3 AND session IS NOT NULL \
                 ORDER BY id DESC LIMIT 1",
                params![id, with, u.uses],
            )?
            .context("that agent has not run yet")?;
        let art = self.artifacts(id)?.into_iter().find(|a| a["step"] == with).context("there is no document yet")?;
        let ctx = self.values(&run, &snap, &st)?;
        let sr = last["step_run_id"].as_i64().unwrap();
        let s = Scene { run: &run, snap: &snap, st: &st, step, ctx: &ctx, sr, token };
        let code = step.writes_code();
        let how = if code {
            "You cannot change files during this conversation. When a change is wanted, describe it in \
             `task` so that it can be carried out after the person agrees. Leave `edits` empty."
        } else {
            "When a change to the document is wanted, put it in `edits`: \
             `find` is text copied exactly from the current body or conclusion, long enough to appear once, \
             and `replace` is what it becomes. If the change is too large for that, leave `edits` empty and \
             describe it in `task`."
        };
        let now_doc = format!(
            "# The document as it is now (version {})\n\n{}\n\n{}",
            art["version"],
            text(&art["data"]["conclusion"]),
            text(&art["data"]["body"])
        );
        let ask = format!(
            "A person is reading your result and says:\n\n{}{body}\n\n\
             Answer in `reply`, briefly and honestly. If they only ask something, just answer. \
             Do not agree with something that is wrong: say why. {how} Nothing changes until the person \
             accepts it, and you cannot approve anything.",
            quote.map_or(String::new(), |q| format!("> {}\n\n", q.replace('\n', "\n> ")))
        );
        let system = text(&last["system"]);
        let ar = last["id"].as_i64().unwrap();
        let key = format!("{with}:chat");
        let first = self
            .ask(
                &s,
                &agent,
                &key,
                u,
                chat_schema(),
                false,
                &system,
                &format!("{now_doc}\n\n{ask}"),
                last["session"].as_str().map(str::to_string),
                ar,
            )
            .await?;
        let d = match first {
            // The command line tool forgot the session. Everything needed is in the database.
            Err(Trouble::SessionGone) => {
                let talk = self
                    .db
                    .rows(
                        "SELECT role, body FROM messages WHERE run_id = ?1 AND step = ?2 AND status != 'pending' \
                         ORDER BY id",
                        params![id, with],
                    )?
                    .iter()
                    .map(|m| format!("{}: {}", text(&m["role"]), text(&m["body"])))
                    .collect::<Vec<_>>()
                    .join("\n\n");
                self.ask(
                    &s,
                    &agent,
                    &key,
                    u,
                    chat_schema(),
                    false,
                    &system,
                    &format!("{}\n\n{now_doc}\n\n# Conversation so far\n\n{talk}\n\n{ask}", text(&last["prompt"])),
                    None,
                    ar,
                )
                .await?
                .map_err(|t| anyhow::anyhow!("{t}"))?
            }
            r => r.map_err(|t| anyhow::anyhow!("{t}"))?,
        };
        if d.session.is_some() {
            self.db.exec("UPDATE agent_runs SET session = ?2 WHERE id = ?1", params![ar, d.session])?;
        }
        if let Some(w) = run["worktree"].as_str() {
            git::reset(w.as_ref(), &git::head(w.as_ref())?)?
        }
        let edits: Vec<Value> = d.result["edits"]
            .as_array()
            .cloned()
            .unwrap_or_default()
            .into_iter()
            .filter(|e| e["find"].as_str().is_some_and(|f| !f.is_empty()) && e["find"] != e["replace"])
            .collect();
        let fits = !code && !edits.is_empty() && edit(&art["data"], &edits).is_some();
        let task = d.result["task"].as_str().unwrap_or("").trim().to_string();
        let proposal = if fits {
            Some(json!({"version": art["version"], "edits": edits}))
        } else if !task.is_empty() {
            Some(json!({"version": art["version"], "task": task}))
        } else if !edits.is_empty() {
            // Too large to apply as it is, so the edits become the task.
            let changes: Vec<String> = edits
                .iter()
                .map(|e| format!("Change \"{}\" to \"{}\"", text(&e["find"]), text(&e["replace"])))
                .collect();
            Some(json!({"version": art["version"], "task": changes.join("\n")}))
        } else {
            None
        };
        Ok((text(&d.result["reply"]), proposal))
    }

    /// Stop waiting for an answer in the chat.
    pub fn hush(&self, run: i64) {
        if let Some(t) = self.talks().get(&run) {
            t.cancel()
        }
    }

    /// Accept a proposed change. The steps that check the document run again before anyone can approve it.
    pub async fn apply(self: &Arc<Self>, message: i64) -> Result<Value> {
        let m = self.db.row("SELECT * FROM messages WHERE id = ?1", [message])?.context("message")?;
        if m["status"] != "ready" || m["proposal"].is_null() {
            bail!("there is nothing to apply")
        }
        let id = m["run_id"].as_i64().unwrap();
        let (run, snap, mut st) = self.run(id)?;
        let Some(w) =
            self.db.row("SELECT * FROM waits WHERE run_id = ?1 AND kind = 'approval' AND status = 'open'", [id])?
        else {
            bail!("this is not waiting for you any more")
        };
        let pos = |s: &Value| snap.pipeline.steps.iter().position(|x| *s == x.id.as_str());
        let (a, b) = (pos(&m["step"]).context("step")?, pos(&w["step"]).context("step")?);
        let art = self.artifacts(id)?.into_iter().find(|x| x["step"] == m["step"]).context("document")?;
        let p = &m["proposal"];
        if p["version"] != art["version"] {
            bail!("the document changed since this was proposed")
        }
        let asked = self.db.row(
            "SELECT body FROM messages WHERE run_id = ?1 AND role = 'person' AND id < ?2 ORDER BY id DESC LIMIT 1",
            params![id, message],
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

    pub fn messages(&self, run: i64) -> Result<Vec<Value>> {
        self.db.rows("SELECT * FROM messages WHERE run_id = ?1 ORDER BY id", [run])
    }
    pub fn open_waits(&self) -> Result<Vec<Value>> {
        self.db.rows(
            "SELECT w.id, w.run_id, w.step, w.kind, w.status, w.payload, w.created_at, w.due_at, w.effective_at, \
             r.title, r.pipeline, r.repository, r.test FROM waits w JOIN runs r ON r.id = w.run_id \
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

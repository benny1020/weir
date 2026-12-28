//! Runs and what is inside them.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use anyhow::{Context as _, Result, bail};
use rusqlite::params;
use serde_json::{Value, json};

use super::P;
use crate::engine::{Core, audit};
use crate::expr::text;
use crate::people::me;
use crate::sandbox::expand;
use crate::triggers::{NewRun, queue};
use crate::ws::Snapshot;
use crate::{git, prompt};

impl Core {
    pub(super) fn list_runs(&self, p: &P) -> Result<Value> {
        let rows = self.db.rows(
            "SELECT id, pipeline, number, title, status, source, repository, branch, test, error, cost_usd, tokens, \
             created_at, ended_at, state, snapshot FROM runs \
             WHERE (?1 IS NULL OR status = ?1) AND (?2 IS NULL OR repository = ?2) \
             AND (?3 IS NULL OR pipeline = ?3) AND (?4 IS NULL OR id < ?4) \
             ORDER BY id DESC LIMIT ?5",
            params![
                p.o("status"),
                p.o("repository"),
                p.o("pipeline"),
                p.0["before"].as_i64(),
                p.0["limit"].as_i64().unwrap_or(50).clamp(1, 200)
            ],
        )?;
        let mut out = vec![];
        for mut r in rows {
            self.summarise_run(&mut r)?;
            out.push(r);
        }
        Ok(json!(out))
    }

    /// Swaps the snapshot and state of a listed run for what the list shows.
    fn summarise_run(&self, r: &mut Value) -> Result<()> {
        let id = r["id"].as_i64();
        let done: BTreeMap<String, String> = self
            .db
            .rows("SELECT step, status FROM step_runs WHERE run_id = ?1 AND stale = 0 ORDER BY id", [id])?
            .into_iter()
            .map(|s| (text(&s["step"]), text(&s["status"])))
            .collect();
        let steps = r["snapshot"]["pipeline"]["steps"].as_array().into_iter().flatten().map(|s| {
            let status = done.get(s["id"].as_str().unwrap_or(""));
            json!({"id": s["id"], "name": s["name"], "use": s["use"], "status": status})
        });
        r["steps"] = steps.collect();
        r["name"] = r["snapshot"]["pipeline"]["name"].clone();
        let wait = self.db.row(
            "SELECT id, kind, step, status FROM waits WHERE run_id = ?1 AND status IN ('open', 'approved') \
             ORDER BY id DESC LIMIT 1",
            [id],
        )?;
        r["wait"] = wait.unwrap_or(Value::Null);
        let changes = self.db.row(
            "SELECT count(*) AS n FROM audit WHERE run_id = ?1 \
             AND what IN ('changed the document', 'asked for a change', 'run again', 'start over')",
            [id],
        )?;
        r["changes"] = changes.map_or(json!(0), |x| x["n"].clone());
        let o = r.as_object_mut().unwrap();
        o.remove("snapshot");
        o.remove("state");
        Ok(())
    }

    pub(super) fn run_view(&self, id: i64) -> Result<Value> {
        let (mut run, snap, st) = self.run(id)?;
        let change = if run["worktree"].as_str().is_some_and(|w| Path::new(w).exists()) || snap.repository.is_none() {
            self.change(&run, &snap).unwrap_or(Value::Null)
        } else {
            Value::Null
        };
        let o = run.as_object_mut().unwrap();
        o.remove("snapshot");
        o.remove("state");
        let agents: BTreeMap<&String, Value> = snap
            .agents
            .iter()
            .map(|(k, a)| {
                (k, json!({"name": a.name, "model": a.model, "runner": a.runner, "color": a.color, "effort": a.effort}))
            })
            .collect();
        let pipeline = json!({
            "id": snap.id,
            "name": snap.pipeline.name,
            "steps": snap.pipeline.steps,
            "limits": snap.pipeline.limits,
            "triggers": snap.pipeline.triggers,
        });
        let outside: Vec<String> =
            snap.pipeline.steps.iter().filter(|s| self.changes_outside(&snap, s)).map(|s| s.id.clone()).collect();
        let steps = self.db.rows(
            "SELECT id, step, attempt, status, output, error, stale, cost_usd, tokens, wake_at, started_at, ended_at, \
             start_sha, end_sha FROM step_runs WHERE run_id = ?1 ORDER BY id",
            [id],
        )?;
        let agent_runs = self.db.rows(
            "SELECT id, step_run_id, step, agent, status, model, rounds, error, cost_usd, tokens, started_at, ended_at \
             FROM agent_runs WHERE run_id = ?1 ORDER BY id",
            [id],
        )?;
        let artifacts = self.db.rows(
            "SELECT step, version, data, stale, by, created_at FROM artifacts WHERE run_id = ?1 ORDER BY id",
            [id],
        )?;
        let wait = self.current_wait(id)?;
        let messages = self.messages(id)?;
        let record = self.db.rows("SELECT at, who, what, detail FROM audit WHERE run_id = ?1 ORDER BY id", [id])?;
        Ok(json!({
            "run": run,
            "pipeline": pipeline,
            "agents": agents,
            "repository": snap.repository,
            "outside": outside,
            "steps": steps,
            "agent_runs": agent_runs,
            "artifacts": artifacts,
            "wait": wait,
            "messages": messages,
            "choices": st.choices,
            "late": st.late,
            "skipped": st.skipped,
            "change": change,
            "record": record,
        }))
    }

    /// The changed files of a run, or the diff of one of them.
    pub(super) fn diff(&self, id: i64, path: Option<&str>) -> Result<Value> {
        let (run, snap, _) = self.run(id)?;
        let base = run["base_sha"].as_str().context("this run has no code")?;
        let tree = run["worktree"].as_str().map(PathBuf::from).filter(|w| w.exists());
        if let Some(tree) = &tree {
            let look = git::Look::at(tree)?;
            return Ok(match path {
                Some(f) => json!({"path": f, "diff": prompt::cut(&look.diff(base, Some(f))?, 600_000)}),
                None => json!(look.changed(base)?),
            });
        }
        // The checkout is gone once a run has ended, but its branch has every commit.
        let repo = snap.repository.as_ref().map(|r| expand(&r.path)).context("no repository")?;
        let branch = format!("refs/heads/{}", text(&run["branch"]));
        let plain = ["diff", "--no-renames", "--no-color"];
        Ok(match path {
            Some(f) => {
                let d = git::git(&repo, &[&plain[..], &["-U6", base, &branch, "--", f]].concat())?;
                json!({"path": f, "diff": prompt::cut(&d, 600_000)})
            }
            None => git::git(&repo, &[&plain[..], &["--numstat", "-z", base, &branch]].concat())?
                .split('\0')
                .filter_map(numstat)
                .collect(),
        })
    }

    pub(super) fn start(&self, p: &P) -> Result<Value> {
        let id = p.s("pipeline")?;
        let test = p.b("test");
        let (snap, number) = self.snapshot_to_run(p, id, test)?;
        let request = p.s("request")?.trim();
        if request.is_empty() {
            bail!("say what should change")
        }
        let mut inputs = match &p.0["inputs"] {
            Value::Object(o) => Value::Object(o.clone()),
            _ => json!({}),
        };
        inputs["request"] = request.into();
        let run = self.db.tx(|t| {
            let r = queue(
                t,
                &NewRun {
                    snap: &snap,
                    number,
                    source: "manual",
                    title: p.o("title").unwrap_or(request).into(),
                    inputs,
                    event: Value::Null,
                    test,
                },
            )?;
            audit(t, Some(r), &me(), "start", json!({"pipeline": id, "number": number, "test": test}))?;
            Ok(r)
        })?;
        self.say(json!({"type": "run", "run": run}));
        Ok(json!({"run": run}))
    }

    /// A test run takes the text as it is now, a real run takes what was last deployed.
    fn snapshot_to_run(&self, p: &P, id: &str, test: bool) -> Result<(Snapshot, i64)> {
        if test {
            let yaml = match p.o("text") {
                Some(t) => t.to_string(),
                None => self.ws.pipeline_text(id)?,
            };
            return Ok((self.ws.snapshot(id, &yaml, true)?, 0));
        }
        let d = self
            .db
            .row("SELECT * FROM deployments WHERE pipeline = ?1 ORDER BY number DESC LIMIT 1", [id])?
            .context("deploy this pipeline first")?;
        Ok((serde_json::from_value(d["snapshot"].clone())?, d["number"].as_i64().unwrap()))
    }

    pub(super) async fn restart_from(self: &Arc<Self>, p: &P<'_>) -> Result<Value> {
        self.restart(p.n("id")?, p.s("step")?, p.o("note").unwrap_or(""), p.b("clean")).await
    }

    pub(super) fn delete_run(&self, id: i64) -> Result<Value> {
        let (run, snap, _) = self.run(id)?;
        if ["running", "queued", "waiting", "sleeping", "paused"].contains(&run["status"].as_str().unwrap_or("")) {
            bail!("stop the run first")
        }
        if let (Some(r), Some(w)) = (&snap.repository, run["worktree"].as_str()) {
            git::remove_worktree(&expand(&r.path), w.as_ref())
        }
        self.db.exec("DELETE FROM runs WHERE id = ?1", [id])?;
        Ok(json!({}))
    }

    pub(super) fn agent_run(&self, id: i64) -> Result<Value> {
        self.db.row("SELECT * FROM agent_runs WHERE id = ?1", [id])?.context("not found")
    }

    pub(super) fn artifact(&self, p: &P) -> Result<Value> {
        self.db
            .row(
                "SELECT * FROM artifacts WHERE run_id = ?1 AND step = ?2 AND version = ?3",
                params![p.n("run")?, p.s("step")?, p.n("version")?],
            )?
            .context("not found")
    }

    pub(super) fn log_lines(&self, p: &P) -> Result<Value> {
        let rows = self.db.rows(
            "SELECT id, source, line, at FROM logs WHERE step_run_id = ?1 AND id > ?2 ORDER BY id LIMIT 5000",
            params![p.n("step_run")?, p.0["after"].as_i64().unwrap_or(0)],
        )?;
        Ok(json!(rows))
    }

    /// The record of one run, or of everything.
    pub(super) fn audit_record(&self, p: &P) -> Result<Value> {
        let rows = self.db.rows(
            "SELECT a.*, r.title FROM audit a LEFT JOIN runs r ON r.id = a.run_id \
             WHERE (?1 IS NULL OR a.run_id = ?1) ORDER BY a.id DESC LIMIT 500",
            params![p.0["run"].as_i64()],
        )?;
        Ok(json!(rows))
    }

    pub(super) fn send_chat(self: &Arc<Self>, p: &P) -> Result<Value> {
        Ok(json!({"id": self.chat(p.n("wait")?, p.s("text")?, p.o("quote"))?}))
    }
}

/// One `git diff --numstat -z` entry: added, removed and path.
fn numstat(line: &str) -> Option<Value> {
    let mut f = line.splitn(3, '\t');
    let (a, r, p) = (f.next()?, f.next()?, f.next()?);
    Some(json!({"path": p, "added": a.parse::<u32>().unwrap_or(0), "removed": r.parse::<u32>().unwrap_or(0)}))
}

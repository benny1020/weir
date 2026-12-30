//! Runs and what is inside them.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;

use anyhow::{Context as _, Result, bail};
use rusqlite::params;
use serde_json::{Value, json};

use super::P;
use crate::engine::{Core, audit};
use crate::expr::text;
use crate::people::{Redo, me};
use crate::prompt;
use crate::reach::Way;
use crate::store::after;
use crate::triggers::{NewRun, queue};
use crate::work::{self, Part, Work};
use crate::ws::Snapshot;

impl Core {
    pub(super) fn list_runs(&self, p: &P) -> Result<Value> {
        let status = p.0["status"].as_array().filter(|s| !s.is_empty()).map(|s| json!(s).to_string());
        let find = p.o("find").map(|f| f.trim().replace('\\', "\\\\").replace('%', "\\%").replace('_', "\\_"));
        let mut rows = self.db.rows(
            "SELECT id, pipeline, number, title, status, source, repository, along, branch, test, error, cost_usd, tokens, \
             created_at, ended_at, state, json_extract(snapshot, '$.pipeline.name') AS name, \
             (SELECT json_group_array(json_object('id', json_extract(s.value, '$.id'), \
              'name', json_extract(s.value, '$.name'), 'use', json_extract(s.value, '$.use'))) \
              FROM json_each(snapshot, '$.pipeline.steps') s) AS steps, \
             (SELECT count(*) FROM audit a WHERE a.run_id = runs.id AND a.what IN \
              ('changed the document', 'asked for a change', 'run again', 'start over')) AS changes \
             FROM runs WHERE (?1 IS NULL OR status IN (SELECT value FROM json_each(?1))) \
             AND (?2 IS NULL OR repository = ?2 OR EXISTS (SELECT 1 FROM json_each(along) WHERE value = ?2)) \
             AND (?3 IS NULL OR pipeline = ?3) \
             AND (?4 IS NULL OR title LIKE '%' || ?4 || '%' ESCAPE '\\' OR CAST(id AS TEXT) = ?4) \
             ORDER BY id DESC LIMIT ?5",
            params![
                status,
                p.o("repository"),
                p.o("pipeline"),
                find,
                p.0["limit"].as_i64().unwrap_or(50).clamp(1, 1000)
            ],
        )?;
        for r in &mut rows {
            self.summarise_run(r)?
        }
        Ok(json!(rows))
    }

    /// Adds what the list shows of how far a run has come.
    fn summarise_run(&self, r: &mut Value) -> Result<()> {
        let id = r["id"].as_i64();
        let done: BTreeMap<String, String> = self
            .db
            .rows(
                // Something in it has not passed and is looked at again.
                "SELECT step, CASE WHEN s.status = 'done' AND r.status != 'done' AND EXISTS (SELECT 1 FROM \
                 json_each(s.output, '$.all') WHERE json_extract(value, '$.failed') IS NOT NULL) THEN 'open' \
                 ELSE s.status END AS status FROM step_runs s JOIN runs r ON r.id = s.run_id \
                 WHERE s.run_id = ?1 AND s.stale = 0 ORDER BY s.id",
                [id],
            )?
            .into_iter()
            .map(|s| (text(&s["step"]), text(&s["status"])))
            .collect();
        let st = std::mem::take(&mut r["state"]);
        r["at"] = if st["late"][0].is_string() {
            st["late"][0].clone()
        } else {
            r["steps"][st["at"].as_u64().unwrap_or(0) as usize]["id"].clone()
        };
        r["late"] = st["late"].clone();
        r.as_object_mut().unwrap().remove("state");
        for s in r["steps"].as_array_mut().into_iter().flatten() {
            s["status"] = json!(done.get(s["id"].as_str().unwrap_or("")))
        }
        let wait = self.db.row(
            "SELECT id, kind, step, status FROM waits WHERE run_id = ?1 AND status IN ('open', 'approved') \
             ORDER BY id DESC LIMIT 1",
            [id],
        )?;
        r["wait"] = wait.unwrap_or(Value::Null);
        Ok(())
    }

    /// How the last 90 days went: for a pipeline and each of its versions, and side by side for the repositories.
    pub(super) fn run_stats(&self, p: &P) -> Result<Value> {
        const DAYS: i64 = 90;
        let rows = self.db.rows(
            "SELECT number, repository, status, cost_usd, \
             (julianday(ended_at) - julianday(created_at)) * 1440 AS minutes, \
             (SELECT count(*) FROM audit a WHERE a.run_id = runs.id AND a.what IN \
              ('changed the document', 'asked for a change', 'run again', 'start over')) AS changes \
             FROM runs WHERE test = 0 AND (?1 IS NULL OR pipeline = ?1) AND created_at >= ?2",
            params![p.o("pipeline"), after(-chrono::Duration::days(DAYS))],
        )?;
        let group = |k: &str| -> Vec<Value> {
            let mut by: BTreeMap<String, (Value, Vec<&Value>)> = BTreeMap::new();
            for r in rows.iter().filter(|r| !r[k].is_null()) {
                // Numbers in the order of numbers.
                let key = r[k].as_i64().map_or_else(|| text(&r[k]), |n| format!("{n:09}"));
                by.entry(key).or_insert_with(|| (r[k].clone(), vec![])).1.push(r)
            }
            by.into_values().map(|(id, list)| tally(id, &list)).collect()
        };
        let known = |sql: &str| self.db.rows(sql, []);
        Ok(json!({
            "days": DAYS,
            "all": tally(Value::Null, &rows.iter().collect::<Vec<_>>()),
            "versions": if p.o("pipeline").is_some() { group("number") } else { vec![] },
            "by_repository": group("repository"),
            "pipelines": known(
                "SELECT pipeline AS id, json_extract(snapshot, '$.pipeline.name') AS name FROM runs \
                 WHERE id IN (SELECT max(id) FROM runs GROUP BY pipeline) ORDER BY name",
            )?,
            "exists": p.o("pipeline").is_some_and(|id| self.ws.pipelines().iter().any(|x| x == id)),
            "repositories": known(
                "SELECT DISTINCT repository AS id FROM runs WHERE repository IS NOT NULL ORDER BY repository",
            )?,
        }))
    }

    pub(super) fn run_view(&self, id: i64) -> Result<Value> {
        let (mut run, snap, st) = self.run(id)?;
        let work = Work::there(&run, &snap);
        let change = if work.is_some_and(|w| w.is_there()) || snap.repository.is_none() {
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
        let talk = self.db.row(
            "SELECT count(*) AS n, coalesce(sum(cost_usd), 0) AS cost_usd, coalesce(sum(tokens), 0) AS tokens \
             FROM messages WHERE run_id = ?1 AND role = 'agent'",
            [id],
        )?;
        let record = self.db.rows("SELECT at, who, what, detail FROM audit WHERE run_id = ?1 ORDER BY id", [id])?;
        Ok(json!({
            "run": run,
            "pipeline": pipeline,
            "agents": agents,
            "repository": snap.repository,
            "along": snap.along,
            "parts": st.parts,
            "outside": outside,
            "steps": steps,
            "agent_runs": agent_runs,
            "artifacts": artifacts,
            "wait": wait,
            "messages": messages,
            "choices": st.choices,
            "at": st.here(&snap.pipeline.steps),
            "late": st.late,
            "skipped": st.skipped,
            "talk": talk,
            "change": change,
            "record": record,
        }))
    }

    /// The changed files of a run, or the diff of one of them.
    pub(super) fn diff(&self, id: i64, path: Option<&str>) -> Result<Value> {
        let (run, snap, _) = self.run(id)?;
        let work = Work::there(&run, &snap).context("this run has no code")?;
        let base = work::base(&run).context("this run has no code")?;
        // The checkout is gone once a run has ended, but its branch has every commit.
        let homes: Vec<PathBuf> = work.parts().iter().map(Part::home).collect();
        let look = if work.is_there() { work.look()? } else { work.look_on(&homes, &text(&run["branch"])) };
        Ok(match path {
            Some(f) => json!({"path": f, "diff": prompt::cut(&look.diff(base, f)?, 600_000)}),
            None => json!(look.changed(base)?),
        })
    }

    pub(super) fn start(&self, p: &P) -> Result<Value> {
        let id = p.s("pipeline")?;
        let test = p.b("test");
        let (snap, number, brought) = self.to_run(p, id, test)?;
        // They were not there when somebody looked at where the pipeline sends things.
        let seen = |w: &Way| {
            let same = |x: &Value| x["text"] == w.text.as_str() && x["to"].as_str() == w.to.as_deref();
            p.0["agreed"].as_array().is_some_and(|all| all.iter().any(same))
        };
        if let Some(w) = brought.iter().find(|w| !seen(w)) {
            bail!(
                "with these repositories, `{}` goes to {} as well. Look at it before you start",
                w.text,
                w.to.as_deref().unwrap_or("another place")
            )
        }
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

    /// What a run would work with, and what it would get hold of only because of the repositories that go along.
    fn to_run(&self, p: &P, id: &str, test: bool) -> Result<(Snapshot, i64, Vec<Way>)> {
        let (deployed, number) = self.snapshot_to_run(p, id, test)?;
        let mut snap = deployed.clone();
        if snap.pipeline.repository.as_deref() == Some(crate::ws::ANY) {
            self.ws.bind(&mut snap, p.o("repository").context("say which repository this work is for")?)?
        }
        let along: Vec<&str> = p.0["along"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
        if along.is_empty() {
            return Ok((self.ws.at_host(snap)?, number, vec![]));
        }
        self.ws.bring_along(&mut snap, &along)?;
        let snap = self.ws.at_host(snap)?;
        let brought = self.brought(&snap, &deployed);
        Ok((snap, number, brought))
    }
    /// Asked before the start: whether these repositories can go together, and what is new with them.
    pub(super) fn look_ahead(&self, p: &P) -> Result<Value> {
        Ok(match self.to_run(p, p.s("pipeline")?, false) {
            Ok((.., brought)) => json!({"brought": brought}),
            Err(why) => json!({"brought": [], "problem": format!("{why:#}")}),
        })
    }

    /// A test run takes the text as it is now, a real run takes what was last deployed.
    fn snapshot_to_run(&self, p: &P, id: &str, test: bool) -> Result<(Snapshot, i64)> {
        if test {
            let yaml = match p.o("text") {
                Some(t) => t.to_string(),
                None => self.ws.pipeline_text(id)?,
            };
            let snap = self.ws.snapshot(id, &yaml, true)?;
            // Nobody has deployed this text, so nobody may have looked at it either.
            if self.sends_anew(&snap, &p.0["agreed"])? {
                bail!("this pipeline sends a secret somewhere new. Look at it before you run it")
            }
            return Ok((snap, 0));
        }
        let d = self
            .db
            .row("SELECT * FROM deployments WHERE pipeline = ?1 ORDER BY number DESC LIMIT 1", [id])?
            .context("deploy this pipeline first")?;
        Ok((serde_json::from_value(d["snapshot"].clone())?, d["number"].as_i64().unwrap()))
    }

    pub(super) async fn restart_from(self: &Arc<Self>, p: &P<'_>) -> Result<Value> {
        let r = self.restart(p.n("id")?, p.s("step")?, p.o("note").unwrap_or(""), Redo::of(&p.0["how"])?).await?;
        // The change came out of a conversation, where it is shown as carried out from now on.
        self.db.exec(
            "UPDATE messages SET status = 'applied' WHERE id = ?1 AND run_id = ?2 AND status = 'ready'",
            params![p.0["message"].as_i64(), p.n("id")?],
        )?;
        self.say(json!({"type": "chat", "run": p.n("id")?}));
        Ok(r)
    }

    pub(super) async fn delete_run(&self, id: i64) -> Result<Value> {
        let (run, snap, _) = self.run(id)?;
        if ["running", "queued", "waiting", "sleeping", "paused"].contains(&run["status"].as_str().unwrap_or("")) {
            bail!("stop the run first")
        }
        self.hush_all(id).await?;
        if let Some(work) = Work::there(&run, &snap) {
            work.remove()
        }
        self.room(id).clear();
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

    pub(super) fn send_words(self: &Arc<Self>, p: &P) -> Result<Value> {
        Ok(json!({"id": self.talk(p.n("run")?, p.s("step")?, p.s("agent")?, p.s("text")?, p.o("quote"))?}))
    }
}

/// Counts of a group of runs. `back` are those that people sent back at least once, or rejected.
fn tally(id: Value, rows: &[&Value]) -> Value {
    let is = |r: &Value, s: &[&str]| s.contains(&r["status"].as_str().unwrap_or(""));
    let count = |f: &dyn Fn(&Value) -> bool| rows.iter().filter(|r| f(r)).count();
    let done: Vec<&&Value> = rows.iter().filter(|r| is(r, &["done"])).collect();
    let mut minutes: Vec<f64> = done.iter().filter_map(|r| r["minutes"].as_f64()).collect();
    minutes.sort_by(f64::total_cmp);
    let cost: f64 = done.iter().filter_map(|r| r["cost_usd"].as_f64()).sum();
    json!({
        "id": id,
        "runs": rows.len(),
        "done": done.len(),
        "bad": count(&|r| is(r, &["failed", "rejected", "stopped"])),
        "judged": count(&|r| is(r, &["done", "rejected"])),
        "back": count(&|r| is(r, &["rejected"]) || is(r, &["done"]) && r["changes"].as_i64() > Some(0)),
        "minutes": minutes.get(minutes.len() / 2),
        "cost_usd": if done.is_empty() { 0.0 } else { cost / done.len() as f64 },
    })
}

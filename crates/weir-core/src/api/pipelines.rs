//! Pipelines, the templates they start from and the team standards.

use std::collections::BTreeMap;

use anyhow::{Context as _, Result, bail};
use base64::{Engine as _, prelude::BASE64_STANDARD as B64};
use rusqlite::params;
use serde_json::{Value, json};

use super::setup::starter;
use super::{P, TEMPLATES};
use crate::bundle;
use crate::check::{parse, valid_id};
use crate::engine::{Core, audit};
use crate::ext::Extension;
use crate::host;
use crate::model::*;
use crate::people::me;
use crate::reach::{self, Way, What};
use crate::store::now;
use crate::triggers::key;
use crate::ws::{Shelf, Snapshot};

/// Whether a change can be merged without a person who has seen it. An approval of the plan says nothing about the code
/// that is written after it.
fn merges_alone(steps: &[Step], all: &[Extension]) -> bool {
    let asks = |s: &Step| s.uses == "core/approval" && s.seats != Some(Seats::Risk) && s.when.is_none();
    let Some(merge) = steps.iter().position(|s| host::merges(&s.uses, all)) else { return false };
    let coded = steps[..merge].iter().rposition(Step::writes_code).unwrap_or(0);
    !steps[coded..merge].iter().any(asks)
}

impl Core {
    pub(super) fn list_templates(&self) -> Result<Value> {
        let language = self.ws.settings()?.language;
        let shelf = self.ws.shelf();
        Ok(serde_json::from_str::<Vec<Value>>(TEMPLATES)?
            .into_iter()
            .map(|mut t| {
                let y = template(t["id"].as_str().unwrap(), &language).unwrap();
                let (pl, _) = self.ws.resolve_with(&y, &shelf);
                t["steps"] = pl.map_or(json!([]), |x| json!(x.steps));
                t["yaml"] = y.into();
                t
            })
            .collect())
    }

    fn latest(&self, id: &str) -> Result<Option<Value>> {
        self.db.row(
            "SELECT number, active, created_at, snapshot FROM deployments WHERE pipeline = ?1 \
             ORDER BY number DESC LIMIT 1",
            [id],
        )
    }

    pub(super) fn pipelines(&self) -> Result<Value> {
        let newest: BTreeMap<String, u32> =
            self.ws.standards().into_iter().filter_map(|(n, v)| Some((n, *v.last()?))).collect();
        let shelf = self.ws.shelf();
        let mut out = vec![];
        for id in self.ws.pipelines() {
            out.push(self.pipeline_summary(&id, &newest, &shelf)?);
        }
        Ok(json!(out))
    }

    /// One row of the pipeline list. `newest` is the latest version of each team standard.
    fn pipeline_summary(&self, id: &str, newest: &BTreeMap<String, u32>, shelf: &Shelf) -> Result<Value> {
        let t = self.ws.pipeline_text(id)?;
        let (p, issues) = self.ws.resolve_with(&t, shelf);
        let d = self.latest(id)?;
        let std = p.as_ref().and_then(|p| p.extends.clone());
        let newer = std.as_deref().map(at).and_then(|(n, v)| newest.get(n).filter(|x| Some(**x) != v)).copied();
        let triggers = p.as_ref().map(|p| p.triggers.iter().map(|t| t.uses.clone()).collect::<Vec<_>>());
        let problem = self
            .db
            .rows("SELECT trigger, error FROM triggers WHERE pipeline = ?1 AND error IS NOT NULL", [&id])?
            .into_iter()
            .find_map(|x| {
                // Which one of them it is. One that was taken out since is nobody's concern.
                let t = p.as_ref()?.triggers.iter().find(|t| x["trigger"] == key(t))?;
                Some(json!({"use": t.uses, "text": x["error"]}))
            });
        let recent = self
            .db
            .rows("SELECT id, status FROM runs WHERE pipeline = ?1 AND test = 0 ORDER BY id DESC LIMIT 10", [&id])?;
        Ok(json!({
            "id": id,
            "name": p.as_ref().map(|p| p.name.clone()),
            "description": p.as_ref().map(|p| p.description.clone()),
            "repository": p.as_ref().and_then(|p| p.repository.clone()),
            "standard": std,
            "newer": newer,
            "triggers": triggers,
            "steps": p.as_ref().map(|p| p.steps.len()),
            "approvals": p.as_ref().map(|p| p.steps.iter().filter(|s| s.uses == "core/approval").count()),
            "alone": p.as_ref().is_some_and(|p| merges_alone(&p.steps, &shelf.all)),
            "errors": issues.iter().filter(|i| i.error).count(),
            "number": d.as_ref().map(|d| d["number"].clone()),
            "active": d.as_ref().is_some_and(|d| d["active"] == 1),
            "changed": d.as_ref().is_some_and(|d| d["snapshot"]["yaml"] != t.as_str()),
            "problem": problem,
            "recent": recent,
        }))
    }

    pub(super) fn pipeline(&self, id: &str) -> Result<Value> {
        let t = self.ws.pipeline_text(id)?;
        let (p, issues) = self.ws.resolve(&t);
        let d = self.latest(id)?;
        let states: Vec<Value> = p.iter().flat_map(|p| &p.triggers).map(|t| self.trigger_state(id, t)).collect();
        let reach = self.reach_since(Some(id), p.as_ref())?;
        let versions = self.db.rows(
            "SELECT number, created_at FROM deployments WHERE pipeline = ?1 ORDER BY number DESC LIMIT 50",
            [id],
        )?;
        Ok(json!({
            "id": id,
            "text": t,
            "pipeline": p,
            "issues": issues,
            "reach": reach,
            "number": d.as_ref().map(|d| d["number"].clone()),
            "active": d.as_ref().is_some_and(|d| d["active"] == 1),
            "deployed": d.map(|d| d["snapshot"]["yaml"].clone()),
            "triggers": states,
            "versions": versions,
        }))
    }

    /// When a trigger ran last and runs next, and what went wrong.
    fn trigger_state(&self, pipeline: &str, t: &Trigger) -> Value {
        let k = key(t);
        let mut s = self
            .db
            .row(
                "SELECT next_at, last_at, error FROM triggers WHERE pipeline = ?1 AND trigger = ?2",
                params![pipeline, k],
            )
            .ok()
            .flatten()
            .unwrap_or(json!({}));
        s["use"] = t.uses.clone().into();
        s
    }

    pub(super) fn check_pipeline(&self, p: &P) -> Result<Value> {
        let (pl, issues) = self.ws.resolve(p.s("text")?);
        let reach = self.reach_since(p.o("id"), pl.as_ref())?;
        Ok(json!({"pipeline": pl, "issues": issues, "reach": reach}))
    }

    /// Secrets that the deployed version needs and that nobody has saved. Said before the start: the agents would do all
    /// of their work, and the run would stop at the pull request.
    pub(super) fn unsaved(&self, p: &P) -> Result<Value> {
        let Some(d) = self.latest(p.s("id")?)? else { return Ok(json!([])) };
        let mut snap: Snapshot = serde_json::from_value(d["snapshot"].clone())?;
        if let (Some(crate::ws::ANY), Some(r)) = (snap.pipeline.repository.as_deref(), p.o("repository")) {
            snap.repository = Some(self.ws.repository(r)?)
        }
        let saved = self.secrets.names();
        let mut ways = self.ws.reach_of(&snap);
        for r in p.0["along"].as_array().into_iter().flatten().filter_map(Value::as_str) {
            snap.repository = Some(self.ws.repository(r)?);
            ways.extend(self.ws.reach_of(&snap))
        }
        let mut names: Vec<String> =
            ways.into_iter().filter(|w| w.kind == What::Secret && !saved.contains(&w.text)).map(|w| w.text).collect();
        names.sort();
        names.dedup();
        Ok(json!(names))
    }

    /// What a pipeline gets hold of, with a mark on every secret that the deployed version does not send there.
    fn reach_since(&self, id: Option<&str>, p: Option<&Pipeline>) -> Result<Vec<Way>> {
        let mut now = p.map_or(vec![], |p| self.ws.reach(p));
        let before = match id.map(|id| self.latest(id)).transpose()?.flatten() {
            Some(d) => Some(self.ws.reach_of(&serde_json::from_value(d["snapshot"].clone())?)),
            None => None,
        };
        reach::compare(&mut now, before.as_deref());
        Ok(now)
    }
    /// Whether a person has to look first, because a secret would go somewhere new. `agreed` is what was on the
    /// screen when they said yes, so that nothing is agreed to that came in after it.
    pub(super) fn sends_anew(&self, snap: &Snapshot, agreed: &Value) -> Result<bool> {
        let seen = |w: &reach::Way| {
            let same = |x: &Value| x["text"] == w.text.as_str() && x["to"].as_str() == w.to.as_deref();
            agreed.as_array().is_some_and(|all| all.iter().any(same))
        };
        Ok(self.reach_since(Some(&snap.id), Some(&snap.pipeline))?.iter().any(|w| w.new && !seen(w)))
    }

    pub(super) fn create(&self, p: &P) -> Result<Value> {
        let id = p.s("id")?;
        if self.ws.pipelines().iter().any(|x| x == id) {
            bail!("there is already a pipeline called `{id}`")
        }
        if let Some(r) = p.o("repository").filter(|r| !valid_id(r)) {
            bail!("`{r}` is no repository")
        }
        let mut t = match p.o("text") {
            Some(t) => t.to_string(),
            None => template(p.s("template")?, &self.ws.settings()?.language).context("no such template")?,
        };
        if let Some(n) = p.o("name") {
            let n: String = serde_json::to_string(n)?;
            t = t
                .lines()
                .map(|l| if l.starts_with("name:") { format!("name: {n}") } else { l.to_string() })
                .collect::<Vec<_>>()
                .join("\n")
                + "\n"
        }
        if let Some(r) = p.o("repository")
            && !t.contains("\nrepository:")
        {
            t = t.replacen("\ntriggers:", &format!("\nrepository: {r}\ntriggers:"), 1)
        }
        self.ws.save_pipeline(id, &t)?;
        self.pipeline(id)
    }

    /// Saves the text as long as it can be read. Other mistakes are shown, not refused.
    pub(super) fn save_pipeline_text(&self, p: &P) -> Result<Value> {
        let t = p.s("text")?;
        parse::<Pipeline>(t)
            .map_err(|i| anyhow::anyhow!("{}{}", i.line.map_or(String::new(), |l| format!("line {l}: ")), i.message))?;
        self.ws.save_pipeline(p.s("id")?, t)?;
        self.pipeline(p.s("id")?)
    }

    /// `agreed` is where a person has seen its secrets go. One of ours needs none.
    pub(super) fn deploy(&self, id: &str, agreed: Option<&Value>) -> Result<Value> {
        let snap = self.ws.snapshot(id, &self.ws.pipeline_text(id)?, false)?;
        if let Some(agreed) = agreed
            && self.sends_anew(&snap, agreed)?
        {
            bail!("this pipeline sends a secret somewhere new. Look at it before you deploy")
        }
        let body = serde_json::to_string(&snap)?;
        let n = self.db.tx(|t| {
            let last = crate::store::row(
                t,
                "SELECT number, snapshot FROM deployments WHERE pipeline = ?1 ORDER BY number DESC LIMIT 1",
                [id],
            )?;
            if let Some(l) = &last
                && l["snapshot"] == serde_json::from_str::<Value>(&body)?
            {
                t.execute("UPDATE deployments SET active = 1 WHERE pipeline = ?1", [id])?;
                return Ok(l["number"].as_i64().unwrap());
            }
            let n = last.map_or(1, |l| l["number"].as_i64().unwrap() + 1);
            t.execute(
                "INSERT INTO deployments(pipeline, number, snapshot, created_at) VALUES(?1, ?2, ?3, ?4)",
                params![id, n, body, now()],
            )?;
            audit(t, None, &me(), "deploy", json!({"pipeline": id, "number": n}))?;
            Ok(n)
        })?;
        Ok(json!({"number": n}))
    }

    pub(super) fn toggle_pipeline(&self, p: &P) -> Result<Value> {
        self.db.exec("UPDATE deployments SET active = ?2 WHERE pipeline = ?1", params![p.s("id")?, p.b("on")])?;
        Ok(json!({}))
    }

    pub(super) fn delete_pipeline(&self, id: &str) -> Result<Value> {
        self.ws.delete_pipeline(id)?;
        self.db.exec("UPDATE deployments SET active = 0 WHERE pipeline = ?1", [id])?;
        Ok(json!({}))
    }

    /// Writes to the file `to`, or hands the bytes back when there is none.
    pub(super) fn export_pipeline(&self, p: &P) -> Result<Value> {
        let (n, b) = bundle::export(&self.ws, p.s("id")?, p.b("all"))?;
        Ok(match p.o("to") {
            Some(to) => {
                std::fs::write(to, b)?;
                json!({"name": n, "to": to})
            }
            None => json!({"name": n, "body": B64.encode(b)}),
        })
    }

    pub(super) fn preview_import(&self, p: &P) -> Result<Value> {
        bundle::preview(&self.ws, &body(p)?)
    }

    pub(super) fn import_pipeline(&self, p: &P) -> Result<Value> {
        bundle::import(
            &self.ws,
            &body(p)?,
            p.s("id")?,
            &serde_json::from_value(p.0["swap"].clone()).unwrap_or_default(),
            p.o("repository"),
        )
    }

    pub(super) fn standard(&self, p: &P) -> Result<Value> {
        Ok(json!({"text": self.ws.standard_text(p.s("id")?, p.n("version")? as u32)?}))
    }

    pub(super) fn save_standard(&self, p: &P) -> Result<Value> {
        let t = p.s("text")?;
        let (pl, issues) = self.ws.resolve(t);
        // A standard has no steps to run or repository of its own, so those two may be missing.
        let blocking = issues
            .iter()
            .find(|i| i.error && !i.message.contains("has no `") && !i.message.contains("say which `repository:`"));
        if let Some(i) = blocking {
            bail!("{}", i.message)
        }
        if pl.is_none_or(|x| x.extends.is_some()) {
            bail!("a team standard cannot extend another one")
        }
        Ok(json!({"version": self.ws.save_standard(p.s("id")?, t)?}))
    }
}

/// The text of a built-in pipeline template.
fn template(id: &str, language: &str) -> Option<String> {
    starter(language).pipelines.iter().find(|(n, _)| *n == id).map(|(_, t)| t.to_string())
}

/// The bytes of a bundle to read: from a file, as text, or as base64.
fn body(p: &P) -> Result<Vec<u8>> {
    if let Some(f) = p.o("from") {
        if std::fs::metadata(f)?.len() > 20 << 20 {
            bail!("that file is too large")
        }
        return Ok(std::fs::read(f)?);
    }
    match p.o("text") {
        Some(t) => Ok(t.as_bytes().to_vec()),
        None => Ok(B64.decode(p.s("body")?)?),
    }
}

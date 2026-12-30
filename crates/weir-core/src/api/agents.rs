//! Agents and what they are told.

use std::collections::BTreeMap;

use anyhow::{Result, bail};
use serde_json::{Value, json};

use super::P;
use crate::check::{check_agent, parse};
use crate::engine::Core;
use crate::git;
use crate::model::*;
use crate::prompt;
use crate::sandbox::expand;
use crate::ws::Snapshot;

impl Core {
    pub(super) fn list_agents(&self) -> Value {
        let mut uses = self.uses();
        let agents = self.ws.agents().into_iter().map(|(id, vs)| {
            let v = *vs.last().unwrap();
            let a = self.ws.agent(&id, v);
            json!({
                "id": id,
                "version": v,
                "versions": vs,
                "agent": a.as_ref().ok(),
                "error": a.err().map(|e| e.to_string()),
                "used": uses.remove(&id).unwrap_or_default(),
            })
        });
        agents.collect()
    }

    pub(super) fn agent_view(&self, p: &P) -> Result<Value> {
        let (id, v) = (p.s("id")?, p.n("version")? as u32);
        let a = self.ws.agent(id, v)?;
        let text = self.ws.agent_text(id, v)?;
        let issues = check_agent(&a, &self.ws.settings()?.connections, &self.ws.known());
        Ok(
            json!({"id": id, "version": v, "text": text, "issues": issues, "agent": a, "used": self.uses().remove(id).unwrap_or_default()}),
        )
    }

    pub(super) fn check_agent_text(&self, text: &str) -> Result<Value> {
        Ok(match parse::<Agent>(text) {
            Ok(a) => {
                json!({"issues": check_agent(&a, &self.ws.settings()?.connections, &self.ws.known()), "agent": a})
            }
            Err(i) => json!({"issues": [i], "agent": null}),
        })
    }

    /// By agent, the pipeline steps that use it and which version each one asks for.
    fn uses(&self) -> BTreeMap<String, Vec<Value>> {
        let mut out = BTreeMap::<String, Vec<Value>>::new();
        let shelf = self.ws.shelf();
        for id in self.ws.pipelines() {
            let Ok(text) = self.ws.pipeline_text(&id) else { continue };
            let Some(p) = self.ws.resolve_with(&text, &shelf).0 else { continue };
            for (s, u) in p.steps.iter().flat_map(|s| s.agents.iter().map(move |u| (s, u))) {
                let (agent, version) = at(&u.uses);
                let use_ = json!({"pipeline": id, "name": p.name, "step": s.title(), "version": version});
                out.entry(agent.into()).or_default().push(use_)
            }
        }
        out
    }

    pub(super) fn save_agent(&self, p: &P) -> Result<Value> {
        let (id, t) = (p.s("id")?, p.s("text")?);
        let a: Agent = parse(t)
            .map_err(|i| anyhow::anyhow!("{}{}", i.line.map_or(String::new(), |l| format!("line {l}: ")), i.message))?;
        if let Some(i) =
            check_agent(&a, &self.ws.settings()?.connections, &self.ws.known()).into_iter().find(|i| i.error)
        {
            bail!("{}", i.message)
        }
        Ok(json!({"id": id, "version": self.ws.save_agent(id, t)?}))
    }

    pub(super) fn upgrade_pipelines(&self, p: &P) -> Result<Value> {
        let (id, version) = (p.s("id")?, p.n("version")?);
        self.upgrade(id, version, &serde_json::from_value::<Vec<String>>(p.0["pipelines"].clone())?)
    }

    /// Point pipelines at another version of an agent. Only the text of the reference changes.
    fn upgrade(&self, agent: &str, version: i64, pipelines: &[String]) -> Result<Value> {
        self.ws.agent(agent, version as u32)?;
        let mut done = vec![];
        for id in pipelines {
            let t = self.ws.pipeline_text(id)?;
            let new = t
                .split_inclusive(|c: char| !(c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '@')))
                .map(|w| {
                    let word =
                        w.trim_end_matches(|c: char| !(c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '@')));
                    if at(word).0 == agent && at(word).1.is_some() {
                        w.replacen(word, &format!("{agent}@{version}"), 1)
                    } else {
                        w.to_string()
                    }
                })
                .collect::<String>();
            if new != t {
                self.ws.save_pipeline(id, &new)?;
                done.push(id.clone())
            }
        }
        Ok(json!({"changed": done}))
    }

    /// What this agent would be told in a repository.
    pub(super) async fn preview(&self, p: &P<'_>) -> Result<Value> {
        let a: Agent = parse(p.s("text")?).map_err(|i| anyhow::anyhow!(i.message))?;
        let repository = p.o("repository").map(|r| self.ws.repository(r)).transpose()?;
        let settings = self.ws.settings()?;
        let files: Vec<Context> = settings
            .context
            .iter()
            .chain(&a.context)
            .chain(repository.iter().flat_map(|r| &r.context))
            .cloned()
            .collect();
        let docs =
            files.iter().filter_map(|c| c.file.clone()).filter_map(|f| Some((f.clone(), self.ws.doc(&f)?))).collect();
        let step = Step {
            id: "step".into(),
            uses: "core/agent".into(),
            writes: p.b("write").then_some(Writes::Code),
            ..Default::default()
        };
        let snap = Snapshot {
            id: "preview".into(),
            pipeline: Pipeline {
                version: 1,
                name: "".into(),
                description: "".into(),
                extends: None,
                repository: None,
                instructions: "".into(),
                context: vec![],
                triggers: vec![],
                notify: vec![],
                limits: None,
                steps: vec![],
            },
            agents: BTreeMap::new(),
            repository_id: "".into(),
            settings,
            docs,
            ext: BTreeMap::new(),
            yaml: "".into(),
            host: None,
            along: vec![],
            repository: repository.clone(),
        };
        let base = repository
            .as_ref()
            .and_then(|r| git::git(&expand(&r.path), &["rev-parse", "--verify", "--quiet", &r.base]).ok());
        let parts = self.layers(&snap, &step, &AgentUse::default(), &a, base.as_deref()).await?;
        Ok(json!(
            parts
                .iter()
                .map(|x| json!({"layer": x.layer, "name": x.name, "text": x.text, "tokens": prompt::tokens(&x.text)}))
                .collect::<Vec<_>>()
        ))
    }
}

//! Settings, model connections and secrets.

use std::collections::BTreeMap;
use std::sync::Arc;

use anyhow::{Result, bail};
use serde_json::{Value, json};
use tokio_util::sync::CancellationToken;

use super::{P, tempdir};
use crate::check::valid_id;
use crate::engine::Core;
use crate::model::*;
use crate::{git, runner};

impl Core {
    /// Saves a connection, and its key apart from it in the secret store.
    pub(super) fn save_connection(&self, p: &P) -> Result<Value> {
        let c: Connection = serde_json::from_value(p.0["connection"].clone())?;
        if !valid_id(&c.id) {
            bail!("the short name uses a-z, 0-9, - and _")
        }
        let url = &c.base_url;
        let safe =
            url.starts_with("https://") || url.starts_with("http://127.0.0.1") || url.starts_with("http://localhost");
        if !url.is_empty() && !safe {
            bail!("the address has to start with https://")
        }
        if let Some(k) = p.o("key") {
            self.secrets.set(&format!("connection/{}", c.id), k)?
        }
        let mut s = self.ws.settings()?;
        s.connections.retain(|x| x.id != c.id);
        s.connections.push(c);
        self.ws.save_settings(&s)?;
        Ok(json!({}))
    }

    pub(super) fn delete_connection(&self, id: &str) -> Result<Value> {
        let mut s = self.ws.settings()?;
        s.connections.retain(|x| x.id != id);
        self.ws.save_settings(&s)?;
        self.secrets.delete(&format!("connection/{id}"))?;
        Ok(json!({}))
    }

    pub(super) fn list_connections(&self) -> Result<Value> {
        let connections = self.ws.settings()?.connections;
        let list = connections.iter().map(|c| {
            let has_key = self.secrets.names().contains(&format!("connection/{}", c.id));
            json!({"connection": c, "has_key": has_key})
        });
        Ok(list.collect())
    }

    /// Which of the command line tools are there.
    pub(super) async fn probe_tools(&self) -> Value {
        json!({"claude": runner::probe("claude-code").await, "codex": runner::probe("codex").await})
    }

    /// One short question to a model through a connection, to see that it answers.
    pub(super) async fn try_model(self: &Arc<Self>, p: &P<'_>) -> Result<Value> {
        let runner_name = p.s("runner")?;
        let connection = match p.0.get("connection").filter(|c| c.is_object()) {
            None => None,
            Some(c) => {
                let c: Connection = serde_json::from_value(c.clone())?;
                let k = p.o("key").map(str::to_string).or_else(|| self.secrets.get(&format!("connection/{}", c.id)));
                Some((c, k))
            }
        };
        let a = Agent {
            name: "test".into(),
            runner: runner_name.into(),
            model: p.o("model").unwrap_or("").into(),
            effort: Some("low".into()),
            ..Default::default()
        };
        let dir = tempdir()?;
        let walls = crate::sandbox::Walls {
            tree: dir.clone(),
            hidden: vec![self.data.join("weir.db"), self.ws.home.clone()],
            writable: vec![],
        };
        let none = CancellationToken::new();
        let schema = json!({
            "type": "object",
            "properties": {"answer": {"type": "string"}},
            "required": ["answer"],
            "additionalProperties": false,
        });
        let r = runner::run(
            runner::AgentJob {
                agent: &a,
                system: "Answer in one word.".into(),
                prompt: "Say ok.".into(),
                schema,
                write: false,
                resume: None,
                walls: &walls,
                connection,
                secrets: BTreeMap::new(),
                limit: std::time::Duration::from_secs(90),
                budget: Some(0.5),
                cancel: &none,
                track: None,
                tmp: self.data.join("tmp"),
                on: &mut |_| {},
            },
            None,
            &Value::Null,
            "",
        )
        .await;
        let _ = std::fs::remove_dir_all(dir);
        Ok(match r {
            Ok(d) => json!({"ok": true, "tokens": d.tokens, "cost_usd": d.cost_usd}),
            Err(t) => {
                let kind = match &t {
                    runner::Trouble::SignIn(_) => "sign-in",
                    runner::Trouble::Model(_) => "model",
                    _ => "other",
                };
                json!({"ok": false, "kind": kind, "error": t.to_string()})
            }
        })
    }

    /// The names of saved secrets. Connection keys are handled with their connection.
    pub(super) fn list_secrets(&self) -> Value {
        self.secrets.names().into_iter().filter(|n| !n.starts_with("connection/")).collect()
    }

    pub(super) fn get_settings(&self) -> Result<Value> {
        Ok(json!({"settings": self.ws.settings()?, "home": self.ws.home, "data": self.data}))
    }

    /// Connections and folders in development have their own calls and are kept as they were.
    pub(super) fn save_settings(&self, p: &P) -> Result<Value> {
        let mut s: Settings = serde_json::from_value(p.0["settings"].clone())?;
        git::globs(&s.protected)?;
        let old = self.ws.settings()?;
        s.connections = old.connections;
        s.develop = old.develop;
        self.ws.save_settings(&s)?;
        Ok(json!({}))
    }
}

//! Settings, model connections and secrets.

use std::collections::BTreeMap;
use std::os::unix::fs::DirBuilderExt;
use std::sync::Arc;

use anyhow::{Context as _, Result, bail};
use serde_json::{Value, json};
use tokio_util::sync::CancellationToken;

use super::{P, tempdir};
use crate::access;
use crate::check::valid_id;
use crate::engine::Core;
use crate::git;
use crate::model::*;
use crate::proc::Redact;
use crate::runner::{self, tools};
use crate::sandbox::expand;

impl Core {
    /// Saves a connection, and its key apart from it in the secret store.
    pub(super) fn save_connection(&self, p: &P) -> Result<Value> {
        let c: Connection = serde_json::from_value(p.0["connection"].clone())?;
        if !valid_id(&c.id) || c.id == access::LOGIN {
            bail!("the short name uses a-z, 0-9, - and _, and is not `{}`", access::LOGIN)
        }
        if let Some(why) = c.address_problem() {
            bail!(why)
        }
        if let Some(k) = p.o("key") {
            self.secrets.set(&access::key_name(&c.id), k)?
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
        s.access.retain(|_, x| x != id);
        self.ws.save_settings(&s)?;
        self.secrets.delete(&access::key_name(id))?;
        Ok(json!({}))
    }

    /// Changes how every agent of a provider gets to its model, except those that have chosen for themselves.
    pub(super) fn use_connection(&self, p: &P) -> Result<Value> {
        let provider: Provider = serde_json::from_value(p.0["provider"].clone())?;
        let id = p.s("id")?;
        let mut s = self.ws.settings()?;
        if id == access::LOGIN {
            s.access.remove(&provider);
        } else {
            if !s.connections.iter().any(|c| c.id == id && c.provider == provider) {
                bail!("there is no such connection for this provider")
            }
            s.access.insert(provider, id.into());
        }
        self.ws.save_settings(&s)?;
        Ok(json!({}))
    }

    pub(super) fn list_connections(&self) -> Result<Value> {
        let s = self.ws.settings()?;
        let keys = self.secrets.names();
        let list = s.connections.iter().map(|c| {
            json!({
                "connection": c,
                "has_key": keys.contains(&access::key_name(&c.id)),
                "used": s.access.get(&c.provider) == Some(&c.id),
            })
        });
        Ok(list.collect())
    }

    /// Which of the command line tools are there.
    pub(super) async fn probe_tools(&self) -> Value {
        let [claude, codex] = &tools::TOOLS;
        let (claude, codex) = tokio::join!(claude.probe(), codex.probe());
        json!([claude, codex])
    }

    /// One short question to a model, through a connection or the tool's own sign-in, to see that it answers.
    pub(super) async fn try_model(self: &Arc<Self>, p: &P<'_>) -> Result<Value> {
        let a = Agent {
            name: "test".into(),
            runner: p.s("runner")?.into(),
            model: p.o("model").unwrap_or("").into(),
            effort: Some("low".into()),
            connection: Some(p.o("connection").unwrap_or(access::LOGIN).into()),
            ..Default::default()
        };
        let access = match access::of(&a, &self.ws.settings()?, self.secrets.as_ref()) {
            Ok(access) => access,
            Err(why) => return Ok(json!({"ok": false, "kind": "sign-in", "error": why})),
        };
        let hide = Redact::new(access.endpoint().map(|e| e.key.into()));
        let dir = tempdir()?;
        let walls = crate::sandbox::Walls {
            tree: dir.clone(),
            hidden: vec![self.data.join("weir.db"), self.ws.home.clone()],
            ..Default::default()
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
                live: false,
                resume: None,
                walls: &walls,
                access: access.as_ref(),
                secrets: BTreeMap::new(),
                settings: Obj::new(),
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
            Err(t) => json!({"ok": false, "kind": t.code(), "error": hide.text(&t.to_string())}),
        })
    }

    /// The names of saved secrets. Connection keys are handled with their connection.
    pub(super) fn list_secrets(&self) -> Value {
        self.secrets.names().into_iter().filter(|n| !n.starts_with(access::KEYS)).collect()
    }

    /// A name with a slash says whose it is, so there has to be somebody of that name.
    pub(super) fn set_secret(&self, name: &str, value: &str) -> Result<()> {
        if let Some((of, _)) = name.split_once('/')
            && !self.ws.extensions().0.iter().any(|x| x.manifest.name == of)
        {
            bail!("a name with a slash is for the secrets of an extension, and there is none called `{of}`")
        }
        self.secrets.set(name, value)
    }

    pub(super) fn get_settings(&self) -> Result<Value> {
        let own = self.data.join("trees");
        Ok(json!({"settings": self.ws.settings()?, "home": self.ws.home, "data": self.data, "trees": own}))
    }

    /// Whether checkouts can be made in a folder that somebody has chosen for them.
    fn may_hold_trees(&self, chosen: &str) -> Result<()> {
        if chosen.is_empty() {
            return Ok(());
        }
        let dir = expand(chosen);
        if !dir.is_absolute() {
            bail!("write the whole path of the folder, or one that begins with `~/`")
        }
        if !self.apart(&dir) {
            bail!("choose a folder for the checkouts alone. Everything in it is closed to other runs")
        }
        std::fs::DirBuilder::new().recursive(true).mode(0o700).create(&dir)?;
        if git::git(&dir, &["rev-parse", "--show-toplevel"]).is_ok() {
            bail!("this folder is in a Git repository. Choose one outside of it")
        }
        let probe = dir.join(".weir");
        std::fs::write(&probe, "").with_context(|| format!("nothing can be written to {}", dir.display()))?;
        let _ = std::fs::remove_file(probe);
        Ok(())
    }

    /// Connections and folders in development have their own calls and are kept as they were.
    pub(super) fn save_settings(&self, p: &P) -> Result<Value> {
        let mut s: Settings = serde_json::from_value(p.0["settings"].clone())?;
        git::globs(&s.protected)?;
        let old = self.ws.settings()?;
        if s.trees != old.trees {
            self.may_hold_trees(&s.trees)?
        }
        s.connections = old.connections;
        s.access = old.access;
        s.develop = old.develop;
        s.extensions = old.extensions;
        self.ws.save_settings(&s)?;
        self.make_room(&s);
        Ok(json!({}))
    }
}

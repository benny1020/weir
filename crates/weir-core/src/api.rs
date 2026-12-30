//! The one door the window uses: `call(method, params)`.
//!
//! The desktop app and `weir serve` both go through here. Extensions and the
//! command line have no way in, which is why approvals can live here.

use std::path::PathBuf;
use std::sync::Arc;

use anyhow::{Context as _, Result, bail};
use serde_json::{Value, json};

use crate::engine::Core;
use crate::people::me;

mod agents;
mod extensions;
mod pipelines;
mod repositories;
mod runs;
mod settings;
mod setup;

pub use setup::BUNDLED;

pub const TEMPLATES: &str = include_str!("../../../templates/index.json");

/// The parameters of one call.
struct P<'a>(&'a Value);
impl P<'_> {
    /// A text that has to be there.
    fn s(&self, k: &str) -> Result<&str> {
        self.0[k].as_str().with_context(|| format!("`{k}` is missing"))
    }
    /// A text that may be left out or empty.
    fn o(&self, k: &str) -> Option<&str> {
        self.0[k].as_str().filter(|s| !s.is_empty())
    }
    /// A number that has to be there.
    fn n(&self, k: &str) -> Result<i64> {
        self.0[k].as_i64().with_context(|| format!("`{k}` is missing"))
    }
    /// A switch, off unless it is `true`.
    fn b(&self, k: &str) -> bool {
        self.0[k] == true
    }
}

/// The answer of a call that has nothing to say.
fn done(_: ()) -> Value {
    json!({})
}

impl Core {
    pub async fn call(self: &Arc<Self>, name: &str, params: Value) -> Result<Value> {
        let p = P(&params);
        match name {
            "overview" => self.overview(),
            "setup" => self.first_setup(&p),
            "demo" => self.demo_start(&p).await,

            "runs.list" => self.list_runs(&p),
            "runs.stats" => self.run_stats(&p),
            "runs.get" => self.run_view(p.n("id")?),
            "runs.start" => self.start(&p),
            "runs.ahead" => self.look_ahead(&p),
            "runs.stop" => self.stop(p.n("id")?).await.map(done),
            "runs.pause" => self.pause(p.n("id")?).await.map(done),
            "runs.resume" => self.resume(p.n("id")?).map(done),
            "runs.restart" => self.restart_from(&p).await,
            "runs.delete" => self.delete_run(p.n("id")?).await,
            "runs.diff" => self.diff(p.n("id")?, p.o("path")),
            "agent_runs.get" => self.agent_run(p.n("id")?),
            "artifacts.get" => self.artifact(&p),
            "logs" => self.log_lines(&p),
            "record" => self.audit_record(&p),

            "waits.list" => Ok(json!(self.open_waits()?)),
            "waits.decide" => self.decide(p.n("id")?, &p.0["decision"]).await,
            "waits.undo" => self.undo(p.n("id")?).map(done),
            "waits.now" => self.go_now(p.n("id")?).map(done),

            "talk.get" => self.conversation(p.n("run")?, p.s("step")?, p.s("agent")?),
            "talk.send" => self.send_words(&p),
            "talk.stop" => {
                self.hush(p.n("id")?);
                Ok(json!({}))
            }
            "talk.apply" => self.apply(p.n("id")?).await,
            "talk.dismiss" => self.dismiss(p.n("id")?).map(done),

            "templates.list" => self.list_templates(),
            "pipelines.list" => self.pipelines(),
            "pipelines.get" => self.pipeline(p.s("id")?),
            "pipelines.check" => self.check_pipeline(&p),
            "pipelines.create" => self.create(&p),
            "pipelines.save" => self.save_pipeline_text(&p),
            "pipelines.deploy" => self.deploy(p.s("id")?, Some(&p.0["agreed"])),
            "pipelines.toggle" => self.toggle_pipeline(&p),
            "pipelines.delete" => self.delete_pipeline(p.s("id")?),
            "pipelines.export" => self.export_pipeline(&p),
            "pipelines.preview" => self.preview_import(&p),
            "pipelines.import" => self.import_pipeline(&p),
            "standards.list" => Ok(json!(self.ws.standards())),
            "standards.get" => self.standard(&p),
            "standards.save" => self.save_standard(&p),

            "agents.list" => Ok(self.list_agents()),
            "agents.get" => self.agent_view(&p),
            "agents.save" => self.save_agent(&p),
            "agents.check" => self.check_agent_text(p.s("text")?),
            "agents.upgrade" => self.upgrade_pipelines(&p),
            "agents.preview" => self.preview(&p).await,

            "repositories.list" => Ok(self.list_repositories()),
            "repositories.get" => self.repository_view(p.s("id")?),
            "repositories.inspect" => self.inspect_repository(p.s("path")?),
            "repositories.save" => self.save_repository(&p),
            "rules.list" => Ok(self.list_rules()),
            "rules.save" => self.ws.save_doc(p.s("file")?, p.s("text")?).map(done),

            "extensions.list" => Ok(self.list_extensions()),
            "extensions.new" => self.new_extension(&p),
            "extensions.check" => self.check_extension(p.s("dir")?).await,
            "extensions.inspect" => self.inspect_extension(p.s("dir")?),
            "extensions.install" => self.install_extension(p.s("dir")?),
            "extensions.develop" => self.develop_extension(p.s("dir")?),
            "extensions.undevelop" => self.undevelop(p.s("name")?).map(done),
            "extensions.settings" => self.save_extension_settings(&p),
            "extensions.try" => self.try_out(&p).await,

            "connections.save" => self.save_connection(&p),
            "connections.delete" => self.delete_connection(p.s("id")?),
            "connections.use" => self.use_connection(&p),
            "connections.list" => self.list_connections(),
            "connections.probe" => Ok(self.probe_tools().await),
            "connections.test" => self.try_model(&p).await,
            "secrets.missing" => self.unsaved(&p),
            "secrets.list" => Ok(self.list_secrets()),
            "secrets.set" => self.set_secret(p.s("name")?, p.s("value")?).map(done),
            "secrets.delete" => self.secrets.delete(p.s("name")?).map(done),
            "settings.get" => self.get_settings(),
            "settings.save" => self.save_settings(&p),
            other => bail!("there is no `{other}`"),
        }
    }

    fn overview(&self) -> Result<Value> {
        let s = self.ws.settings()?;
        let count = |sql: &str| -> Result<Value> { Ok(self.db.row(sql, [])?.map_or(json!(0), |r| r["n"].clone())) };
        let ready = self.ws.home.join("weir.yml").exists();
        let language = if s.language.is_empty() { "ko" } else { &s.language };
        let leads = self.leads();
        let waiting = count("SELECT count(*) AS n FROM waits WHERE status = 'open'")?;
        let working = count("SELECT count(*) AS n FROM runs WHERE status IN ('running', 'queued', 'sleeping')")?;
        Ok(json!({
            "version": env!("CARGO_PKG_VERSION"),
            "ready": ready,
            "name": s.name,
            "language": language,
            "user": me(),
            "home": self.ws.home,
            "leads": leads,
            "waiting": waiting,
            "working": working,
            "repositories": self.repository_statuses(),
        }))
    }

    /// Each repository with the status of its latest run.
    fn repository_statuses(&self) -> Vec<Value> {
        self.ws
            .repositories()
            .into_iter()
            .map(|id| {
                let r = self.ws.repository(&id).ok();
                let latest = self
                    .db
                    .row("SELECT status FROM runs WHERE repository = ?1 ORDER BY id DESC LIMIT 1", [&id])
                    .ok()
                    .flatten();
                json!({"id": id, "name": r.map(|r| r.name), "status": latest.map(|x| x["status"].clone())})
            })
            .collect()
    }
}

fn tempdir() -> Result<PathBuf> {
    let d = std::env::temp_dir().join(format!("weir-{}", uuid::Uuid::now_v7()));
    std::fs::create_dir_all(&d)?;
    Ok(d)
}

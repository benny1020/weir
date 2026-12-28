//! The one door the window uses: `call(method, params)`.
//!
//! The desktop app and `weir serve` both go through here. Extensions and the
//! command line have no way in, which is why approvals can live here.

use std::collections::BTreeMap;
use std::sync::Arc;

use anyhow::{Context as _, Result, bail};
use base64::{Engine as _, prelude::BASE64_STANDARD as B64};
use rusqlite::params;
use serde_json::{Value, json};
use tokio_util::sync::CancellationToken;

use crate::check::{self, check_agent, parse, valid_id, with_defaults};
use crate::engine::{Core, audit};
use crate::expr::text;
use crate::ext::{Call, Extension, call, method, self_check, split};
use crate::model::*;
use crate::people::me;
use crate::sandbox::expand;
use crate::store::now;
use crate::triggers::{NewRun, key, queue};
use crate::ws::Snapshot;
use crate::{bundle, git, prompt, runner, scaffold};

pub const TEMPLATES: &str = include_str!("../../../templates/index.json");
const DEMO: &str = include_str!("../../../templates/demo/script.json");
macro_rules! files { ($($n:literal),* $(,)?) => { [$(($n, include_str!(concat!("../../../templates/", $n)))),*] } }
const PIPELINES: [(&str, &str); 6] = files![
    "pipelines/development.yml",
    "pipelines/openai-harness.yml",
    "pipelines/openai-symphony.yml",
    "pipelines/claude-code-team.yml",
    "pipelines/anthropic-documents.yml",
    "pipelines/blank.yml"
];
const AGENTS: [(&str, &str); 7] = files![
    "agents/requirements.yml",
    "agents/investigator.yml",
    "agents/architect.yml",
    "agents/architecture-reviewer.yml",
    "agents/security-reviewer.yml",
    "agents/developer.yml",
    "agents/code-reviewer.yml"
];
const STANDARD: &str = include_str!("../../../templates/standards/development.yml");
/// Extensions that come with the app, as (path, content).
const EXTENSIONS: [(&str, &str); 12] = [
    ("github/extension.yml", include_str!("../../../extensions/github/extension.yml")),
    ("github/main.mjs", include_str!("../../../extensions/github/main.mjs")),
    ("github/weir.mjs", include_str!("../../../extensions/github/weir.mjs")),
    ("github/fixtures/pr.dry.json", include_str!("../../../extensions/github/fixtures/pr.dry.json")),
    ("jira-ticket/extension.yml", include_str!("../../../extensions/jira-ticket/extension.yml")),
    ("jira-ticket/main.mjs", include_str!("../../../extensions/jira-ticket/main.mjs")),
    ("jira-ticket/weir.mjs", include_str!("../../../extensions/jira-ticket/weir.mjs")),
    (
        "jira-ticket/fixtures/ticket.example.json",
        include_str!("../../../extensions/jira-ticket/fixtures/ticket.example.json"),
    ),
    ("http-notify/extension.yml", include_str!("../../../extensions/http-notify/extension.yml")),
    ("http-notify/main.mjs", include_str!("../../../extensions/http-notify/main.mjs")),
    ("http-notify/weir.mjs", include_str!("../../../extensions/http-notify/weir.mjs")),
    (
        "http-notify/fixtures/post.waiting.json",
        include_str!("../../../extensions/http-notify/fixtures/post.waiting.json"),
    ),
];

struct P<'a>(&'a Value);
impl P<'_> {
    fn s(&self, k: &str) -> Result<&str> {
        self.0[k].as_str().with_context(|| format!("`{k}` is missing"))
    }
    fn o(&self, k: &str) -> Option<&str> {
        self.0[k].as_str().filter(|s| !s.is_empty())
    }
    fn n(&self, k: &str) -> Result<i64> {
        self.0[k].as_i64().with_context(|| format!("`{k}` is missing"))
    }
    fn b(&self, k: &str) -> bool {
        self.0[k] == true
    }
}

impl Core {
    pub async fn call(self: &Arc<Self>, name: &str, params: Value) -> Result<Value> {
        let p = P(&params);
        Ok(match name {
            "overview" => self.overview()?,
            "setup" => self.setup(p.o("name").unwrap_or("Weir"), p.o("language").unwrap_or("ko"), p.o("provider").unwrap_or("both"))?,
            "demo" => self.demo_start().await?,

            "runs.list" => self.runs(&p)?,
            "runs.get" => self.run_view(p.n("id")?)?,
            "runs.start" => self.start(&p)?,
            "runs.stop" => { self.stop(p.n("id")?).await?; json!({}) }
            "runs.pause" => { self.pause(p.n("id")?).await?; json!({}) }
            "runs.resume" => { self.resume(p.n("id")?)?; json!({}) }
            "runs.restart" => self.restart(p.n("id")?, p.s("step")?, p.o("note").unwrap_or(""), p.b("clean")).await?,
            "runs.delete" => self.delete_run(p.n("id")?)?,
            "runs.diff" => self.diff(p.n("id")?, p.o("path"))?,
            "agent_runs.get" => self.db.row("SELECT * FROM agent_runs WHERE id = ?1", [p.n("id")?])?.context("not found")?,
            "artifacts.get" => self.db.row("SELECT * FROM artifacts WHERE run_id = ?1 AND step = ?2 AND version = ?3", params![p.n("run")?, p.s("step")?, p.n("version")?])?.context("not found")?,
            "logs" => json!(self.db.rows("SELECT id, source, line, at FROM logs WHERE step_run_id = ?1 AND id > ?2 ORDER BY id LIMIT 5000", params![p.n("step_run")?, p.0["after"].as_i64().unwrap_or(0)])?),
            "record" => json!(self.db.rows("SELECT a.*, r.title FROM audit a LEFT JOIN runs r ON r.id = a.run_id WHERE (?1 IS NULL OR a.run_id = ?1) ORDER BY a.id DESC LIMIT 500", params![p.0["run"].as_i64()])?),

            "waits.list" => json!(self.open_waits()?),
            "waits.decide" => self.decide(p.n("id")?, &p.0["decision"]).await?,
            "waits.undo" => { self.undo(p.n("id")?)?; json!({}) }
            "waits.now" => { self.go_now(p.n("id")?)?; json!({}) }
            "chat.send" => json!({"id": self.chat(p.n("wait")?, p.s("text")?, p.o("quote"))?}),
            "chat.apply" => self.apply(p.n("id")?).await?,
            "chat.dismiss" => { self.dismiss(p.n("id")?)?; json!({}) }

            "templates.list" => serde_json::from_str::<Vec<Value>>(TEMPLATES)?.into_iter().map(|mut t| { let y = template(t["id"].as_str().unwrap()).unwrap(); let (pl, _) = self.ws.resolve(&y); t["steps"] = pl.map_or(json!([]), |x| json!(x.steps)); t["yaml"] = y.into(); t }).collect(),
            "pipelines.list" => self.pipelines()?,
            "pipelines.get" => self.pipeline(p.s("id")?)?,
            "pipelines.check" => { let (pl, issues) = self.ws.resolve(p.s("text")?); json!({"pipeline": pl, "issues": issues}) }
            "pipelines.create" => self.create(&p)?,
            "pipelines.save" => { let t = p.s("text")?; parse::<Pipeline>(t).map_err(|i| anyhow::anyhow!("{}{}", i.line.map_or(String::new(), |l| format!("line {l}: ")), i.message))?; self.ws.save_pipeline(p.s("id")?, t)?; self.pipeline(p.s("id")?)? }
            "pipelines.deploy" => self.deploy(p.s("id")?)?,
            "pipelines.toggle" => { self.db.exec("UPDATE deployments SET active = ?2 WHERE pipeline = ?1", params![p.s("id")?, p.b("on")])?; json!({}) }
            "pipelines.delete" => { let id = p.s("id")?; self.ws.delete_pipeline(id)?; self.db.exec("UPDATE deployments SET active = 0 WHERE pipeline = ?1", [id])?; json!({}) }
            "pipelines.export" => { let (n, b) = bundle::export(&self.ws, p.s("id")?, p.b("all"))?; match p.o("to") { Some(to) => { std::fs::write(to, b)?; json!({"name": n, "to": to}) } None => json!({"name": n, "body": B64.encode(b)}) } }
            "pipelines.preview" => bundle::preview(&self.ws, &body(&p)?)?,
            "pipelines.import" => bundle::import(&self.ws, &body(&p)?, p.s("id")?, &serde_json::from_value(p.0["swap"].clone()).unwrap_or_default(), p.o("repository"))?,
            "standards.list" => json!(self.ws.standards()),
            "standards.get" => json!({"text": self.ws.standard_text(p.s("id")?, p.n("version")? as u32)?}),
            "standards.save" => { let t = p.s("text")?; let (pl, issues) = self.ws.resolve(t); if let Some(i) = issues.iter().find(|i| i.error && !i.message.contains("has no `") && !i.message.contains("say which `repository:`")) { bail!("{}", i.message) } if pl.is_none_or(|x| x.extends.is_some()) { bail!("a team standard cannot extend another one") } json!({"version": self.ws.save_standard(p.s("id")?, t)?}) }

            "agents.list" => json!(self.ws.agents().into_iter().map(|(id, vs)| { let v = *vs.last().unwrap(); let a = self.ws.agent(&id, v); json!({"id": id, "version": v, "versions": vs, "agent": a.as_ref().ok(), "error": a.err().map(|e| e.to_string()), "used": self.uses_of(&id)}) }).collect::<Vec<_>>()),
            "agents.get" => { let (id, v) = (p.s("id")?, p.n("version")? as u32); let a = self.ws.agent(id, v)?; json!({"id": id, "version": v, "text": self.ws.agent_text(id, v)?, "issues": check_agent(&a, &self.ws.settings()?.connections, &self.ws.known()), "agent": a, "used": self.uses_of(id)}) }
            "agents.save" => self.save_agent(&p)?,
            "agents.check" => match parse::<Agent>(p.s("text")?) { Ok(a) => json!({"issues": check_agent(&a, &self.ws.settings()?.connections, &self.ws.known()), "agent": a}), Err(i) => json!({"issues": [i], "agent": null}) },
            "agents.upgrade" => self.upgrade(p.s("id")?, p.n("version")?, &serde_json::from_value::<Vec<String>>(p.0["pipelines"].clone())?)?,
            "agents.preview" => self.preview(&p).await?,

            "repositories.list" => json!(self.ws.repositories().into_iter().map(|id| { let r = self.ws.repository(&id); let gh = r.as_ref().ok().and_then(|r| git::github(&expand(&r.path))); json!({"id": id, "repository": r.as_ref().ok(), "error": r.err().map(|e| e.to_string()), "github": gh}) }).collect::<Vec<_>>()),
            "repositories.get" => { let id = p.s("id")?; json!({"id": id, "text": self.ws.repository_text(id)?, "repository": self.ws.repository(id)?}) }
            "repositories.inspect" => inspect(p.s("path")?)?,
            "repositories.save" => { let (id, r) = (p.s("id")?, serde_json::from_value::<Repository>(p.0["repository"].clone())?); let d = expand(&r.path); git::base(&d, &r.base)?; git::globs(&r.protected)?; self.ws.save_repository(id, &serde_saphyr::to_string(&r)?)?; json!({"id": id}) }
            "rules.list" => json!(self.ws.docs().into_iter().map(|f| json!({"file": f, "text": self.ws.doc(&f)})).collect::<Vec<_>>()),
            "rules.save" => { self.ws.save_doc(p.s("file")?, p.s("text")?)?; json!({}) }

            "extensions.list" => { let (ok, broken) = self.ws.extensions(); json!({"extensions": ok.iter().map(|x| self.ext_view(x)).collect::<Vec<_>>(), "broken": broken.iter().map(|(d, e)| json!({"dir": d, "error": e})).collect::<Vec<_>>()}) }
            "extensions.new" => self.new_extension(&p)?,
            "extensions.check" => json!(self_check(&expand(p.s("dir")?)).await),
            "extensions.inspect" => { let x = Extension::load(&expand(p.s("dir")?), false)?; json!({"extension": self.ext_view(&x), "installed": self.ws.extensions().0.iter().find(|y| y.manifest.name == x.manifest.name).map(|y| y.manifest.version.clone())}) }
            "extensions.install" => { let x = self.ws.install(&expand(p.s("dir")?))?; self.undevelop(&x.manifest.name)?; self.ext_view(&x) }
            "extensions.develop" => { let d = expand(p.s("dir")?).canonicalize()?; Extension::load(&d, true)?; let mut s = self.ws.settings()?; let d = d.to_string_lossy().into_owned(); if !s.develop.contains(&d) { s.develop.push(d); self.ws.save_settings(&s)?; } json!({}) }
            "extensions.undevelop" => { self.undevelop(p.s("name")?)?; json!({}) }
            "extensions.try" => self.try_out(&p).await?,

            "connections.save" => { let c: Connection = serde_json::from_value(p.0["connection"].clone())?; if !valid_id(&c.id) { bail!("the short name uses a-z, 0-9, - and _") } if !c.base_url.is_empty() && !(c.base_url.starts_with("https://") || c.base_url.starts_with("http://127.0.0.1") || c.base_url.starts_with("http://localhost")) { bail!("the address has to start with https://") } if let Some(k) = p.o("key") { self.secrets.set(&format!("connection/{}", c.id), k)? } let mut s = self.ws.settings()?; s.connections.retain(|x| x.id != c.id); s.connections.push(c); self.ws.save_settings(&s)?; json!({}) }
            "connections.delete" => { let id = p.s("id")?; let mut s = self.ws.settings()?; s.connections.retain(|x| x.id != id); self.ws.save_settings(&s)?; self.secrets.delete(&format!("connection/{id}"))?; json!({}) }
            "connections.list" => json!(self.ws.settings()?.connections.iter().map(|c| json!({"connection": c, "has_key": self.secrets.names().contains(&format!("connection/{}", c.id))})).collect::<Vec<_>>()),
            "connections.probe" => json!({"claude": runner::probe("claude-code").await, "codex": runner::probe("codex").await}),
            "connections.test" => self.try_model(&p).await?,
            "secrets.list" => json!(self.secrets.names().into_iter().filter(|n| !n.starts_with("connection/")).collect::<Vec<_>>()),
            "secrets.set" => { self.secrets.set(p.s("name")?, p.s("value")?)?; json!({}) }
            "secrets.delete" => { self.secrets.delete(p.s("name")?)?; json!({}) }
            "settings.get" => json!({"settings": self.ws.settings()?, "home": self.ws.home, "data": self.data}),
            "settings.save" => { let mut s: Settings = serde_json::from_value(p.0["settings"].clone())?; git::globs(&s.protected)?; let old = self.ws.settings()?; s.connections = old.connections; s.develop = old.develop; self.ws.save_settings(&s)?; json!({}) }
            other => bail!("there is no `{other}`"),
        })
    }

    fn overview(&self) -> Result<Value> {
        let s = self.ws.settings()?;
        let count = |sql: &str| -> Result<Value> { Ok(self.db.row(sql, [])?.map_or(json!(0), |r| r["n"].clone())) };
        Ok(json!({
            "version": env!("CARGO_PKG_VERSION"), "ready": self.ws.home.join("weir.yml").exists(), "name": s.name, "language": if s.language.is_empty() { "ko" } else { &s.language }, "user": me(), "home": self.ws.home, "leads": self.leads(),
            "waiting": count("SELECT count(*) AS n FROM waits WHERE status = 'open'")?, "working": count("SELECT count(*) AS n FROM runs WHERE status IN ('running', 'queued', 'sleeping')")?,
            "repositories": self.ws.repositories().into_iter().map(|id| { let r = self.ws.repository(&id).ok(); json!({"id": id, "name": r.map(|r| r.name), "status": self.db.row("SELECT status FROM runs WHERE repository = ?1 ORDER BY id DESC LIMIT 1", [&id]).ok().flatten().map(|x| x["status"].clone())}) }).collect::<Vec<_>>(),
        }))
    }

    /// First start: agents, the team standard, the templates' needs and the extensions that come with the app.
    fn setup(&self, name: &str, language: &str, provider: &str) -> Result<Value> {
        let mut s = self.ws.settings()?;
        s.name = name.into();
        s.language = language.into();
        self.ws.save_settings(&s)?;
        for (f, t) in AGENTS {
            let id = f.trim_start_matches("agents/").trim_end_matches(".yml");
            if !self.ws.agents().iter().any(|a| a.0 == id) {
                self.ws.save_agent(id, &for_provider(t, provider))?;
            }
        }
        if self.ws.standards().iter().all(|x| x.0 != "development") {
            self.ws.save_standard("development", STANDARD)?;
        }
        self.install_bundled()?;
        self.overview()
    }

    pub fn install_bundled(&self) -> Result<()> {
        let tmp = tempdir()?;
        for (f, t) in EXTENSIONS {
            crate::ws::write(&tmp.join(f), t)?;
        }
        for n in ["github", "jira-ticket", "http-notify"] {
            let x = Extension::load(&tmp.join(n), false)?;
            if !self.ws.extension_dir(n, &x.manifest.version).exists() {
                self.ws.install(&tmp.join(n))?;
            }
        }
        let _ = std::fs::remove_dir_all(tmp);
        Ok(())
    }

    /// A small shop with prepared answers, so the whole flow can be seen without a model or a cost.
    async fn demo_start(self: &Arc<Self>) -> Result<Value> {
        if !self.ws.home.join("weir.yml").exists() {
            self.setup("Weir", "ko", "both")?;
        }
        let dir = self.data.join("demo-shop");
        let script: Value = serde_json::from_str(DEMO)?;
        if !dir.join(".git").exists() {
            std::fs::create_dir_all(&dir)?;
            for (f, t) in script["repository"].as_object().unwrap() {
                crate::ws::write(&dir.join(f), t.as_str().unwrap())?;
            }
            git::git(&dir, &["init", "-q", "-b", "main"])?;
            git::commit_all(&dir, "Demo shop")?;
        }
        self.ws.save_repository(
            "demo-shop",
            &serde_saphyr::to_string(&Repository {
                name: "demo-shop".into(),
                path: dir.to_string_lossy().into(),
                base: "main".into(),
                commands: [("test".to_string(), "sh test.sh".to_string())].into(),
                protected: vec!["migrations/**".into()],
                ..Default::default()
            })?,
        )?;
        for (f, t) in AGENTS {
            let id = format!("demo-{}", f.trim_start_matches("agents/").trim_end_matches(".yml"));
            let t: String = t
                .lines()
                .map(|l| if l.starts_with("runner:") { "runner: demo" } else { l })
                .collect::<Vec<_>>()
                .join("\n");
            self.ws.save_agent(&id, &t)?;
        }
        let yaml = script["pipeline"].as_str().unwrap();
        if self.ws.pipeline_text("demo").is_err() {
            self.ws.save_pipeline("demo", yaml)?;
        }
        *self.demo.lock().unwrap() = script["answers"].clone();
        self.deploy("demo")?;
        self.start(&P(&json!({"pipeline": "demo", "request": script["request"], "title": script["title"]})))
    }

    fn runs(&self, p: &P) -> Result<Value> {
        let rows = self.db.rows("SELECT id, pipeline, number, title, status, source, repository, branch, test, error, cost_usd, tokens, created_at, ended_at, state, snapshot FROM runs WHERE (?1 IS NULL OR status = ?1) AND (?2 IS NULL OR repository = ?2) AND (?3 IS NULL OR pipeline = ?3) AND (?4 IS NULL OR id < ?4) ORDER BY id DESC LIMIT ?5",
            params![p.o("status"), p.o("repository"), p.o("pipeline"), p.0["before"].as_i64(), p.0["limit"].as_i64().unwrap_or(50).clamp(1, 200)])?;
        let mut out = vec![];
        for mut r in rows {
            let id = r["id"].as_i64();
            let done: BTreeMap<String, String> = self
                .db
                .rows("SELECT step, status FROM step_runs WHERE run_id = ?1 AND stale = 0 ORDER BY id", [id])?
                .into_iter()
                .map(|s| (text(&s["step"]), text(&s["status"])))
                .collect();
            r["steps"] = r["snapshot"]["pipeline"]["steps"].as_array().into_iter().flatten().map(|s| json!({"id": s["id"], "name": s["name"], "use": s["use"], "status": done.get(s["id"].as_str().unwrap_or(""))})).collect();
            r["name"] = r["snapshot"]["pipeline"]["name"].clone();
            r["wait"] = self.db.row("SELECT id, kind, step, status FROM waits WHERE run_id = ?1 AND status IN ('open', 'approved') ORDER BY id DESC LIMIT 1", [id])?.unwrap_or(Value::Null);
            r["changes"] = self.db.row("SELECT count(*) AS n FROM audit WHERE run_id = ?1 AND what IN ('changed the document', 'asked for a change', 'run again', 'start over')", [id])?.map_or(json!(0), |x| x["n"].clone());
            let o = r.as_object_mut().unwrap();
            o.remove("snapshot");
            o.remove("state");
            out.push(r);
        }
        Ok(json!(out))
    }

    fn run_view(&self, id: i64) -> Result<Value> {
        let (mut run, snap, st) = self.run(id)?;
        let change = if run["worktree"].as_str().is_some_and(|w| std::path::Path::new(w).exists())
            || snap.repository.is_none()
        {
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
        Ok(json!({
            "run": run, "pipeline": {"id": snap.id, "name": snap.pipeline.name, "steps": snap.pipeline.steps, "limits": snap.pipeline.limits, "triggers": snap.pipeline.triggers}, "agents": agents, "repository": snap.repository,
            "outside": snap.pipeline.steps.iter().filter(|s| self.changes_outside(&snap, s)).map(|s| s.id.clone()).collect::<Vec<_>>(),
            "steps": self.db.rows("SELECT id, step, attempt, status, output, error, stale, cost_usd, tokens, wake_at, started_at, ended_at, start_sha, end_sha FROM step_runs WHERE run_id = ?1 ORDER BY id", [id])?,
            "agent_runs": self.db.rows("SELECT id, step_run_id, step, agent, status, model, rounds, error, cost_usd, tokens, started_at, ended_at FROM agent_runs WHERE run_id = ?1 ORDER BY id", [id])?,
            "artifacts": self.db.rows("SELECT step, version, data, stale, by, created_at FROM artifacts WHERE run_id = ?1 ORDER BY id", [id])?,
            "wait": self.current_wait(id)?, "messages": self.messages(id)?, "choices": st.choices, "late": st.late, "skipped": st.skipped, "change": change,
            "record": self.db.rows("SELECT at, who, what, detail FROM audit WHERE run_id = ?1 ORDER BY id", [id])?,
        }))
    }

    fn diff(&self, id: i64, path: Option<&str>) -> Result<Value> {
        let (run, snap, _) = self.run(id)?;
        let base = run["base_sha"].as_str().context("this run has no code")?;
        let tree = run["worktree"].as_str().map(std::path::PathBuf::from).filter(|w| w.exists());
        let repo = snap.repository.as_ref().map(|r| expand(&r.path)).context("no repository")?;
        let (dir, to) = match &tree {
            Some(t) => (t.clone(), vec![base.to_string()]),
            None => (repo, vec![base.to_string(), format!("refs/heads/{}", text(&run["branch"]))]),
        };
        let mut args = vec!["diff", "--no-renames", "--no-color", "-U6"];
        args.extend(to.iter().map(String::as_str));
        match path {
            Some(f) => {
                args.extend(["--", f]);
                Ok(json!({"path": f, "diff": prompt::cut(&git::git(&dir, &args)?, 600_000)}))
            }
            None => {
                args[3] = "--numstat";
                args.insert(4, "-z");
                Ok(git::git(&dir, &args)?.split('\0').filter_map(|l| { let mut f = l.splitn(3, '\t'); let (a, r, p) = (f.next()?, f.next()?, f.next()?); Some(json!({"path": p, "added": a.parse::<u32>().unwrap_or(0), "removed": r.parse::<u32>().unwrap_or(0)})) }).collect())
            }
        }
    }

    fn start(&self, p: &P) -> Result<Value> {
        let id = p.s("pipeline")?;
        let test = p.b("test");
        let (snap, number): (Snapshot, i64) = if test {
            (
                self.ws.snapshot(
                    id,
                    &match p.o("text") {
                        Some(t) => t.to_string(),
                        None => self.ws.pipeline_text(id)?,
                    },
                    true,
                )?,
                0,
            )
        } else {
            let d = self
                .db
                .row("SELECT * FROM deployments WHERE pipeline = ?1 ORDER BY number DESC LIMIT 1", [id])?
                .context("deploy this pipeline first")?;
            (serde_json::from_value(d["snapshot"].clone())?, d["number"].as_i64().unwrap())
        };
        let request = p.s("request")?.trim();
        if request.is_empty() {
            bail!("say what should change")
        }
        let mut inputs = json!({"request": request});
        for (k, v) in p.0["inputs"].as_object().into_iter().flatten() {
            inputs[k] = v.clone()
        }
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

    fn delete_run(&self, id: i64) -> Result<Value> {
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

    fn latest(&self, id: &str) -> Result<Option<Value>> {
        self.db.row("SELECT number, active, created_at, snapshot FROM deployments WHERE pipeline = ?1 ORDER BY number DESC LIMIT 1", [id])
    }

    fn pipelines(&self) -> Result<Value> {
        let newest: BTreeMap<String, u32> =
            self.ws.standards().into_iter().filter_map(|(n, v)| Some((n, *v.last()?))).collect();
        let mut out = vec![];
        for id in self.ws.pipelines() {
            let t = self.ws.pipeline_text(&id)?;
            let (p, issues) = self.ws.resolve(&t);
            let d = self.latest(&id)?;
            let std = p.as_ref().and_then(|p| p.extends.clone());
            let newer = std.as_deref().map(at).and_then(|(n, v)| newest.get(n).filter(|x| Some(**x) != v)).copied();
            out.push(json!({
                "id": id, "name": p.as_ref().map(|p| p.name.clone()), "repository": p.as_ref().and_then(|p| p.repository.clone()), "standard": std, "newer": newer, "triggers": p.as_ref().map(|p| p.triggers.iter().map(|t| t.uses.clone()).collect::<Vec<_>>()),
                "steps": p.as_ref().map(|p| p.steps.len()), "errors": issues.iter().filter(|i| i.error).count(), "number": d.as_ref().map(|d| d["number"].clone()), "active": d.as_ref().is_some_and(|d| d["active"] == 1),
                "changed": d.as_ref().is_some_and(|d| d["snapshot"]["yaml"] != t.as_str()), "problem": self.db.row("SELECT error FROM triggers WHERE pipeline = ?1 AND error IS NOT NULL LIMIT 1", [&id])?.map(|x| x["error"].clone()),
                "recent": self.db.rows("SELECT id, status FROM runs WHERE pipeline = ?1 AND test = 0 ORDER BY id DESC LIMIT 10", [&id])?,
            }));
        }
        Ok(json!(out))
    }

    fn pipeline(&self, id: &str) -> Result<Value> {
        let t = self.ws.pipeline_text(id)?;
        let (p, issues) = self.ws.resolve(&t);
        let d = self.latest(id)?;
        let states: Vec<Value> = p
            .iter()
            .flat_map(|p| &p.triggers)
            .map(|t| {
                let k = key(t);
                let mut s = self
                    .db
                    .row(
                        "SELECT next_at, last_at, error FROM triggers WHERE pipeline = ?1 AND trigger = ?2",
                        params![id, k],
                    )
                    .ok()
                    .flatten()
                    .unwrap_or(json!({}));
                s["use"] = t.uses.clone().into();
                s
            })
            .collect();
        Ok(
            json!({"id": id, "text": t, "pipeline": p, "issues": issues, "number": d.as_ref().map(|d| d["number"].clone()), "active": d.as_ref().is_some_and(|d| d["active"] == 1), "deployed": d.map(|d| d["snapshot"]["yaml"].clone()), "triggers": states,
            "versions": self.db.rows("SELECT number, created_at FROM deployments WHERE pipeline = ?1 ORDER BY number DESC LIMIT 50", [id])?}),
        )
    }

    fn create(&self, p: &P) -> Result<Value> {
        let id = p.s("id")?;
        if self.ws.pipelines().iter().any(|x| x == id) {
            bail!("there is already a pipeline called `{id}`")
        }
        let mut t = match p.o("text") {
            Some(t) => t.to_string(),
            None => template(p.s("template")?).context("no such template")?,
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
        if let Some(r) = p.o("repository") {
            if !t.contains("\nrepository:") {
                t = t.replacen("\ntriggers:", &format!("\nrepository: {r}\ntriggers:"), 1)
            }
        }
        self.ws.save_pipeline(id, &t)?;
        self.pipeline(id)
    }

    fn deploy(&self, id: &str) -> Result<Value> {
        let snap = self.ws.snapshot(id, &self.ws.pipeline_text(id)?, false)?;
        let body = serde_json::to_string(&snap)?;
        let n = self.db.tx(|t| {
            let last = crate::store::row(
                t,
                "SELECT number, snapshot FROM deployments WHERE pipeline = ?1 ORDER BY number DESC LIMIT 1",
                [id],
            )?;
            if let Some(l) = &last {
                if l["snapshot"] == serde_json::from_str::<Value>(&body)? {
                    t.execute("UPDATE deployments SET active = 1 WHERE pipeline = ?1", [id])?;
                    return Ok(l["number"].as_i64().unwrap());
                }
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

    fn uses_of(&self, agent: &str) -> Vec<Value> {
        self.ws.pipelines().into_iter().filter_map(|id| { let (p, _) = self.ws.resolve(&self.ws.pipeline_text(&id).ok()?); Some((id, p?)) })
            .flat_map(|(id, p)| p.steps.iter().flat_map(|s| s.agents.iter().filter(|a| at(&a.uses).0 == agent).map(|a| json!({"pipeline": id, "name": p.name, "step": s.title(), "version": at(&a.uses).1})).collect::<Vec<_>>()).collect::<Vec<_>>()).collect()
    }

    fn save_agent(&self, p: &P) -> Result<Value> {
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
    async fn preview(&self, p: &P<'_>) -> Result<Value> {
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

    fn ext_view(&self, x: &Extension) -> Value {
        let names = self.secrets.names();
        let used: Vec<String> = self
            .ws
            .pipelines()
            .into_iter()
            .filter(|p| self.ws.pipeline_text(p).is_ok_and(|t| t.contains(&format!("{}/", x.manifest.name))))
            .collect();
        let language = self.ws.settings().map(|s| s.language).unwrap_or_default();
        let title = Some(x.manifest.title.to(&language)).filter(|t| !t.is_empty()).unwrap_or(&x.manifest.name);
        let mut view = json!({"name": x.manifest.name, "title": title, "description": x.manifest.description, "version": x.manifest.version, "major": x.major(), "dev": x.dev, "dir": x.dir, "permissions": x.manifest.permissions,
            "secrets": x.manifest.permissions.secrets.iter().map(|s| json!({"name": s, "saved": names.contains(&format!("{}/{s}", x.manifest.name)) || names.contains(s)})).collect::<Vec<_>>(),
            "entries": x.entries().map(|(k, e)| { let mut v = serde_json::to_value(e).unwrap(); v["kind"] = json!(k); v["use"] = format!("{}/{}@{}", x.manifest.name, e.id, x.major()).into(); v }).collect::<Vec<_>>(), "used": used});
        in_language(&mut view, &language);
        view
    }
    fn new_extension(&self, p: &P) -> Result<Value> {
        let root = match p.o("dir") {
            Some(d) => expand(d),
            None => expand("~/WeirExtensions"),
        };
        std::fs::create_dir_all(&root)?;
        let dir = scaffold::create(&root, p.s("name")?, p.s("kind")?, p.o("language").unwrap_or("js"))?;
        let mut s = self.ws.settings()?;
        s.develop.push(dir.canonicalize()?.to_string_lossy().into_owned());
        self.ws.save_settings(&s)?;
        Ok(json!({"dir": dir}))
    }
    fn undevelop(&self, name: &str) -> Result<()> {
        let mut s = self.ws.settings()?;
        s.develop.retain(|d| Extension::load(&expand(d), true).map_or(true, |x| x.manifest.name != name));
        self.ws.save_settings(&s)
    }
    /// Call one entry with the settings on screen. Nothing outside changes.
    async fn try_out(self: &Arc<Self>, p: &P<'_>) -> Result<Value> {
        let uses = p.s("use")?;
        let (name, id) = split(uses).context("which part?")?;
        let x = self.ws.extensions().0.into_iter().find(|x| x.manifest.name == name).context("not installed")?;
        let (kind, e) = x.entry(id).context("no such part")?;
        let cfg = with_defaults(p.0["config"].as_object().unwrap_or(&Obj::new()), &e.config);
        let secrets = self.ext_secrets(&x.manifest, &cfg, &e.config);
        let mut config = Value::Object(cfg);
        for (k, f) in &e.config {
            if f.kind == "secret" {
                if let Some(v) = config[k].as_str().and_then(|n| self.secrets.get(n)) {
                    config[k] = v.into()
                }
            }
        }
        let hide = crate::proc::Redact::new(secrets.values().cloned());
        let none = CancellationToken::new();
        let mut said = vec![];
        let params = json!({"config": config, "cursor": null, "dry_run": kind != check::Kind::Trigger, "context": {"run_id": null, "step_id": null, "attempt": 1, "idempotency_key": "try"}, "run": {"title": "Example", "branch": "weir/example", "base": "main"}, "report": "", "event": {"kind": "waiting", "title": "Example", "pipeline": "Example"}});
        let r = call(
            &x,
            Call {
                method: format!("{}:{id}", method(kind, e)),
                params,
                secrets,
                limit: std::time::Duration::from_secs(60),
                cancel: &none,
                track: None,
                on: &mut |v| said.push(v),
            },
        )
        .await;
        Ok(match r {
            Ok(r) => {
                json!({"ok": true, "events": hide.value(&json!(r.emits.iter().take(5).collect::<Vec<_>>())), "count": r.emits.len(), "result": hide.value(&r.result), "log": hide.value(&json!(said))})
            }
            Err(e) => json!({"ok": false, "error": hide.text(&e.message), "log": hide.value(&json!(said))}),
        })
    }

    /// One short question to a model through a connection, to see that it answers.
    async fn try_model(self: &Arc<Self>, p: &P<'_>) -> Result<Value> {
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
        let schema = json!({"type": "object", "properties": {"answer": {"type": "string"}}, "required": ["answer"], "additionalProperties": false});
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
                json!({"ok": false, "kind": match &t { runner::Trouble::SignIn(_) => "sign-in", runner::Trouble::Model(_) => "model", _ => "other" }, "error": t.to_string()})
            }
        })
    }
}

fn template(id: &str) -> Option<String> {
    PIPELINES.iter().find(|(f, _)| *f == format!("pipelines/{id}.yml")).map(|(_, t)| t.to_string())
}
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
fn tempdir() -> Result<std::path::PathBuf> {
    let d = std::env::temp_dir().join(format!("weir-{}", uuid::Uuid::now_v7()));
    std::fs::create_dir_all(&d)?;
    Ok(d)
}

/// With only one of the two tools at hand, every agent uses that one.
fn for_provider(t: &str, provider: &str) -> String {
    let codex = t.contains("runner: codex");
    match provider {
        "claude" if codex => {
            t.replace("runner: codex", "runner: claude-code").replace("gpt-6.3-astra", "claude-opus-5-6")
        }
        "openai" if !codex => t
            .replace("runner: claude-code", "runner: codex")
            .replace("claude-opus-5-6", "gpt-6.3-astra")
            .replace("claude-sonnet-5-6", "gpt-6.3-astra"),
        _ => t.into(),
    }
}

/// A repository as found on disk, with commands guessed from its files.
fn inspect(path: &str) -> Result<Value> {
    let dir = expand(path);
    let top = git::git(&dir, &["rev-parse", "--show-toplevel"]).context("this folder is not a Git repository")?;
    let top = std::path::PathBuf::from(top);
    let base = git::git(&top, &["symbolic-ref", "--short", "refs/remotes/origin/HEAD"])
        .ok()
        .map(|b| b.trim_start_matches("origin/").to_string())
        .or_else(|| {
            ["main", "master", "develop"]
                .into_iter()
                .find(|b| git::git(&top, &["rev-parse", "--verify", "--quiet", &format!("refs/heads/{b}")]).is_ok())
                .map(String::from)
        })
        .or_else(|| git::git(&top, &["branch", "--show-current"]).ok())
        .unwrap_or_else(|| "main".into());
    let has = |f: &str| top.join(f).exists();
    let mut commands = BTreeMap::new();
    let mut set = |k: &str, v: String| {
        commands.entry(k.to_string()).or_insert(v);
    };
    if let Ok(j) =
        std::fs::read_to_string(top.join("package.json")).map(|t| serde_json::from_str::<Value>(&t).unwrap_or_default())
    {
        let pm = if has("pnpm-lock.yaml") {
            "pnpm"
        } else if has("yarn.lock") {
            "yarn"
        } else if has("bun.lock") || has("bun.lockb") {
            "bun"
        } else {
            "npm"
        };
        for k in ["test", "lint", "build"] {
            if j["scripts"][k].as_str().is_some_and(|s| !s.contains("no test specified")) {
                set(k, if pm == "npm" && k == "test" { "npm test".into() } else { format!("{pm} run {k}") })
            }
        }
        set(
            "install",
            match pm {
                "npm" if has("package-lock.json") => "npm ci".into(),
                "pnpm" => "pnpm install --frozen-lockfile".into(),
                "yarn" => "yarn install --immutable".into(),
                p => format!("{p} install"),
            },
        );
    }
    if has("gradlew") {
        set("test", "./gradlew test".into());
        set("build", "./gradlew build -x test".into())
    }
    if has("mvnw") {
        set("test", "./mvnw -q test".into())
    } else if has("pom.xml") {
        set("test", "mvn -q test".into())
    }
    if has("Cargo.toml") {
        set("test", "cargo test".into());
        set("lint", "cargo clippy -- -D warnings".into())
    }
    if has("go.mod") {
        set("test", "go test ./...".into());
        set("lint", "go vet ./...".into())
    }
    if has("pytest.ini") || has("pyproject.toml") || has("tests/conftest.py") {
        set("test", "python3 -m pytest -q".into())
    }
    if let Ok(m) = std::fs::read_to_string(top.join("Makefile")) {
        for k in ["test", "lint", "build"] {
            if m.lines().any(|l| l.starts_with(&format!("{k}:"))) {
                set(k, format!("make {k}"))
            }
        }
    }
    let name = top.file_name().unwrap_or_default().to_string_lossy().into_owned();
    let id: String = name
        .to_lowercase()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect::<String>()
        .trim_matches('-')
        .into();
    let protected: Vec<&str> = ["migrations/**", "db/migrate/**", "infra/**", "terraform/**", "deploy/**", "k8s/**"]
        .into_iter()
        .filter(|p| has(p.split("/**").next().unwrap()))
        .collect();
    let docs: Vec<&str> = ["AGENTS.md", "CLAUDE.md", "CONTRIBUTING.md", "docs/architecture.md", "ARCHITECTURE.md"]
        .into_iter()
        .filter(|f| has(f))
        .collect();
    Ok(
        json!({"id": id, "github": git::github(&top), "repository": {"name": name, "path": top, "base": base, "commands": commands, "protected": protected, "context": docs.iter().map(|f| json!({"file": f})).collect::<Vec<_>>()}}),
    )
}

/// Puts one text where an extension gives it in several languages.
fn in_language(v: &mut Value, language: &str) {
    match v {
        Value::Array(a) => a.iter_mut().for_each(|x| in_language(x, language)),
        Value::Object(o) => {
            for (k, x) in o {
                // A setting may itself be called `title`, so look for language codes and not only for the name.
                let texts = ["title", "description", "help"].contains(&k.as_str())
                    && x.as_object().is_some_and(|m| !m.is_empty() && m.keys().all(|c| c.len() == 2));
                if texts {
                    if let Ok(w) = serde_json::from_value::<Words>(x.clone()) {
                        *x = w.to(language).into();
                        continue;
                    }
                }
                in_language(x, language);
            }
        }
        _ => {}
    }
}

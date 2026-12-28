//! First start and the demo, from the files that come with the app.

use std::sync::Arc;

use anyhow::Result;
use serde_json::{Value, json};

use super::{P, tempdir};
use crate::engine::Core;
use crate::ext::Extension;
use crate::git;
use crate::model::*;

const DEMO: &str = include_str!("../../../../templates/demo/script.json");
macro_rules! files {
    ($($n:literal),* $(,)?) => {
        [$(($n, include_str!(concat!("../../../../templates/", $n)))),*]
    };
}
pub(super) const PIPELINES: [(&str, &str); 6] = files![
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
const STANDARD: &str = include_str!("../../../../templates/standards/development.yml");
macro_rules! extension_files {
    ($($n:literal),* $(,)?) => {
        [$(($n, include_str!(concat!("../../../../extensions/", $n)))),*]
    };
}
/// Extensions that come with the app, as (path, content).
const EXTENSIONS: [(&str, &str); 12] = extension_files![
    "github/extension.yml",
    "github/main.mjs",
    "github/weir.mjs",
    "github/fixtures/pr.dry.json",
    "jira-ticket/extension.yml",
    "jira-ticket/main.mjs",
    "jira-ticket/weir.mjs",
    "jira-ticket/fixtures/ticket.example.json",
    "http-notify/extension.yml",
    "http-notify/main.mjs",
    "http-notify/weir.mjs",
    "http-notify/fixtures/post.waiting.json",
];

impl Core {
    pub(super) fn first_setup(&self, p: &P) -> Result<Value> {
        self.setup(p.o("name").unwrap_or("Weir"), p.o("language").unwrap_or("ko"), p.o("provider").unwrap_or("both"))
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
    pub(super) async fn demo_start(self: &Arc<Self>) -> Result<Value> {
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
        let repository = Repository {
            name: "demo-shop".into(),
            path: dir.to_string_lossy().into(),
            base: "main".into(),
            commands: [("test".to_string(), "sh test.sh".to_string())].into(),
            protected: vec!["migrations/**".into()],
            ..Default::default()
        };
        self.ws.save_repository("demo-shop", &serde_saphyr::to_string(&repository)?)?;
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

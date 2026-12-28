//! First start and the demo, from the files that come with the app.

use std::sync::Arc;

use anyhow::Result;
use serde_json::{Value, json};

use super::{P, tempdir};
use crate::engine::Core;
use crate::ext::Extension;
use crate::git;
use crate::model::*;

/// What a new team starts with, in one language.
pub(super) struct Starter {
    agents: [(&'static str, &'static str); 7],
    pub(super) pipelines: [(&'static str, &'static str); 6],
    standard: &'static str,
    demo: &'static str,
}
macro_rules! starter {
    ($lang:literal) => {
        Starter {
            agents: starter!(@ $lang, "agents": "requirements", "investigator", "architect",
                "architecture-reviewer", "security-reviewer", "developer", "code-reviewer"),
            pipelines: starter!(@ $lang, "pipelines": "development", "openai-harness", "openai-symphony",
                "claude-code-team", "anthropic-documents", "blank"),
            standard: include_str!(concat!("../../../../templates/", $lang, "/standards/development.yml")),
            demo: include_str!(concat!("../../../../templates/", $lang, "/demo/script.json")),
        }
    };
    (@ $lang:literal, $dir:literal: $($n:literal),*) => {
        [$(($n, include_str!(concat!("../../../../templates/", $lang, "/", $dir, "/", $n, ".yml")))),*]
    };
}
static KO: Starter = starter!("ko");
static EN: Starter = starter!("en");
pub(super) fn starter(language: &str) -> &'static Starter {
    if language == "en" { &EN } else { &KO }
}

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
        let start = starter(language);
        for (id, t) in start.agents {
            if !self.ws.agents().iter().any(|a| a.0 == id) {
                self.ws.save_agent(id, &for_provider(t, provider))?;
            }
        }
        if self.ws.standards().iter().all(|x| x.0 != "development") {
            self.ws.save_standard("development", start.standard)?;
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

    /// What the demo's agents say. A demo that was begun before the last start goes on with the same answers.
    pub(crate) fn demo_answers(&self, language: &str) -> Value {
        let mut held = self.demo.lock().unwrap_or_else(|e| e.into_inner());
        if held.is_null() {
            *held = serde_json::from_str::<Value>(starter(language).demo).map_or(Value::Null, |s| s["answers"].clone())
        }
        held.clone()
    }

    /// A small shop with prepared answers, so the whole flow can be seen without a model or a cost.
    pub(super) async fn demo_start(self: &Arc<Self>) -> Result<Value> {
        if !self.ws.home.join("weir.yml").exists() {
            self.setup("Weir", "ko", "both")?;
        }
        let start = starter(&self.ws.settings()?.language);
        let dir = self.data.join("demo-shop");
        let script: Value = serde_json::from_str(start.demo)?;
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
        for (id, t) in start.agents {
            let id = format!("demo-{id}");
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::check::parse;

    /// Everything but the words has to be the same in both languages.
    #[test]
    fn both_languages_start_with_the_same_thing() {
        fn bones(v: &mut Value) {
            const WORDS: [&str; 6] = ["name", "description", "instructions", "group", "title", "text"];
            match v {
                Value::Object(o) => {
                    for (k, x) in o.iter_mut() {
                        if WORDS.contains(&k.as_str()) && x.is_string() { *x = "".into() } else { bones(x) }
                    }
                }
                Value::Array(a) => a.iter_mut().for_each(bones),
                _ => {}
            }
        }
        let shape = |t: &str| {
            let mut v = serde_json::to_value(parse::<Pipeline>(t).unwrap()).unwrap();
            bones(&mut v);
            v
        };
        let agent = |t: &str| {
            let mut v = serde_json::to_value(parse::<Agent>(t).unwrap()).unwrap();
            bones(&mut v);
            v
        };
        for (a, b) in KO.agents.iter().zip(&EN.agents) {
            assert_eq!(agent(a.1), agent(b.1), "{}", a.0)
        }
        for (a, b) in KO.pipelines.iter().zip(&EN.pipelines) {
            assert_eq!(shape(a.1), shape(b.1), "{}", a.0)
        }
        assert_eq!(shape(KO.standard), shape(EN.standard));
        let [ko, en] = [KO.demo, EN.demo].map(|d| serde_json::from_str::<Value>(d).unwrap());
        assert_eq!(shape(ko["pipeline"].as_str().unwrap()), shape(en["pipeline"].as_str().unwrap()));
        let keys = |v: &Value| v["answers"].as_object().unwrap().keys().cloned().collect::<Vec<_>>();
        assert_eq!(keys(&ko), keys(&en));
        let hangul = |t: &str| t.chars().any(|c| ('가'..='힣').contains(&c));
        assert!(!hangul(EN.demo) && !hangul(EN.standard));
        assert!(EN.agents.iter().chain(&EN.pipelines).all(|(_, t)| !hangul(t)));
    }
}

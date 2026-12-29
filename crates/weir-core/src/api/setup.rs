//! First start and the demo, from the files that come with the app.

use std::sync::Arc;

use anyhow::Result;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use super::P;
use crate::engine::Core;
use crate::ext::Extension;
use crate::git;
use crate::model::*;

/// What a new team starts with, in one language.
pub(super) struct Starter {
    agents: [(&'static str, &'static str); 7],
    pub(super) pipelines: [(&'static str, &'static str); 7],
    standard: &'static str,
    demo: &'static str,
    /// A run of one of the templates, with its answers prepared.
    anthropic: &'static str,
}
macro_rules! starter {
    ($lang:literal) => {
        Starter {
            agents: starter!(@ $lang, "agents": "requirements", "investigator", "architect",
                "architecture-reviewer", "security-reviewer", "developer", "code-reviewer"),
            pipelines: starter!(@ $lang, "pipelines": "development", "openai-harness", "openai-symphony",
                "anthropic-process", "claude-code-team", "anthropic-documents", "blank"),
            standard: include_str!(concat!("../../../../templates/", $lang, "/standards/development.yml")),
            demo: include_str!(concat!("../../../../templates/", $lang, "/demo/script.json")),
            anthropic: include_str!(concat!("../../../../templates/", $lang, "/demo/anthropic.json")),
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
        &[$(($n, include_str!(concat!("../../../../extensions/", $n)))),*]
    };
}
/// The extensions that come with the app.
pub const BUNDLED: [&str; 4] = ["github", "gitlab", "jira-ticket", "http-notify"];
/// Their files, as (path, content).
const EXTENSIONS: &[(&str, &str)] = extension_files![
    "github/extension.yml",
    "github/main.mjs",
    "github/weir.d.mts",
    "github/weir.mjs",
    "github/fixtures/checks.dry.json",
    "github/fixtures/issue.example.json",
    "github/fixtures/merge.dry.json",
    "github/fixtures/pr.dry.json",
    "gitlab/extension.yml",
    "gitlab/gitlab.mjs",
    "gitlab/main.mjs",
    "gitlab/weir.d.mts",
    "gitlab/weir.mjs",
    "gitlab/fixtures/checks.dry.json",
    "gitlab/fixtures/checks.failed.json",
    "gitlab/fixtures/issue.example.json",
    "gitlab/fixtures/issue.refused.json",
    "gitlab/fixtures/merge.dry.json",
    "gitlab/fixtures/merge.example.json",
    "gitlab/fixtures/merge.held.json",
    "gitlab/fixtures/pr.dry.json",
    "gitlab/fixtures/pr.example.json",
    "jira-ticket/extension.yml",
    "jira-ticket/main.mjs",
    "jira-ticket/weir.d.mts",
    "jira-ticket/weir.mjs",
    "jira-ticket/fixtures/ticket.example.json",
    "http-notify/extension.yml",
    "http-notify/main.mjs",
    "http-notify/weir.d.mts",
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
        self.write_guide()?;
        if self.ws.pipelines().is_empty() {
            self.ready_pipelines(start)?
        }
        self.overview()
    }

    /// What an agent needs to know that is asked, in this folder, to make a pipeline or another agent. Claude Code and
    /// Codex read these files on their own. Somebody who has made them their own keeps them.
    pub(crate) fn write_guide(&self) -> Result<()> {
        let language = self.ws.settings()?.language;
        let (guide, format) = if language == "en" {
            (include_str!("../../../../templates/en/guide.md"), include_str!("../../../../docs/yaml.md"))
        } else {
            (include_str!("../../../../templates/ko/guide.md"), include_str!("../../../../docs/yaml.ko.md"))
        };
        let mut weir = std::env::current_exe().map_or("weir".into(), |p| format!("\"{}\"", p.display()));
        if std::env::var_os("HOME").is_none_or(|h| std::path::Path::new(&h).join("Weir") != self.ws.home) {
            weir += &format!(" --home \"{}\"", self.ws.home.display())
        }
        // The first line knows what was written below it, so a file that somebody has changed is left alone.
        let (mark, rest) = guide.split_once('\n').unwrap_or((guide, ""));
        let sum = |t: &str| Sha256::digest(t)[..6].iter().map(|b| format!("{b:02x}")).collect::<String>();
        for (name, body) in
            [("AGENTS.md", format!("{}{format}", rest.replace("{weir}", &weir))), ("CLAUDE.md", "@AGENTS.md\n".into())]
        {
            let at = self.ws.home.join(name);
            let ours = |t: &str| t.split_once('\n').is_some_and(|(first, below)| first.contains(&sum(below)));
            let now = std::fs::read_to_string(&at).ok();
            let text = format!("{}\n{body}", mark.replace("-->", &format!("{} -->", sum(&body))));
            if now.as_ref().is_none_or(|t| t != &text && ours(t)) {
                crate::ws::write(&at, &text)?
            }
        }
        Ok(())
    }

    /// Pipelines that work from the first day, for any repository: only the work has to be said.
    fn ready_pipelines(&self, start: &Starter) -> Result<()> {
        for id in ["development", "anthropic-process", "claude-code-team", "openai-harness"] {
            let Some((_, text)) = start.pipelines.iter().find(|x| x.0 == id) else { continue };
            self.ws.save_pipeline(id, &text.replacen("\ntriggers:", "\nrepository: any\ntriggers:", 1))?;
            self.deploy(id, None)?;
        }
        Ok(())
    }

    pub fn install_bundled(&self) -> Result<()> {
        // Nearly every start finds them all in place.
        let there = |name: &str| {
            let text = EXTENSIONS.iter().find(|(f, _)| *f == format!("{name}/extension.yml")).map_or("", |(_, t)| t);
            let version = text.lines().find_map(|l| l.strip_prefix("version: ")).unwrap_or("");
            self.ws.extension_dir(name, version).join("extension.yml").exists()
        };
        if BUNDLED.into_iter().all(there) {
            return Ok(());
        }
        // Not in the usual temporary folder: commands of agents may write there, and these run outside the sandbox.
        let tmp = self.data.join("tmp").join(uuid::Uuid::now_v7().to_string());
        for (f, t) in EXTENSIONS {
            crate::ws::write(&tmp.join(f), t)?;
        }
        for n in BUNDLED {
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
            *held = answers(starter(language))
        }
        held.clone()
    }

    /// A small shop with prepared answers, so the whole flow can be seen without a model or a cost.
    pub(super) async fn demo_start(self: &Arc<Self>, p: &P<'_>) -> Result<Value> {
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
        let (id, script, yaml) = if p.o("example") == Some("anthropic") {
            let example: Value = serde_json::from_str(start.anthropic)?;
            let yaml = as_example(start, "anthropic-process", example["name"].as_str().unwrap_or(""));
            ("demo-anthropic", example, yaml)
        } else {
            let yaml = script["pipeline"].as_str().unwrap().to_string();
            ("demo", script, yaml)
        };
        if self.ws.pipeline_text(id).is_err() {
            self.ws.save_pipeline(id, &yaml)?;
        }
        *self.demo.lock().unwrap_or_else(|e| e.into_inner()) = answers(start);
        self.deploy(id, None)?;
        self.start(&P(&json!({"pipeline": id, "request": script["request"], "title": script["title"]})))
    }
}

/// Every prepared answer. The steps of the examples have different names, so they fit into one.
fn answers(start: &Starter) -> Value {
    let mut all = serde_json::Map::new();
    for text in [start.demo, start.anthropic] {
        let script: Value = serde_json::from_str(text).unwrap_or_default();
        all.extend(script["answers"].as_object().cloned().unwrap_or_default())
    }
    Value::Object(all)
}

/// A template as it is, only with the agents and the shop of the demo.
fn as_example(start: &Starter, template: &str, name: &str) -> String {
    let text = start.pipelines.iter().find(|(id, _)| *id == template).map_or("", |(_, t)| t);
    let mut out = vec![];
    for line in text.lines() {
        if line.starts_with("name:") {
            out.push(format!("name: {name}\nrepository: demo-shop"));
            continue;
        }
        let mut line = line.to_string();
        for (agent, _) in start.agents {
            for before in ["[", " "] {
                line = line.replace(&format!("{before}{agent}@"), &format!("{before}demo-{agent}@"))
            }
        }
        out.push(line)
    }
    out.join("\n") + "\n"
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

    #[test]
    fn every_file_of_a_bundled_extension_comes_along() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../extensions");
        let mut here = vec![];
        for name in BUNDLED {
            for folder in ["", "fixtures/"] {
                for e in std::fs::read_dir(root.join(name).join(folder)).unwrap().flatten() {
                    if e.path().is_file() {
                        here.push(format!("{name}/{folder}{}", e.file_name().to_string_lossy()))
                    }
                }
            }
        }
        let mut listed: Vec<_> = EXTENSIONS.iter().map(|(f, _)| f.to_string()).collect();
        here.sort();
        listed.sort();
        assert_eq!(here, listed);
    }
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
        let [k2, e2] = [KO.anthropic, EN.anthropic].map(|d| serde_json::from_str::<Value>(d).unwrap());
        assert_eq!(keys(&k2), keys(&e2));
        assert!(keys(&ko).iter().all(|k| !keys(&k2).contains(k)), "two examples share an answer");
        let hangul = |t: &str| t.chars().any(|c| ('가'..='힣').contains(&c));
        assert!(!hangul(EN.demo) && !hangul(EN.anthropic) && !hangul(EN.standard));
        assert!(EN.agents.iter().chain(&EN.pipelines).all(|(_, t)| !hangul(t)));
    }
}

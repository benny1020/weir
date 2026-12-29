//! Repositories and the rule documents.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use anyhow::{Context as _, Result, bail};
use serde_json::{Value, json};

use super::P;
use crate::engine::Core;
use crate::git;
use crate::model::*;
use crate::sandbox::expand;

impl Core {
    pub(super) fn list_repositories(&self) -> Value {
        let repositories = self.ws.repositories().into_iter().map(|id| {
            let r = self.ws.repository(&id);
            let gh = r.as_ref().ok().and_then(|r| git::github(&expand(&r.path)));
            json!({
                "id": id,
                "repository": r.as_ref().ok(),
                "error": r.err().map(|e| e.to_string()),
                "github": gh,
            })
        });
        repositories.collect()
    }

    pub(super) fn repository_view(&self, id: &str) -> Result<Value> {
        Ok(json!({"id": id, "text": self.ws.repository_text(id)?, "repository": self.ws.repository(id)?}))
    }

    /// Saves a repository once its base branch and protected paths make sense.
    pub(super) fn save_repository(&self, p: &P) -> Result<Value> {
        let (id, r) = (p.s("id")?, serde_json::from_value::<Repository>(p.0["repository"].clone())?);
        let d = expand(&r.path);
        if !git::is_branch(&r.base) {
            bail!("`{}` is not a name for a branch", r.base)
        }
        git::base(&d, &r.base)?;
        git::globs(&r.protected)?;
        self.ws.save_repository(id, &serde_saphyr::to_string(&r)?)?;
        Ok(json!({"id": id}))
    }

    pub(super) fn list_rules(&self) -> Value {
        self.ws.docs().into_iter().map(|f| json!({"file": f, "text": self.ws.doc(&f)})).collect()
    }
}

/// A repository as found on disk, with commands guessed from its files.
pub(super) fn inspect(path: &str) -> Result<Value> {
    let dir = expand(path);
    let top = git::git(&dir, &["rev-parse", "--show-toplevel"]).context("this folder is not a Git repository")?;
    let top = PathBuf::from(top);
    let base = base_branch(&top);
    let has = |f: &str| top.join(f).exists();
    let commands = guess_commands(&top);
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
    let context: Vec<Value> = docs.iter().map(|f| json!({"file": f})).collect();
    let github = git::github(&top);
    Ok(json!({
        "id": id,
        "github": github,
        "repository": {
            "name": name,
            "path": top,
            "base": base,
            "commands": commands,
            "protected": protected,
            "context": context,
        },
    }))
}

/// What the remote calls the main branch, or else the usual names, or else the current branch.
fn base_branch(top: &Path) -> String {
    git::git(top, &["symbolic-ref", "--short", "refs/remotes/origin/HEAD"])
        .ok()
        .map(|b| b.trim_start_matches("origin/").to_string())
        .or_else(|| {
            ["main", "master", "develop"]
                .into_iter()
                .find(|b| git::git(top, &["rev-parse", "--verify", "--quiet", &format!("refs/heads/{b}")]).is_ok())
                .map(String::from)
        })
        .or_else(|| git::git(top, &["branch", "--show-current"]).ok())
        .unwrap_or_else(|| "main".into())
}

/// The install, test, lint and build commands. The first guess for each one wins.
fn guess_commands(top: &Path) -> BTreeMap<String, String> {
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
    commands
}

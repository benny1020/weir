//! Agent steps, and the harness that decides when an agent is done.

use std::collections::BTreeMap;
use std::pin::Pin;
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context as _, Result, bail};
use rusqlite::params;
use serde_json::{Value, json};
use tokio_util::sync::CancellationToken;

use crate::access::{self, Access};
use crate::check::mcp_secrets;
use crate::engine::{Core, Line, Outcome, State};
use crate::expr::{self, text};
use crate::git;
use crate::guides;
use crate::model::*;
use crate::proc::{End, Redact};
use crate::prompt::{self, Part};
use crate::runner::{self, AgentJob, Note, Trouble};
use crate::sandbox::leaked;
use crate::store::now;
use crate::work::{self, Work, inner};
use crate::ws::{Along, Snapshot};

/// One step of one run, with everything it needs.
#[derive(Clone, Copy)]
pub(crate) struct Scene<'a> {
    pub run: &'a Value,
    pub snap: &'a Snapshot,
    pub st: &'a State,
    pub step: &'a Step,
    pub ctx: &'a Value,
    pub sr: i64,
    pub token: &'a CancellationToken,
}

/// A repository that says something to the agents of a run.
struct Source<'a> {
    /// What its paths begin with.
    front: String,
    repo: &'a Repository,
    /// The commit that its rules are read from.
    base: Option<&'a str>,
}

/// One question to a model.
pub(crate) struct Ask<'a> {
    /// Which prepared answer the demo gives.
    pub key: &'a str,
    /// How many answers it has given before.
    pub turn: i64,
    pub schema: Value,
    pub write: bool,
    /// Somebody is watching the answer appear.
    pub live: bool,
    pub limits: Option<&'a Limits>,
    pub system: &'a str,
    pub say: &'a str,
    pub resume: Option<String>,
    /// The work this belongs to and is paid from.
    pub ar: i64,
}

async fn join_all<'a, T>(futs: Vec<Pin<Box<dyn Future<Output = T> + Send + 'a>>>) -> Vec<T> {
    let mut futs: Vec<_> = futs.into_iter().map(|f| (Some(f), None)).collect();
    std::future::poll_fn(move |cx| {
        let mut waiting = false;
        for (f, out) in &mut futs {
            if let Some(x) = f {
                match x.as_mut().poll(cx) {
                    std::task::Poll::Ready(v) => {
                        *out = Some(v);
                        *f = None
                    }
                    std::task::Poll::Pending => waiting = true,
                }
            }
        }
        if waiting {
            std::task::Poll::Pending
        } else {
            std::task::Poll::Ready(futs.iter_mut().filter_map(|x| x.1.take()).collect())
        }
    })
    .await
}

/// Files whose job is to catch mistakes. Removing one is how a check gets weaker.
pub fn is_test(path: &str) -> bool {
    let p = path.to_lowercase();
    let name = p.rsplit('/').next().unwrap_or(&p);
    p.split('/').any(|d| matches!(d, "test" | "tests" | "__tests__" | "spec" | "specs" | "e2e"))
        || [".test.", ".spec.", "_test.", "_spec."].iter().any(|m| name.contains(m))
        || name.starts_with("test_")
        || name.ends_with("test.java")
        || name.ends_with("tests.java")
        || name.ends_with("test.kt")
}
/// The name of a file in small letters, and the folders above it. Some tools read `Makefile`, `makefile` and others.
fn named(path: &str) -> (String, Vec<String>) {
    let mut parts: Vec<String> = path.to_lowercase().split('/').map(String::from).collect();
    (parts.pop().unwrap_or_default(), parts)
}
/// Files that say which code of others comes in, and how it is built. A line in them can bring in a whole program.
pub fn brings_in(path: &str) -> bool {
    const NAMES: [&str; 47] = [
        "package-lock.json",
        "npm-shrinkwrap.json",
        "yarn.lock",
        "pnpm-lock.yaml",
        "pnpm-workspace.yaml",
        "bun.lock",
        "bun.lockb",
        ".npmrc",
        ".yarnrc.yml",
        "deno.json",
        "deno.jsonc",
        "deno.lock",
        "cargo.lock",
        "build.rs",
        "rust-toolchain",
        "rust-toolchain.toml",
        "go.mod",
        "go.sum",
        "uv.lock",
        "poetry.lock",
        "setup.py",
        "pipfile",
        "pipfile.lock",
        "gemfile",
        "gemfile.lock",
        "gradle.properties",
        "gradle.lockfile",
        "gradle-wrapper.properties",
        "gradlew",
        "gradlew.bat",
        "libs.versions.toml",
        "mvnw",
        "mvnw.cmd",
        "package.swift",
        "package.resolved",
        "podfile",
        "podfile.lock",
        "composer.json",
        "composer.lock",
        "pubspec.yaml",
        "pubspec.lock",
        "mix.exs",
        "mix.lock",
        "directory.packages.props",
        "directory.build.props",
        "packages.lock.json",
        "cmakelists.txt",
    ];
    let (name, above) = named(path);
    NAMES.contains(&name.as_str())
        || ["dockerfile", "containerfile", "docker-compose", "compose."].iter().any(|m| name.starts_with(m))
        || (name.starts_with("requirements") && name.ends_with(".txt"))
        || [".csproj", ".gemspec", ".gradle", ".gradle.kts", ".sbt", ".cmake"].iter().any(|end| name.ends_with(end))
        || above.iter().any(|d| ["buildsrc", ".mvn"].contains(&d.as_str()))
}
/// Files that decide what the checks do.
pub fn steers_checks(path: &str) -> bool {
    const NAMES: [&str; 22] = [
        "package.json",
        "makefile",
        "gnumakefile",
        "justfile",
        "taskfile.yml",
        "taskfile.yaml",
        "rakefile",
        "jenkinsfile",
        "azure-pipelines.yml",
        "bitbucket-pipelines.yml",
        "pytest.ini",
        "conftest.py",
        "noxfile.py",
        "pyproject.toml",
        "tox.ini",
        "setup.cfg",
        "build.gradle",
        "build.gradle.kts",
        "pom.xml",
        "cargo.toml",
        "tsconfig.json",
        ".pre-commit-config.yaml",
    ];
    let (name, above) = named(path);
    NAMES.contains(&name.as_str())
        // `vite.config.ts`, `jest.config.js`, `eslint.config.mjs`: code that runs before any test does.
        || name.contains(".config.")
        || name.starts_with(".eslintrc")
        || name.ends_with(".mk")
        || above.iter().any(|d| [".circleci", ".github", ".husky", ".cargo"].contains(&d.as_str()))
}

impl Core {
    pub(crate) async fn agents_step(self: &Arc<Self>, s: &Scene<'_>) -> Result<Outcome> {
        let Scene { run, snap, step, sr, .. } = *s;
        if let Some(m) = self.over_budget(run["id"].as_i64().unwrap(), snap)? {
            return Ok(Outcome::Limit(m));
        }
        let mut got: Vec<(String, Result<Value, Trouble>)> = vec![];
        if step.run == Some(RunMode::Sequence) || step.agents.len() == 1 {
            let mut before = vec![];
            for a in &step.agents {
                let r = self.one_agent(s, a, &before).await?;
                if let Ok(v) = &r {
                    before.push((snap.agents[&a.uses].name.clone(), v.clone()))
                }
                let stop = r.is_err();
                got.push((a.uses.clone(), r));
                if stop {
                    break;
                }
            }
        } else {
            let all = join_all(
                step.agents
                    .iter()
                    .map(|a| {
                        Box::pin(async move { (a.uses.clone(), self.one_agent(s, a, &[]).await) })
                            as Pin<Box<dyn Future<Output = _> + Send>>
                    })
                    .collect(),
            )
            .await;
            for (u, r) in all {
                got.push((u, r?))
            }
        }
        let mut ok: Vec<(String, Value)> = vec![];
        for (u, r) in got {
            let name = snap.agents[&u].name.clone();
            match r {
                Ok(v) => ok.push((name, v)),
                Err(Trouble::Cancelled) => return Ok(Outcome::Cancelled),
                Err(Trouble::Budget) => return Ok(Outcome::Limit("the cost limit of this step was reached".into())),
                Err(t) if t.needs_person() => {
                    let mut fix = self.reach(&snap.agents[&u])?;
                    fix["message"] = format!("{name}: {t}").into();
                    fix["need"] = t.code().into();
                    fix["agent"] = name.into();
                    return Ok(Outcome::Fix(fix));
                }
                Err(t) => return Ok(Outcome::Failed(format!("{name}: {t}"))),
            }
        }
        let mut art = if ok.len() == 1 { ok[0].1.clone() } else { combine(step, &ok) };
        if step.writes_code() {
            let work = Work::there(run, snap).context("a code step needs a repository")?;
            // What really changed, not what the agent says it changed.
            let said = art["files"].as_array().cloned().unwrap_or_default();
            let changed = work.changed(&self.start_sha(sr)?)?;
            let files = changed.iter().map(|c| {
                let why = said.iter().find(|f| f["path"] == c.path.as_str()).map_or(String::new(), |f| text(&f["why"]));
                json!({"path": c.path, "change": c.kind, "added": c.added, "removed": c.removed, "why": why})
            });
            art["files"] = files.collect();
        }
        let asked: Vec<Value> =
            ok.iter().flat_map(|(_, v)| v["questions"].as_array().cloned().unwrap_or_default()).collect();
        let times = self
            .db
            .row(
                "SELECT count(*) AS n FROM step_runs WHERE run_id = ?1 AND step = ?2 AND status = 'asked'",
                params![run["id"].as_i64(), step.id],
            )?
            .map_or(0, |r| r["n"].as_i64().unwrap_or(0));
        if !asked.is_empty() && times < 3 {
            return Ok(Outcome::Ask { questions: Value::Array(asked), artifact: art });
        }

        let votes: Vec<&(String, Value)> =
            ok.iter().filter(|(_, v)| v["verdict"] == "pass" || v["verdict"] == "fail").collect();
        let against: Vec<_> = votes.iter().filter(|(_, v)| v["verdict"] == "fail").collect();
        let failed = match step.pass {
            Some(Pass::Any) => !votes.is_empty() && against.len() == votes.len(),
            _ => !against.is_empty(),
        };
        let message = failed.then(|| {
            against
                .iter()
                .map(|(n, v)| {
                    let f: Vec<String> = v["findings"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .map(|f| format!("- {}", prompt::finding(f)))
                        .collect();
                    format!("**{n}**: {}\n{}", text(&v["conclusion"]), f.join("\n"))
                })
                .collect::<Vec<_>>()
                .join("\n\n")
        });
        Ok(Outcome::Done {
            output: json!({"verdict": if failed { "fail" } else if votes.is_empty() { "none" } else { "pass" }}),
            artifact: Some(art),
            failed: message,
        })
    }

    pub(crate) fn start_sha(&self, sr: i64) -> Result<String> {
        Ok(self
            .db
            .row("SELECT start_sha FROM step_runs WHERE id = ?1", [sr])?
            .and_then(|s| s["start_sha"].as_str().map(str::to_string))
            .unwrap_or_default())
    }

    pub(crate) fn over_budget(&self, run: i64, snap: &Snapshot) -> Result<Option<String>> {
        let Some(max) = snap.pipeline.limits.as_ref().and_then(|l| l.cost_usd) else { return Ok(None) };
        let r = self
            .db
            .row(
                "SELECT cost_usd + coalesce((SELECT sum(cost_usd) FROM messages WHERE run_id = ?1), 0) AS cost_usd, \
                 extra_usd FROM runs WHERE id = ?1",
                [run],
            )?
            .context("run")?;
        let (used, max) = (r["cost_usd"].as_f64().unwrap_or(0.0), max + r["extra_usd"].as_f64().unwrap_or(0.0));
        Ok((used >= max).then(|| format!("this run has used ${used:.2} of ${max:.2}")))
    }

    /// The agent as this step uses it, with the step's own additions.
    pub fn placed(&self, snap: &Snapshot, u: &AgentUse) -> Result<Agent> {
        let mut a = snap
            .agents
            .get(&u.uses)
            .with_context(|| format!("agent `{}` is missing from the deployed version", u.uses))?
            .clone();
        if let Some(e) = &u.add.effort {
            a.effort = Some(e.clone())
        }
        a.tools.extend(u.add.tools.clone());
        a.context.extend(u.add.context.clone());
        a.harness = a.harness.stricter(&u.add.harness);
        Ok(a)
    }

    /// Everything said to the agent before the task itself, layer by layer.
    pub async fn layers(
        &self,
        snap: &Snapshot,
        step: &Step,
        u: &AgentUse,
        agent: &Agent,
        base: Option<&str>,
    ) -> Result<Vec<Part>> {
        let mut parts = vec![Part::new("rules", "Weir", prompt::rules(&agent.name, &snap.settings.language, step))];
        let repos: Vec<Source> = work::repositories(snap)
            .map(|(front, repo)| Source { base: base.and_then(|b| work::commit(b, &front)), front, repo })
            .collect();
        let mut add = |layer, name: &str, t: &str| {
            if !t.trim().is_empty() {
                parts.push(Part::new(layer, name, t))
            }
        };
        add("team", "Team rules", &snap.settings.instructions);
        if let (Some(own), false) = (&snap.repository, snap.along.is_empty()) {
            let named = |a: &'_ Along| (a.repository.name.clone(), a.folder.clone(), a.repository.base.clone());
            let others: Vec<_> = snap.along.iter().map(named).collect();
            let others: Vec<_> = others.iter().map(|(n, f, b)| (n.as_str(), f.as_str(), b.as_str())).collect();
            add("repository", "The repositories of this work", &prompt::several(&own.name, &others))
        }
        let mut heard = vec![];
        for Source { front, repo: r, base } in &repos {
            if let Some(b) = base {
                let guides = guides::of(&crate::sandbox::expand(&r.path), b);
                for (file, text) in &guides.read {
                    add("repository", &format!("{front}{file}"), text)
                }
                if !guides.below.is_empty() {
                    let below: Vec<String> = guides.below.iter().map(|f| format!("{front}{f}")).collect();
                    add("repository", "Rules of folders", &guides::of_folders(&below))
                }
                heard.extend(guides.read.into_iter().map(|(f, _)| format!("{front}{f}")));
            }
            add("repository", &r.name, &r.instructions)
        }
        add("pipeline", &snap.pipeline.name, &snap.pipeline.instructions);
        add("agent", &agent.name, &agent.instructions);
        add("step", step.title(), &step.instructions);
        add("step", step.title(), &u.add.instructions);
        let own = agent.context.len() - u.add.context.len();
        // Files of the others are those of the repository that the work is about.
        let first = repos.first();
        let mut lists: Vec<(&'static str, &[Context], Option<&Source>)> = vec![("team", &snap.settings.context, first)];
        lists.extend(repos.iter().map(|x| ("repository", &x.repo.context[..], Some(x))));
        lists.extend([
            ("pipeline", &snap.pipeline.context[..], first),
            ("agent", &agent.context[..own], first),
            ("step", &agent.context[own..], first),
        ]);
        for (layer, list, of) in lists {
            let front = of.map_or("", |x| x.front.as_str());
            let known = |c: &&Context| c.file.as_ref().is_some_and(|f| heard.contains(&format!("{front}{f}")));
            for c in list.iter().filter(|c| layer != "repository" || !known(c)) {
                // From the base commit: the branch being worked on cannot rewrite its own rules.
                let written = |f: &str| {
                    let x = of?;
                    git::show(&crate::sandbox::expand(&x.repo.path), x.base?, f)
                };
                let body = match (&c.text, &c.file, &c.url) {
                    (Some(t), ..) => t.clone(),
                    (_, Some(f), _) => match snap.docs.get(f).cloned().or_else(|| written(f)) {
                        Some(t) => t,
                        None => bail!(
                            "context file `{f}` is in neither the settings folder nor the repository's base branch"
                        ),
                    },
                    (.., Some(url)) => prompt::material(url, &fetch(url).await?),
                    _ => continue,
                };
                let name = if c.file.is_some() { format!("{front}{}", c.label()) } else { c.label() };
                parts.push(Part::new(layer, name, prompt::cut(&body, 60_000)));
            }
        }
        Ok(parts)
    }

    fn task(&self, s: &Scene, name: &str, prior: &[(String, Value)]) -> Result<String> {
        let id = s.run["id"].as_i64().unwrap();
        let mut out = format!(
            "# Task: {}\n\nHand in the result of this step for the request below.\n\n# Request: {}\n\n",
            s.step.title(),
            text(&s.run["title"])
        );
        let request = text(&s.run["inputs"]["request"]);
        out += &if s.run["source"] == "manual" { request } else { prompt::material("request", &request) };
        let extra: serde_json::Map<String, Value> = s.run["inputs"]
            .as_object()
            .into_iter()
            .flatten()
            .filter(|(k, v)| *k != "request" && !v.is_null() && *v != "")
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect();
        if !extra.is_empty() {
            out += &format!("\n\n{}", prompt::material("inputs", &serde_json::to_string_pretty(&extra)?))
        }
        if !s.st.choices.is_empty() {
            out += "\n\n# Decided by people. Follow these. Where two differ, the later one counts.\n";
            for c in &s.st.choices {
                out += &format!("\n- {} → **{}** {}", text(&c["question"]), text(&c["label"]), text(&c["note"]))
            }
        }
        if s.step.input.is_empty() {
            let arts = self.artifacts(id)?;
            let earlier: Vec<&Value> = arts.iter().filter(|a| a["step"] != s.step.id.as_str()).collect();
            if !earlier.is_empty() {
                out += "\n\n# Results so far\n";
                for a in earlier {
                    let t = s.snap.pipeline.steps.iter().find(|x| a["step"] == x.id.as_str()).map_or("", |x| x.title());
                    out += &format!("\n{}\n", prompt::artifact(t, &a["data"]))
                }
            }
        } else {
            out += "\n\n# Input\n";
            for i in &s.step.input {
                let v = expr::fill(i, s.ctx)?;
                out += &format!(
                    "\n{}\n",
                    if v["body"].is_string() { prompt::artifact("", &v) } else { prompt::material("input", &text(&v)) }
                )
            }
        }
        for (n, v) in prior {
            out += &format!("\n\n# Result of {n} in this step\n\n{}", prompt::artifact(n, v))
        }
        if let (Some(work), Some(b)) = (Work::there(s.run, s.snap), work::base(s.run)) {
            let look = work.look()?;
            let c = look.changed(b)?;
            if !c.is_empty() {
                out += &format!("\n\n# Code changed so far, against {}\n", &b[..b.len().min(10)]);
                for f in c.iter().take(300) {
                    out += &format!("\n- {} ({}, +{} -{})", f.path, f.kind, f.added, f.removed)
                }
                let diffs: Vec<_> = look.diffs(b)?.into_iter().filter(|(_, d)| !d.is_empty()).collect();
                for (front, diff) in &diffs {
                    if work.several() {
                        let place = if front.is_empty() { "." } else { front.trim_end_matches('/') };
                        out += &format!("\n\n## In `{place}`")
                    }
                    out += &format!("\n\n```diff\n{}\n```", prompt::cut(diff, 120_000 / diffs.len()));
                }
            }
        }
        let mine = self.db.row(
            "SELECT a.id, a.result FROM agent_runs a JOIN step_runs s ON s.id = a.step_run_id WHERE a.run_id = ?1 \
             AND a.step = ?2 AND a.agent = ?3 AND a.result IS NOT NULL ORDER BY a.id DESC LIMIT 1",
            params![id, s.step.id, name],
        )?;
        if let Some(f) = s.st.feedback.get(&s.step.id).filter(|f| !f.is_empty()) {
            if let Some(m) = mine {
                out += &format!("\n\n# What you handed in before\n\n{}", prompt::artifact("", &m["result"]))
            }
            out += "\n\n# This has to change. Hand in the full result again.\n";
            for x in f {
                out += &format!("\n{x}\n")
            }
        } else if let Some(m) =
            mine.filter(|m| m["result"]["verdict"] == "fail" && m["id"].as_i64().unwrap_or(0) > s.st.anew)
        {
            // Or every round of a review would begin from nothing and find something else.
            out += &format!("\n\n{}\n\n{}", prompt::SENT_BACK, prompt::artifact("", &m["result"]))
        }
        Ok(out)
    }

    async fn one_agent(
        self: &Arc<Self>,
        s: &Scene<'_>,
        u: &AgentUse,
        prior: &[(String, Value)],
    ) -> Result<Result<Value, Trouble>> {
        let (id, agent) = (s.run["id"].as_i64().unwrap(), self.placed(s.snap, u)?);
        let _seat = tokio::select! {
            x = self.seat() => x?,
            _ = s.token.cancelled() => return Ok(Err(Trouble::Cancelled)),
        };
        let system = prompt::system(&self.layers(s.snap, s.step, u, &agent, work::base(s.run)).await?);
        let mut task = self.task(s, &u.uses, prior)?;
        let source = agent.name.clone();
        let work = Work::there(s.run, s.snap);
        for written in &agent.harness.before {
            for place in self.places(work.as_ref(), s.ctx, written) {
                let cmd = &place.fill(written)?;
                if cmd.trim().is_empty() {
                    continue;
                }
                let line = Line { part: place.part, ..Line::new(cmd, &source) };
                let (end, tail) = self.command(s.run, s.snap, line, s.sr, s.token).await?;
                if end == End::Cancelled {
                    return Ok(Err(Trouble::Cancelled));
                }
                task += &format!(
                    "\n\n# Output of `{cmd}`{} ({})\n\n```\n{tail}\n```",
                    place.named(),
                    if end == End::Exit(0) { "worked" } else { "failed" }
                );
            }
        }
        let ar = self.db.tx(|t| {
            t.execute(
                "INSERT INTO agent_runs(step_run_id, run_id, step, agent, status, model, prompt, system, started_at) \
                 VALUES(?1, ?2, ?3, ?4, 'running', ?5, ?6, ?7, ?8)",
                params![s.sr, id, s.step.id, u.uses, agent.model, task, system, now()],
            )?;
            Ok(t.last_insert_rowid())
        })?;
        self.say(json!({"type": "run", "run": id}));
        let out = self.rounds(s, u, &agent, ar, system, task).await;
        let (status, err) = match &out {
            Ok(Ok(_)) => ("done", None),
            Ok(Err(Trouble::Cancelled)) => ("cancelled", None),
            Ok(Err(t)) => ("failed", Some(t.to_string())),
            Err(e) => ("failed", Some(format!("{e:#}"))),
        };
        self.db.exec(
            "UPDATE agent_runs SET status = ?2, error = ?3, ended_at = ?4 WHERE id = ?1",
            params![ar, status, err, now()],
        )?;
        out
    }

    /// Let the agent work, check it, hand back what is wrong, and repeat up to the limit.
    async fn rounds(
        self: &Arc<Self>,
        s: &Scene<'_>,
        u: &AgentUse,
        agent: &Agent,
        ar: i64,
        system: String,
        task: String,
    ) -> Result<Result<Value, Trouble>> {
        let id = s.run["id"].as_i64().unwrap();
        let most = agent.harness.max_rounds.unwrap_or(2);
        let work = Work::there(s.run, s.snap);
        let start = work.as_ref().map(Work::head).transpose()?;
        // Doing a step again on top of what is there goes on in the agent's own conversation.
        let going = s.st.resume.get(&s.step.id).and_then(|m| m.get(&u.uses)).cloned();
        let (mut say, mut resume, mut done_rounds) = (task.clone(), going, vec![]);
        let mut round = 0;
        let source = agent.name.clone();
        let mut on = |n: Note| {
            let (kind, line) = match n {
                Note::Say(t) => ("say", t),
                Note::Tool { text, .. } => ("tool", text),
                Note::Log(t) => ("log", t),
                Note::Result { ok: false, text, .. } => ("log", prompt::cut(&text, 400)),
                Note::Session(name) => {
                    // Known from the start, so that people can also talk to an agent that did not finish.
                    let _ = self.db.exec("UPDATE agent_runs SET session = ?2 WHERE id = ?1", params![ar, name]);
                    return;
                }
                Note::Result { .. } | Note::Think(_) | Note::Draft(_) => return,
            };
            self.note(id, s.sr, &format!("{source}\u{1f}{kind}"), line)
        };
        loop {
            let turn = self
                .db
                .row(
                    "SELECT coalesce(sum(coalesce(json_array_length(rounds), 0)), 0) AS n FROM agent_runs \
                     WHERE run_id = ?1 AND step = ?2 AND agent = ?3",
                    params![id, s.step.id, u.uses],
                )?
                .map_or(0, |r| r["n"].as_i64().unwrap_or(0));
            let ask = Ask {
                key: &s.step.id,
                turn,
                schema: runner::schema(),
                write: s.step.writes_code(),
                live: false,
                limits: s.step.limits.as_ref().or(agent.limits.as_ref()),
                system: &system,
                say: &say,
                resume: resume.clone(),
                ar,
            };
            let d = match self.ask(s, agent, u, ask, &mut on).await? {
                Ok(d) => d,
                Err(Trouble::SessionGone | Trouble::TooLong(_)) if resume.is_some() => {
                    resume = None;
                    if say != task {
                        say = format!("{task}\n\n{say}")
                    }
                    continue;
                }
                Err(t) => return Ok(Err(t)),
            };
            let result = tidy(d.result);
            let checks = self.verify(s, u, agent, start.as_deref(), &result).await?;
            if s.token.is_cancelled() {
                return Ok(Err(Trouble::Cancelled));
            }
            let wrong: Vec<&Value> = checks.iter().filter(|c| c["ok"] != true).collect();
            done_rounds.push(json!({"round": round + 1, "checks": checks}));
            self.db.exec(
                "UPDATE agent_runs SET rounds = ?2, session = ?3, result = ?4 WHERE id = ?1",
                params![ar, Value::Array(done_rounds.clone()).to_string(), d.session, result.to_string()],
            )?;
            self.say(json!({"type": "run", "run": id}));
            if wrong.is_empty() {
                if let (Some(work), true) = (&work, s.step.writes_code()) {
                    work.commit_all(&format!(
                        "{}\n\nWeir run {id}, step {}, {}",
                        Some(text(&result["title"])).filter(|t| !t.is_empty()).unwrap_or(s.step.title().into()),
                        s.step.id,
                        u.uses
                    ))?;
                }
                return Ok(Ok(result));
            }
            let list = wrong
                .iter()
                .map(|c| format!("- {}\n{}", text(&c["name"]), text(&c["detail"])))
                .collect::<Vec<_>>()
                .join("\n");
            if round >= most {
                return Ok(Err(Trouble::Other(format!(
                    "did not get through its harness in {} tries:\n{list}",
                    round + 1
                ))));
            }
            round += 1;
            say = format!(
                "# Not finished yet\n\nThe platform checked your work and these did not hold:\n\n{list}\n\n\
                 Fix them, then hand in the full result again."
            );
            resume = d.session;
        }
    }

    /// One call to the model, with its notes, cost and secrets taken care of.
    pub(crate) async fn ask(
        self: &Arc<Self>,
        s: &Scene<'_>,
        agent: &Agent,
        u: &AgentUse,
        q: Ask<'_>,
        on: &mut (dyn FnMut(Note) + Send),
    ) -> Result<Result<runner::Done, Trouble>> {
        let id = s.run["id"].as_i64().unwrap();
        // As it is set now and not as it was when the run began, so that a person who puts it right can go on.
        let access = match access::of(agent, &self.ws.settings()?, self.secrets.as_ref()) {
            Ok(a) => a,
            Err(why) => return Ok(Err(Trouble::SignIn(why))),
        };
        if let Some(m) = self.month_over(access.as_ref())? {
            return Ok(Err(Trouble::Quota(m)));
        }
        if let Some(why) = agent.mcp.iter().flat_map(|(name, m)| mcp_secrets(name, m)).next() {
            return Ok(Err(Trouble::Other(why)));
        }
        let mut secrets: BTreeMap<String, String> = agent
            .mcp
            .values()
            .flat_map(|m| m.secrets.values())
            .filter_map(|n| self.secrets.get(n).map(|v| (n.clone(), v)))
            .collect();
        let ext = match agent.runner.split_once('/') {
            Some((x, _)) => Some(self.ws.extension(x, s.snap.ext.get(x).map_or("dev", |v| v))?),
            None => None,
        };
        let mut settings = Obj::new();
        if let Some(x) = &ext {
            secrets.extend(self.ext_secrets(&x.manifest, &Obj::new(), &BTreeMap::new()));
            settings = match self.ws.values(&x.manifest) {
                Ok(s) => s,
                Err(why) => return Ok(Err(Trouble::Other(why.to_string()))),
            }
        }
        let hide = Redact::new(secrets.values().cloned().chain(access.endpoint().map(|e| e.key.into())));
        let walls = self.walls(s.run, s.snap, None);
        let minutes = q.limits.and_then(|l| l.minutes).unwrap_or(60.0);
        let mut heard = |n: Note| on(n.map(|t| hide.text(t)));
        let demo = if agent.runner == "demo" { self.demo_answers(&s.snap.settings.language) } else { Value::Null };
        // The answer of this agent, of this step, or the one for every conversation without its own.
        let named = format!("{}/{}", q.key, at(&u.uses).0);
        let keys = [named.as_str(), q.key, if q.live { "talk" } else { q.key }];
        let demo_key = format!("{}#{}", keys.into_iter().find(|k| demo[*k].is_array()).unwrap_or(q.key), q.turn);
        let going = q.resume.clone();
        let mut out = runner::run(
            AgentJob {
                agent,
                system: q.system.into(),
                prompt: q.say.into(),
                schema: q.schema,
                write: q.write,
                live: q.live,
                resume: q.resume,
                walls: &walls,
                access: access.as_ref(),
                secrets,
                settings,
                limit: Duration::from_secs_f64((minutes * 60.0).clamp(5.0, 86_400.0)),
                budget: q.limits.and_then(|l| l.cost_usd),
                cancel: s.token,
                track: Some(self.track(s.sr)),
                tmp: self.data.join("tmp"),
                on: &mut heard,
            },
            ext.as_ref(),
            &demo,
            &demo_key,
        )
        .await;
        if let Some(usd) = out.as_ref().ok().and_then(|d| d.cost_usd).filter(|usd| *usd > 0.0) {
            self.db.exec(
                "INSERT INTO spent(at, access, run_id, usd) VALUES(?1, ?2, ?3, ?4)",
                params![now(), access.id(), id, usd],
            )?;
        }
        if let Ok(d) = &mut out
            && d.all_turns
        {
            // Codex counts from the beginning of the conversation. What was counted before is taken off.
            let all = d.tokens as i64;
            let known = self.db.row(
                "SELECT max(session_tokens) AS n FROM agent_runs WHERE run_id = ?1 AND session = ?2",
                params![id, going],
            )?;
            let known = known.and_then(|r| r["n"].as_i64()).filter(|n| *n <= all).unwrap_or(0);
            d.tokens = (all - known) as u64;
            self.db.exec("UPDATE agent_runs SET session_tokens = ?2 WHERE id = ?1", params![q.ar, all])?;
        }
        // A conversation is counted on its own, so that asking about a run does not change how the run went.
        if let (Ok(d), false) = (&out, q.live) {
            let (cost, tokens) = (d.cost_usd.unwrap_or(0.0), d.tokens as i64);
            self.db.tx(|t| {
                t.execute(
                    "UPDATE runs SET cost_usd = cost_usd + ?2, tokens = tokens + ?3 WHERE id = ?1",
                    params![id, cost, tokens],
                )?;
                t.execute(
                    "UPDATE step_runs SET cost_usd = cost_usd + ?2, tokens = tokens + ?3 WHERE id = ?1",
                    params![s.sr, cost, tokens],
                )?;
                t.execute(
                    "UPDATE agent_runs SET cost_usd = coalesce(cost_usd, 0) + ?2, tokens = tokens + ?3 WHERE id = ?1",
                    params![q.ar, cost, tokens],
                )
                .map_err(Into::into)
            })?;
        }
        Ok(match out {
            Ok(d) => Ok(runner::Done { result: hide.value(&d.result), ..d }),
            Err(t) => Err(t.map(|words| hide.text(words))),
        })
    }

    /// What the window needs to say how an agent gets to its model, and what helps when it cannot.
    pub(crate) fn reach(&self, a: &Agent) -> Result<Value> {
        Ok(json!({
            "runner": a.runner,
            "model": a.model,
            "connection": access::name(a, &self.ws.settings()?),
            "fixes": runner::tools::fixes(&a.runner),
        }))
    }

    /// The limit for a month, over all runs and conversations.
    fn month_over(&self, a: &dyn Access) -> Result<Option<String>> {
        let Some(max) = a.monthly_usd() else { return Ok(None) };
        let from = chrono::Utc::now().format("%Y-%m-01").to_string();
        let used = self.db.row(
            "SELECT coalesce(sum(usd), 0.0) AS usd FROM spent WHERE access = ?1 AND at >= ?2",
            params![a.id(), from],
        )?;
        let used = used.and_then(|r| r["usd"].as_f64()).unwrap_or(0.0);
        Ok((used >= max).then(|| format!("connection {} has used ${used:.2} of its ${max:.2} for this month", a.id())))
    }

    /// The harness: rules first, then the commands. The core runs all of it itself.
    async fn verify(
        self: &Arc<Self>,
        s: &Scene<'_>,
        u: &AgentUse,
        agent: &Agent,
        start: Option<&str>,
        result: &Value,
    ) -> Result<Vec<Value>> {
        let h = &agent.harness;
        let ko = s.snap.settings.language != "en";
        let say = |k: &str, e: &str| if ko { k.to_string() } else { e.to_string() };
        let mut out: Vec<Value> = vec![];
        let mut add = |name: String, wrong: Option<String>| {
            out.push(json!({"name": name, "ok": wrong.is_none(), "detail": wrong.unwrap_or_default()}))
        };
        let work = Work::there(s.run, s.snap);
        let mut paths = vec![];
        if let (Some(sha), Some(work)) = (start, &work) {
            let look = work.look()?;
            let changed = look.changed(sha)?;
            if !s.step.writes_code() {
                // A reader that wrote something: drop it and go on.
                if !changed.is_empty() {
                    work.reset(sha)?;
                }
            } else {
                let deny = git::globs(&h.deny_paths)?;
                let allow: Vec<globset::GlobSet> = [&snap_allow(s, u), &u.add.harness.allow_paths]
                    .iter()
                    .filter(|l| !l.is_empty())
                    .map(|l| git::globs(l))
                    .collect::<Result<_>>()?;
                // They say what may be changed in a repository, whichever of them it is.
                let bad: Vec<String> = changed
                    .iter()
                    .map(|c| c.path.clone())
                    .filter(|p| deny.is_match(inner(p)) || allow.iter().any(|a| !a.is_match(inner(p))))
                    .collect();
                for p in &bad {
                    work.restore(sha, p)?;
                }
                if !h.deny_paths.is_empty() || !allow.is_empty() {
                    add(
                        say("허용된 경로만 바꿈", "Only allowed paths changed"),
                        (!bad.is_empty()).then(|| {
                            format!("These files may not be changed here. The changes were undone: {}", bad.join(", "))
                        }),
                    )
                }
                let gone: Vec<&str> = changed
                    .iter()
                    .filter(|c| c.kind == "delete" && is_test(inner(&c.path)))
                    .map(|c| c.path.as_str())
                    .collect();
                add(
                    say("테스트를 지우지 않음", "No test was removed"),
                    (!gone.is_empty())
                        .then(|| format!("Existing tests may not be deleted. Bring back: {}", gone.join(", "))),
                );
                let lines: u32 = changed.iter().map(|c| c.size()).sum();
                let odd: Vec<&str> = changed.iter().filter(|c| c.binary).map(|c| c.path.as_str()).collect();
                if let Some(m) = h.max_files {
                    add(
                        say(&format!("파일 {m}개 이하"), &format!("At most {m} files")),
                        (changed.len() > m as usize)
                            .then(|| format!("{} files changed. Make the change smaller.", changed.len())),
                    )
                }
                if let Some(m) = h.max_lines {
                    add(
                        say(&format!("{m}줄 이하"), &format!("At most {m} lines")),
                        if odd.is_empty() {
                            (lines > m).then(|| format!("{lines} lines changed. Make the change smaller."))
                        } else {
                            Some(format!("The lines of these files cannot be counted: {}", odd.join(", ")))
                        },
                    )
                }
                let mut leaks = vec![];
                for c in changed.iter().filter(|c| c.kind != "delete" && !bad.contains(&c.path)) {
                    if let Some(what) = look.new_lines(sha, &c.path).iter().find_map(|l| leaked(l)) {
                        leaks.push(format!("{}: {what}", c.path))
                    }
                }
                if !s.st.marked.is_empty() {
                    let open = work.unresolved(&s.st.marked);
                    add(
                        say("충돌이 남지 않음", "No conflict is left"),
                        (!open.is_empty())
                            .then(|| format!("Resolve the marks of the conflict in: {}", open.join(", "))),
                    )
                }
                add(
                    say("키나 토큰이 섞이지 않음", "No key or token in the change"),
                    (!leaks.is_empty()).then(|| format!("Remove these from the change: {}", leaks.join(", "))),
                );
                paths = changed.into_iter().map(|c| c.path).collect();
            }
        }
        let mut require = h.require.clone();
        if s.step.judges() && !require.iter().any(|r| r == "verdict") {
            require.push("verdict".into())
        }
        for r in &require {
            let empty = match &result[r] {
                Value::Array(a) => a.is_empty(),
                Value::String(t) if r == "verdict" => !["pass", "fail"].contains(&t.as_str()),
                Value::String(t) => t.trim().is_empty(),
                _ => true,
            };
            let (ko, en) = match r.as_str() {
                "conclusion" => ("결론", "conclusion"),
                "body" => ("본문", "body"),
                "risks" => ("위험", "risks"),
                "checks" => ("확인한 것", "checks"),
                "files" => ("파일", "files"),
                "decisions" => ("정할 것", "choices"),
                "verdict" => ("판정", "verdict"),
                x => (x, x),
            };
            let detail = match (empty, r.as_str()) {
                (false, _) => "".into(),
                (_, "verdict") => {
                    "This is a review. Say `pass` or `fail` in `verdict`: without one of them nobody can go on.".into()
                }
                _ => format!("`{r}` is empty. This agent always has to fill it in."),
            };
            let name = say(&format!("{ko} 항목을 채움"), &format!("The {en} part is filled in"));
            // Marked, because a pull request is no place to say that a form was filled in.
            out.push(json!({"name": name, "ok": !empty, "detail": detail, "part": true}));
        }
        if !h.checks.is_empty() && out.iter().all(|c| c["ok"] == true) {
            // Checks can read what was handed in, so a reviewer can have checks as well.
            let dir = git::given(&self.tree(s.run)).join(uuid::Uuid::now_v7().to_string());
            std::fs::create_dir_all(&dir)?;
            std::fs::write(dir.join("result.json"), result.to_string())?;
            std::fs::write(dir.join("changed.txt"), paths.join("\n"))?;
            let env: BTreeMap<String, String> = [("WEIR_RESULT", "result.json"), ("WEIR_CHANGED", "changed.txt")]
                .map(|(k, f)| (k.to_string(), dir.join(f).to_string_lossy().into_owned()))
                .into();
            for c in &h.checks {
                for place in self.places(work.as_ref(), s.ctx, &c.run) {
                    if s.token.is_cancelled() {
                        break;
                    }
                    let cmd = place.fill(&c.run)?;
                    // This repository has no such command, so there is nothing to check.
                    if cmd.trim().is_empty() {
                        continue;
                    }
                    let line = Line { env: env.clone(), part: place.part, ..Line::new(&cmd, &agent.name) };
                    let (end, tail) = self.command(s.run, s.snap, line, s.sr, s.token).await?;
                    let wrong = match end {
                        End::Exit(0) => None,
                        End::Timeout => Some(format!("`{cmd}` did not finish within 15 minutes\n{tail}")),
                        _ => Some(format!("```\n{}\n```", prompt::cut(&tail, 8000))),
                    };
                    let mut said = json!({
                        "name": c.label(),
                        "ok": wrong.is_none(),
                        "detail": wrong.unwrap_or_default(),
                        "run": cmd,
                    });
                    if let Some(name) = place.name() {
                        said["name"] = format!("{} ({name})", c.label()).into();
                        said["repository"] = name.into()
                    }
                    out.push(said);
                }
            }
            let _ = std::fs::remove_dir_all(&dir);
            if let (Some(sha), Some(work), false) = (start, &work, s.step.writes_code()) {
                work.reset(sha)?;
            }
        }
        Ok(out)
    }
}

fn snap_allow(s: &Scene, u: &AgentUse) -> Vec<String> {
    s.snap.agents.get(&u.uses).map(|a| a.harness.allow_paths.clone()).unwrap_or_default()
}

/// What `steps.<id>.output` of an agent has: the parts of its result, and what Weir adds to them.
pub const RESULT: [&str; 14] = [
    "title",
    "conclusion",
    "body",
    "decisions",
    "risks",
    "checks",
    "files",
    "questions",
    "findings",
    "verdict",
    "reviews",
    "saved",
    "observed",
    "overruled",
];

/// Make sure every part of a result is there, whatever the runner gave.
pub fn tidy(mut v: Value) -> Value {
    if !v.is_object() {
        v = json!({})
    }
    for k in ["title", "conclusion", "body"] {
        if !v[k].is_string() {
            v[k] = "".into()
        }
    }
    for k in ["decisions", "risks", "checks", "files", "questions", "findings"] {
        if !v[k].is_array() {
            v[k] = json!([])
        }
    }
    if !["pass", "fail"].contains(&v["verdict"].as_str().unwrap_or("")) {
        v["verdict"] = "none".into()
    }
    v
}

fn combine(step: &Step, all: &[(String, Value)]) -> Value {
    let each = |k: &str| -> Vec<Value> {
        all.iter()
            .flat_map(|(n, v)| {
                v[k].as_array().cloned().unwrap_or_default().into_iter().map(move |mut x| {
                    if x.is_object() {
                        x["by"] = n.clone().into()
                    }
                    x
                })
            })
            .collect()
    };
    let conclusion: Vec<String> = all.iter().map(|(n, v)| format!("{n}: {}", text(&v["conclusion"]))).collect();
    let conclusion = conclusion.join(" ");
    let body: Vec<String> = all.iter().map(|(n, v)| format!("## {n}\n\n{}", text(&v["body"]))).collect();
    let body = body.join("\n\n");
    let any = |verdict: &str| all.iter().any(|(_, v)| v["verdict"] == verdict);
    // One failed review is enough to fail the step.
    let verdict = if any("fail") {
        "fail"
    } else if any("pass") {
        "pass"
    } else {
        "none"
    };
    let reviews: Vec<Value> = all
        .iter()
        .map(|(n, v)| {
            json!({"agent": n, "verdict": v["verdict"], "conclusion": v["conclusion"], "findings": v["findings"]})
        })
        .collect();
    json!({
        "title": step.title(),
        "conclusion": conclusion,
        "body": body,
        "decisions": each("decisions"),
        "risks": each("risks"),
        "checks": each("checks"),
        "files": each("files"),
        "questions": each("questions"),
        "findings": each("findings"),
        "verdict": verdict,
        "reviews": reviews,
    })
}

async fn fetch(url: &str) -> Result<String> {
    if !url.starts_with("https://") {
        bail!("context addresses have to start with https://")
    }
    let mut out = String::new();
    let argv = [
        "/usr/bin/curl",
        "-q",
        "-sSL",
        "--globoff",
        "--proto",
        "=https",
        "--max-time",
        "20",
        "--max-filesize",
        "2000000",
        "--fail",
        "--",
        url,
    ]
    .map(String::from)
    .into();
    let end = crate::proc::run(
        crate::proc::Job { argv, dir: std::env::temp_dir(), limit: Duration::from_secs(25), ..Default::default() },
        &CancellationToken::new(),
        |s, l| {
            if s == crate::proc::Stream::Out {
                out.push_str(l);
                out.push('\n')
            }
            false
        },
    )
    .await?;
    if end != End::Exit(0) {
        bail!("could not read {url}")
    }
    Ok(out)
}

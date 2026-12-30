//! Runs that change several repositories: what is done in each of them, and in which order.

use std::sync::Arc;

use anyhow::{Context as _, Result};
use serde_json::{Value, json};

use crate::agents::Scene;
use crate::check::carried;
use crate::engine::{Core, Outcome, save_state};
use crate::expr::{self, text};
use crate::ext::{Waiting, split};
use crate::host;
use crate::model::*;
use crate::reach::{Way, What};
use crate::work::{self, Part, Work, front, inner};
use crate::ws::Snapshot;

/// Where a command runs, with what it can read about the repository there.
pub(crate) struct Place<'a> {
    pub part: Option<&'a Part<'a>>,
    pub ctx: Value,
    /// It runs in others as well, so it has to be said where.
    several: bool,
}
impl Place<'_> {
    /// The command as it is run here. It can read about the repository and nothing else.
    pub fn fill(&self, written: &str) -> Result<String> {
        Ok(text(&expr::fill(written, &json!({"repository": self.ctx["repository"]}))?))
    }
    pub fn name(&self) -> Option<&str> {
        self.part.filter(|_| self.several).map(|p| p.repo.name.as_str())
    }
    /// For the end of a sentence about the command.
    pub fn named(&self) -> String {
        self.name().map_or(String::new(), |n| format!(" in `{n}`"))
    }
    /// What went wrong with it, after the name of the repository.
    pub fn says(&self, why: &str) -> String {
        self.name().map_or(why.into(), |n| format!("{n}: {why}"))
    }
    /// What it printed, under the name of the repository.
    pub fn under(&self, tail: &str) -> String {
        self.name().map_or(tail.into(), |n| format!("# {n}\n{tail}"))
    }
}

/// Whether a command is about whichever repository it runs in, such as `${{ repository.commands.test }}`.
pub fn in_each(written: &str) -> bool {
    expr::paths(written).is_ok_and(|all| all.iter().any(|p| p[0] == "repository"))
}

impl Core {
    /// Where a command runs: in every repository when it reads something of the repository, and otherwise in the one that
    /// the work is about.
    pub(crate) fn places<'a>(&self, work: Option<&'a Work<'a>>, ctx: &Value, written: &str) -> Vec<Place<'a>> {
        let Some(work) = work.filter(|w| w.several() && in_each(written)) else {
            return vec![Place { part: work.map(|w| &w.parts()[0]), ctx: ctx.clone(), several: false }];
        };
        let at = |p: &'a Part<'a>| {
            let mut ctx = ctx.clone();
            ctx["repository"] = self.about(p.repo, p.host);
            Place { part: Some(p), ctx, several: true }
        };
        work.in_order().map(at).collect()
    }

    /// Whether a step is done at the host of a repository, whichever that is.
    pub(crate) fn of_host(&self, snap: &Snapshot, uses: &str) -> bool {
        let Some((name, id)) = split(uses) else { return false };
        let known = snap.ext.get(name).and_then(|v| self.ws.extension(name, v).ok());
        known.is_some_and(|x| host::is_one(&x.manifest)) && host::contract().steps.iter().any(|e| e.id == id)
    }

    /// Opens, checks or merges the change of each repository, at its own host and in the order in which they are merged.
    pub(crate) async fn in_each(self: &Arc<Self>, s: &Scene<'_>, work: &Work<'_>) -> Result<Outcome> {
        let (_, id) = split(&s.step.uses).context("bad step")?;
        let base = work::base(s.run).context("this run has no code")?;
        let changed = work.changed(base)?;
        let has = |p: &&Part| changed.iter().any(|c| front(&c.path) == p.front);
        let mut parts: Vec<&Part> = work.in_order().filter(has).collect();
        if parts.is_empty() {
            // The host says what is wrong with that.
            parts.push(&work.parts()[0])
        }
        // The one that the work is about may need what the others bring. It gets that once they are merged, and maybe not
        // at once: somebody may have to publish them.
        let brings = parts.len() > 1 || self.opened_in_others(s.run, s.snap)?;
        let needs = |p: &Part| p.front.is_empty() && brings;
        let acts = self.changes_outside(s.snap, s.step);
        let mut done = s.st.parts.get(&s.step.id).cloned().unwrap_or_default();
        let mut wait: Option<Waiting> = None;
        for p in &parts {
            let sha = crate::git::head(&p.dir)?;
            if acts && done.iter().any(|d| d["repository"] == p.id && d["sha"] == sha.as_str()) {
                continue;
            }
            let uses = |step: &str| p.host.map_or_else(|| format!("{}/{step}", host::HOST), |h| format!("{h}/{step}"));
            if id == "merge" && needs(p) {
                // As the pipeline wants them: with or without there being any.
                let own = |x: &&Step| split(&x.uses).is_some_and(|u| u.1 == "checks") && self.of_host(s.snap, &x.uses);
                let with = s.snap.pipeline.steps.iter().find(own).map(|x| x.with.clone()).unwrap_or_default();
                match self.entry(s, &uses("checks"), &with, Some(p), String::new()).await? {
                    Outcome::Done { .. } => {}
                    Outcome::Failed(said) => {
                        self.note(s.run["id"].as_i64().unwrap_or(0), s.sr, "merge", said);
                        let why = format!(
                            "What {} needs is merged. Its own checks have not passed yet. Run them again there once they \
                             can see it",
                            p.repo.name
                        );
                        return Ok(Outcome::Sleep(Waiting { seconds: 120, reason: why, person: true }));
                    }
                    other => return Ok(other),
                }
            }
            let report = if p.front.is_empty() {
                self.report(s.run, s.snap, s.st)? + &self.together(s, &done)
            } else {
                self.own_report(s, p, &changed)?
            };
            match self.entry(s, &uses(id), &s.step.with, Some(p), report).await? {
                Outcome::Done { output, .. } => {
                    let mut one = json!({"repository": p.id, "name": p.repo.name, "sha": sha});
                    for (k, v) in output.as_object().into_iter().flatten() {
                        one[k] = v.clone()
                    }
                    self.has_done(s, &mut done, one)?
                }
                Outcome::Failed(why) if id == "checks" && needs(p) => {
                    // Nobody could put that right now. It is shown at the approval and looked at again before the merge.
                    let one = json!({"repository": p.id, "name": p.repo.name, "sha": sha, "failed": why});
                    self.has_done(s, &mut done, one)?
                }
                Outcome::Failed(why) => {
                    let why = format!("{}: {why}", p.repo.name);
                    let merged = |d: &Value| d["merged"] == true && parts.iter().any(|p| d["repository"] == p.id);
                    // One is in already, so the way back is for a person to choose.
                    if id == "merge" && done.iter().any(merged) {
                        return Ok(Outcome::Fix(json!({"message": why})));
                    }
                    return Ok(Outcome::Failed(why));
                }
                // The others are asked as well: one that has failed is worth knowing at once.
                Outcome::Sleep(w) if !acts => {
                    let w = Waiting { reason: format!("{}: {}", p.repo.name, w.reason), ..w };
                    if wait.as_ref().is_none_or(|x| w.seconds < x.seconds) {
                        wait = Some(w)
                    }
                }
                Outcome::Sleep(w) => {
                    return Ok(Outcome::Sleep(Waiting { reason: format!("{}: {}", p.repo.name, w.reason), ..w }));
                }
                other => return Ok(other),
            }
        }
        if let Some(w) = wait {
            return Ok(Outcome::Sleep(w));
        }
        let all: Vec<Value> =
            parts.iter().filter_map(|p| done.iter().rev().find(|d| d["repository"] == p.id)).cloned().collect();
        // Later steps read the one that the work is about, or the last one when nothing has changed there.
        let mut output = all.last().cloned().unwrap_or(json!({}));
        for k in ["repository", "name", "sha", "failed"] {
            output.as_object_mut().map(|o| o.remove(k));
        }
        output["all"] = all.into();
        Ok(Outcome::Done { output, artifact: None, failed: None })
    }

    /// Whether this run has opened a change in one of the others at any time.
    fn opened_in_others(&self, run: &Value, snap: &Snapshot) -> Result<bool> {
        let rows = self.db.rows(
            "SELECT DISTINCT json_extract(a.value, '$.repository') AS id FROM step_runs s, json_each(s.output, '$.all') a \
             WHERE s.run_id = ?1",
            [run["id"].as_i64()],
        )?;
        Ok(rows.iter().any(|r| snap.along.iter().any(|a| r["id"] == a.id.as_str())))
    }

    /// Written down at once: when the app closes before the next one, it is known how far this has come.
    fn has_done(&self, s: &Scene<'_>, done: &mut Vec<Value>, one: Value) -> Result<()> {
        done.retain(|d| d["repository"] != one["repository"]);
        done.push(one);
        let run = s.run["id"].as_i64().context("run")?;
        let (.., mut st) = self.run(run)?;
        st.parts.insert(s.step.id.clone(), done.clone());
        self.db.tx(|t| save_state(t, run, &st))
    }

    /// Checks that could not pass yet because they need what is merged first.
    pub(crate) fn not_yet(&self, run: i64, snap: &Snapshot) -> Result<Vec<Value>> {
        if snap.along.is_empty() {
            return Ok(vec![]);
        }
        let rows = self.db.rows(
            "SELECT step, output FROM step_runs WHERE run_id = ?1 AND stale = 0 AND status = 'done' \
             AND json_extract(output, '$.all') IS NOT NULL ORDER BY id",
            [run],
        )?;
        let of = |r: &Value| {
            let all = r["output"]["all"].as_array().cloned().unwrap_or_default();
            let step = r["step"].clone();
            all.into_iter()
                .filter(|d| d["failed"].is_string())
                .map(move |d| json!({"step": step, "name": d["name"], "said": d["failed"]}))
        };
        Ok(rows.iter().flat_map(of).collect())
    }

    /// For the pull request of the repository that the work is about: which others belong to it.
    fn together(&self, s: &Scene<'_>, done: &[Value]) -> String {
        let ko = s.snap.settings.language != "en";
        let list: String = s
            .snap
            .along
            .iter()
            .filter_map(|a| done.iter().find(|d| d["repository"] == a.id.as_str()))
            .map(|d| format!("- {}: {}\n", text(&d["name"]), text(&d["url"])))
            .collect();
        if list.is_empty() {
            return list;
        }
        let head =
            if ko { "함께 바뀐 레포지토리 (먼저 병합)" } else { "Changed together with (merged first)" };
        format!("\n## {head}\n\n{list}")
    }

    /// For the pull request of another one. It says what has changed there and not what the whole work is about: other
    /// people may read that repository.
    fn own_report(&self, s: &Scene<'_>, p: &Part, changed: &[crate::git::Changed]) -> Result<String> {
        let ko = s.snap.settings.language != "en";
        let h = |k: &'static str, e: &'static str| if ko { k } else { e };
        let mut out = format!(
            "{}\n\n## {}\n\n",
            h(
                "여러 레포지토리에 걸친 변경 가운데 이 레포지토리의 부분입니다. 이것이 먼저 병합됩니다.",
                "This is the part for this repository of a change in several of them. It is merged first."
            ),
            h("바뀐 파일", "Files")
        );
        for c in changed.iter().filter(|c| front(&c.path) == p.front).take(100) {
            out += &format!("- `{}` (+{} -{})\n", inner(&c.path), c.added, c.removed)
        }
        let mut seen: Vec<String> = vec![];
        for c in self.passed(s.run["id"].as_i64().context("run")?)? {
            let name = text(&c["name"]);
            if c["repository"] == p.repo.name.as_str() && !seen.contains(&name) {
                seen.push(name)
            }
        }
        if !seen.is_empty() {
            out += &format!("\n## {}\n\n", h("통과한 검사", "Checks that passed"));
            seen.iter().for_each(|n| out += &format!("- [x] {n}\n"))
        }
        Ok(out)
    }

    /// What a run gets hold of only because other repositories go along: secrets that the commands there are given, tokens
    /// of their hosts, and what is open for one of them and not for the others.
    pub(crate) fn brought(&self, snap: &Snapshot, deployed: &Snapshot) -> Vec<Way> {
        let mut out: Vec<Way> = vec![];
        let mut add = |w: Way| {
            if !out.contains(&w) {
                out.push(w)
            }
        };
        let before = self.ws.reach_of(deployed);
        for a in &snap.along {
            let there = Snapshot { repository: Some(a.repository.clone()), along: vec![], ..snap.clone() };
            for w in self.ws.reach_of(&there).into_iter().filter(|w| w.kind == What::Secret) {
                let own = snap.pipeline.steps.iter().find(|s| w.step.as_deref() == Some(&s.id));
                if own.is_some_and(|s| s.uses == "core/command") {
                    continue;
                }
                if !before.iter().any(|b| b.kind == w.kind && (&b.text, &b.to) == (&w.text, &w.to)) {
                    add(Way::new(w.kind, &w.text, w.to, w.step.as_deref()))
                }
            }
            for step in snap.pipeline.steps.iter().filter(|s| s.uses == "core/command") {
                let written = text(&step.with.get("run").cloned().unwrap_or_default());
                if !in_each(&written) {
                    continue;
                }
                let place = json!({"repository": self.about(&a.repository, a.host.as_deref())});
                let cmd = expr::fill(&written, &place).map(|c| text(&c)).unwrap_or(written);
                for (_, name) in carried(&step.with).unwrap_or_default() {
                    add(Way::new(What::Secret, name, Some(format!("{}: {cmd}", a.repository.name)), Some(&step.id)))
                }
            }
        }
        let all: Vec<&Repository> = work::repositories(snap).map(|(_, r)| r).collect();
        for r in &all {
            for p in r.readable.iter().chain(&r.writable) {
                let shared = |o: &&Repository| o.readable.contains(p) || o.writable.contains(p);
                if !all.iter().all(shared) {
                    add(Way::new(What::File, p, Some(r.name.clone()), None))
                }
            }
        }
        out
    }
}

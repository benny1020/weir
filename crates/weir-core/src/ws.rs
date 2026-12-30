//! The settings folder (`~/Weir`): plain files that can live in Git.
//!
//! Agent and standard versions are one file each and never change once written.
//! Runs do not read this folder. They read the snapshot taken when a pipeline
//! was deployed.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};

use anyhow::{Context as _, Result, bail};
use serde::{Deserialize, Serialize};

use crate::check::{self, Issue, Known, parse, valid_id};
use crate::ext::{Extension, split};
use crate::host;
use crate::model::*;
use crate::reach::{self, Way};
use crate::work::folder;

#[derive(Clone)]
pub struct Workspace {
    pub home: PathBuf,
}

/// Everything a run needs, frozen when the pipeline is deployed.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Snapshot {
    pub id: String,
    pub pipeline: Pipeline,
    pub agents: BTreeMap<String, Agent>,
    pub repository: Option<Repository>,
    pub repository_id: String,
    pub settings: Settings,
    /// Text of files from the settings folder, by path.
    pub docs: BTreeMap<String, String>,
    /// Extension name to installed version, or `dev`.
    pub ext: BTreeMap<String, String>,
    pub yaml: String,
    /// The extension for the host of the repository, found when the run began.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub host: Option<String>,
    /// The repositories that are changed together with it, in the order in which they are merged before it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub along: Vec<Along>,
}

/// A repository that a run changes besides the one that it is about.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Along {
    pub id: String,
    /// The name of its checkout, beside the first one.
    pub folder: String,
    pub repository: Repository,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub host: Option<String>,
}

fn id(s: &str) -> Result<&str> {
    if valid_id(s) { Ok(s) } else { bail!("`{s}` is not a usable name: use a-z, 0-9, - and _") }
}

pub fn write(path: &Path, text: &str) -> Result<()> {
    let dir = path.parent().context("no folder")?;
    std::fs::create_dir_all(dir)?;
    let tmp = dir.join(format!(".{}.tmp", uuid::Uuid::now_v7()));
    std::fs::write(&tmp, text)?;
    std::fs::rename(&tmp, path).inspect_err(|_| {
        let _ = std::fs::remove_file(&tmp);
    })?;
    Ok(())
}
fn stems(dir: &Path) -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let n = e.file_name().into_string().ok()?;
            if e.path().is_dir() {
                Some(n)
            } else {
                n.strip_suffix(".yml").or(n.strip_suffix(".yaml")).map(str::to_string)
            }
        })
        .filter(|n| !n.starts_with('.'))
        .collect();
    v.sort();
    v
}
fn versions(dir: &Path) -> Vec<u32> {
    let mut v: Vec<u32> = stems(dir).iter().filter_map(|s| s.parse().ok()).collect();
    v.sort();
    v
}
fn say(i: Issue, file: &str) -> anyhow::Error {
    anyhow::anyhow!("{file}{}: {}", i.line.map_or(String::new(), |l| format!(" line {l}")), i.message)
}

impl Workspace {
    pub fn settings(&self) -> Result<Settings> {
        match std::fs::read_to_string(self.home.join("weir.yml")) {
            Ok(t) => parse(&t).map_err(|i| say(i, "weir.yml")),
            Err(_) => Ok(Settings::default()),
        }
    }
    pub fn save_settings(&self, s: &Settings) -> Result<()> {
        write(&self.home.join("weir.yml"), &serde_saphyr::to_string(s)?)
    }

    pub fn pipelines(&self) -> Vec<String> {
        stems(&self.home.join("pipelines"))
    }
    pub fn pipeline_text(&self, p: &str) -> Result<String> {
        Ok(std::fs::read_to_string(self.home.join("pipelines").join(format!("{}.yml", id(p)?)))?)
    }
    pub fn save_pipeline(&self, p: &str, text: &str) -> Result<()> {
        write(&self.home.join("pipelines").join(format!("{}.yml", id(p)?)), text)
    }
    pub fn delete_pipeline(&self, p: &str) -> Result<()> {
        let from = self.home.join("pipelines").join(format!("{}.yml", id(p)?));
        let to = self.home.join(".trash").join(format!("{p}-{}.yml", chrono::Utc::now().format("%Y%m%d%H%M%S")));
        std::fs::create_dir_all(to.parent().unwrap())?;
        Ok(std::fs::rename(from, to)?)
    }

    pub fn standards(&self) -> Vec<(String, Vec<u32>)> {
        let d = self.home.join("standards");
        stems(&d)
            .into_iter()
            .map(|s| {
                let v = versions(&d.join(&s));
                (s, v)
            })
            .collect()
    }
    pub fn standard_text(&self, s: &str, v: u32) -> Result<String> {
        std::fs::read_to_string(self.home.join("standards").join(id(s)?).join(format!("{v}.yml")))
            .with_context(|| format!("team standard `{s}@{v}` does not exist"))
    }

    pub fn agents(&self) -> Vec<(String, Vec<u32>)> {
        let d = self.home.join("agents");
        stems(&d)
            .into_iter()
            .filter(|s| valid_id(s))
            .map(|s| {
                let v = versions(&d.join(&s));
                (s, v)
            })
            .filter(|(_, v)| !v.is_empty())
            .collect()
    }
    pub fn agent_text(&self, a: &str, v: u32) -> Result<String> {
        std::fs::read_to_string(self.home.join("agents").join(id(a)?).join(format!("{v}.yml")))
            .with_context(|| format!("agent `{a}@{v}` does not exist"))
    }
    pub fn agent(&self, a: &str, v: u32) -> Result<Agent> {
        parse(&self.agent_text(a, v)?).map_err(|i| say(i, &format!("agents/{a}/{v}.yml")))
    }
    /// Writes a new version. The same content keeps the version it has.
    pub fn save_agent(&self, a: &str, text: &str) -> Result<u32> {
        self.save_version("agents", a, text)
    }
    pub fn save_standard(&self, s: &str, text: &str) -> Result<u32> {
        self.save_version("standards", s, text)
    }
    fn save_version(&self, kind: &str, name: &str, text: &str) -> Result<u32> {
        let dir = self.home.join(kind).join(id(name)?);
        let last = versions(&dir).last().copied().unwrap_or(0);
        if last > 0 && std::fs::read_to_string(dir.join(format!("{last}.yml"))).is_ok_and(|t| t.trim() == text.trim()) {
            return Ok(last);
        }
        write(&dir.join(format!("{}.yml", last + 1)), text)?;
        Ok(last + 1)
    }

    pub fn repositories(&self) -> Vec<String> {
        stems(&self.home.join("repositories"))
    }
    pub fn repository_text(&self, r: &str) -> Result<String> {
        std::fs::read_to_string(self.home.join("repositories").join(format!("{}.yml", id(r)?)))
            .with_context(|| format!("repository `{r}` is not registered"))
    }
    pub fn repository(&self, r: &str) -> Result<Repository> {
        parse(&self.repository_text(r)?).map_err(|i| say(i, &format!("repositories/{r}.yml")))
    }
    pub fn save_repository(&self, r: &str, text: &str) -> Result<()> {
        if r == ANY {
            bail!("`{ANY}` means every repository. Choose another name")
        }
        write(&self.home.join("repositories").join(format!("{}.yml", id(r)?)), text)
    }

    /// A text file inside the settings folder, never outside it.
    pub fn doc(&self, path: &str) -> Option<String> {
        std::fs::read_to_string(crate::git::inside(&self.home, path)?).ok()
    }
    pub fn save_doc(&self, path: &str, text: &str) -> Result<()> {
        if !(path.starts_with("rules/") && path.ends_with(".md")) {
            bail!("rule documents are rules/<name>.md")
        }
        std::fs::create_dir_all(self.home.join("rules"))?;
        write(&crate::git::inside(&self.home, path).context("that path leaves the folder")?, text)
    }
    pub fn docs(&self) -> Vec<String> {
        std::fs::read_dir(self.home.join("rules"))
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|e| e.file_name().into_string().ok())
            .filter(|n| n.ends_with(".md"))
            .map(|n| format!("rules/{n}"))
            .collect()
    }

    pub fn extension_dir(&self, name: &str, version: &str) -> PathBuf {
        self.home.join("extensions").join(name).join(version)
    }
    /// The newest installed version of each extension, and the ones being developed.
    pub fn extensions(&self) -> (Vec<Extension>, Vec<(PathBuf, String)>) {
        let (mut ok, mut broken): (Vec<Extension>, _) = (vec![], vec![]);
        for p in self.settings().map(|s| s.develop).unwrap_or_default() {
            let dir = crate::sandbox::expand(&p);
            match Extension::load(&dir, true) {
                Ok(x) => ok.push(x),
                Err(e) => broken.push((dir, e.to_string())),
            }
        }
        let root = self.home.join("extensions");
        for name in stems(&root) {
            if ok.iter().any(|x| x.manifest.name == name) {
                continue;
            }
            let mut vs = stems(&root.join(&name));
            vs.sort_by_key(|v| v.split('.').map(|n| n.parse::<u32>().unwrap_or(0)).collect::<Vec<_>>());
            if let Some(v) = vs.last() {
                let dir = root.join(&name).join(v);
                match Extension::load(&dir, false) {
                    Ok(x) => ok.push(x),
                    Err(e) => broken.push((dir, e.to_string())),
                }
            }
        }
        (ok, broken)
    }
    pub fn extension(&self, name: &str, version: &str) -> Result<Extension> {
        if version == "dev" {
            return self
                .extensions()
                .0
                .into_iter()
                .find(|x| x.dev && x.manifest.name == name)
                .with_context(|| format!("extension `{name}` is no longer being developed here"));
        }
        Extension::load(&self.extension_dir(id(name)?, version), false)
            .with_context(|| format!("extension {name} {version} is not installed"))
    }
    /// Copy an extension folder in. An installed version is never overwritten with other content.
    pub fn install(&self, from: &Path) -> Result<Extension> {
        let x = Extension::load(from, false)?;
        let to = self.extension_dir(&x.manifest.name, &x.manifest.version);
        let files = tree(from)?;
        if to.exists() {
            if tree(&to)? == files {
                return Extension::load(&to, false);
            }
            bail!(
                "{} {} is already installed with different content. Raise `version` in extension.yml",
                x.manifest.name,
                x.manifest.version
            )
        }
        let tmp = to.with_extension("part");
        let _ = std::fs::remove_dir_all(&tmp);
        for (rel, body, mode) in &files {
            let p = tmp.join(rel);
            std::fs::create_dir_all(p.parent().unwrap())?;
            std::fs::write(&p, body)?;
            std::fs::set_permissions(&p, std::os::unix::fs::PermissionsExt::from_mode(*mode))?;
        }
        std::fs::rename(&tmp, &to)?;
        Extension::load(&to, false)
    }

    pub fn known(&self) -> Known {
        self.known_with(&self.extensions().0)
    }
    /// Read once for however many pipelines are looked at.
    pub fn shelf(&self) -> Shelf {
        let (all, broken) = self.extensions();
        Shelf { known: self.known_with(&all), settings: self.settings().unwrap_or_default(), all, broken }
    }
    fn known_with(&self, all: &[Extension]) -> Known {
        let mut k = Known { agents: self.agents().into_iter().collect(), entries: HashMap::new() };
        for x in all {
            for (kind, e) in x.entries() {
                k.entries.insert(format!("{}/{}", x.manifest.name, e.id), (kind, x.major(), e.clone(), x.dev));
            }
        }
        for (kind, e) in host::contract().entries() {
            k.entries.insert(format!("{}/{}", host::HOST, e.id), (kind, 1, e.clone(), false));
        }
        k
    }

    /// The extension for the host that a repository is at.
    pub fn host_of(&self, repo: &Repository) -> Option<Extension> {
        host::of(repo, &self.extensions().0, &self.settings().unwrap_or_default()).cloned()
    }

    /// What an extension is called with besides its own part of a pipeline: filled in once, and read as it is now.
    pub fn values(&self, m: &Manifest) -> Result<Obj> {
        let settings = self.settings()?;
        let values = host::values(m, &settings);
        let empty = |k: &str| values.get(k).is_none_or(|v| v.is_null() || v == "");
        if let Some((k, _)) = m.settings.iter().find(|(k, f)| f.required && f.kind != "secret" && empty(k)) {
            bail!("fill in `{k}` in the settings of the extension `{}` first", m.name)
        }
        if let Some(url) = values.get("url").and_then(|u| u.as_str()).filter(|_| !m.permissions.secrets.is_empty()) {
            let plain = settings.extensions.get(&m.name).is_some_and(|v| v.get(host::PLAIN) == Some(&true.into()));
            if let Err(why) = host::may_go(url, plain) {
                bail!("the settings of the extension `{}`: {why}", m.name)
            }
        }
        Ok(values)
    }

    /// What a pipeline gets hold of outside its checkout, with the agents it has here.
    pub fn reach(&self, p: &Pipeline) -> Vec<Way> {
        self.reach_with(p, &|uses| {
            let (id, v) = at(uses);
            self.agent(id, v?).ok()
        })
    }
    pub fn reach_with(&self, p: &Pipeline, agent: &dyn Fn(&str) -> Option<Agent>) -> Vec<Way> {
        let repo = p.repository.as_deref().and_then(|r| self.repository(r).ok());
        self.reach_among(p, repo.as_ref(), self.extensions().0, agent)
    }
    /// The same for what was deployed, with its agents and the versions of extensions it was deployed with. A newer
    /// one may ask for more, and that is new.
    pub fn reach_of(&self, s: &Snapshot) -> Vec<Way> {
        let then = s.ext.iter().filter_map(|(name, v)| self.extension(name, v).ok()).collect();
        self.reach_among(&s.pipeline, s.repository.as_ref(), then, &|uses| s.agents.get(uses).cloned())
    }
    fn reach_among(
        &self,
        p: &Pipeline,
        repo: Option<&Repository>,
        all: Vec<Extension>,
        agent: &dyn Fn(&str) -> Option<Agent>,
    ) -> Vec<Way> {
        let settings = self.settings().unwrap_or_default();
        // Without a repository it can be any of them, so all of them are shown.
        let hosts: Vec<&Extension> = match repo {
            Some(r) => host::of(r, &all, &settings).into_iter().collect(),
            None => all.iter().filter(|x| host::is_one(&x.manifest)).collect(),
        };
        let entry = |uses: &str| {
            let Some((name, id)) = split(uses) else { return vec![] };
            let from: Vec<&Extension> = match host::step(uses) {
                Some(_) => hosts.clone(),
                None => all.iter().filter(|x| x.manifest.name == name).collect(),
            };
            let found = from.into_iter().filter_map(|x| {
                let (_, e) = x.entry(id)?;
                Some(reach::Part {
                    manifest: x.manifest.clone(),
                    entry: e.clone(),
                    values: host::values(&x.manifest, &settings),
                })
            });
            found.collect()
        };
        reach::of(p, &reach::Known { agent, entry: &entry })
    }

    /// Read a pipeline file, join it with its standard and check all of it.
    pub fn resolve(&self, text: &str) -> (Option<Pipeline>, Vec<Issue>) {
        self.resolve_with(text, &self.shelf())
    }
    pub fn resolve_with(&self, text: &str, shelf: &Shelf) -> (Option<Pipeline>, Vec<Issue>) {
        let own: Pipeline = match parse(text) {
            Ok(p) => p,
            Err(i) => return (None, vec![i]),
        };
        let plain = |m: String| Issue {
            error: true,
            line: text.lines().position(|l| l.starts_with("extends:")).map(|i| i as u64 + 1),
            step: None,
            message: m,
        };
        let (p, mut issues) = match own.extends.clone() {
            None => (own, vec![]),
            Some(e) => match at(&e) {
                (name, Some(v)) if valid_id(name) => match self.standard_text(name, v).map(|t| parse::<Pipeline>(&t)) {
                    Ok(Ok(base)) if base.extends.is_none() => check::join(own, base, text),
                    Ok(Ok(_)) => {
                        return (Some(own), vec![plain(format!("standard `{e}` cannot itself extend another one"))]);
                    }
                    Ok(Err(i)) => return (Some(own), vec![plain(format!("standard `{e}`: {}", i.message))]),
                    Err(m) => return (Some(own), vec![plain(m.to_string())]),
                },
                _ => return (Some(own), vec![plain("`extends` looks like `development@7`".into())]),
            },
        };
        issues.extend(check::check(&p, text, &shelf.known));
        issues.extend(bound_to_host(&p, &shelf.all));
        if p.repository.as_deref() == Some(ANY) {
            // Nobody is there to say which one when it starts by itself.
            if let Some(t) = p.triggers.iter().find(|t| t.uses != "core/manual") {
                issues.push(Issue {
                    line: None,
                    ..plain(format!("`{}` starts work by itself, so say which `repository:` it is for", t.uses))
                })
            }
        } else if let Some(r) = &p.repository {
            match self.repository(r) {
                Err(e) => issues.push(Issue { line: None, ..plain(e.to_string()) }),
                Ok(repo) => {
                    issues.extend(lacks(&p, &repo, r));
                    issues.extend(without_host(&p, &repo, r, shelf))
                }
            }
        } else if p.steps.iter().any(|s| s.writes_code()) {
            issues.push(Issue {
                line: None,
                ..plain("a step changes code, so say which `repository:` this pipeline is for".into())
            })
        }
        (Some(p), issues)
    }

    pub fn snapshot(&self, name: &str, text: &str, allow_dev: bool) -> Result<Snapshot> {
        let (p, issues) = self.resolve(text);
        if let Some(i) = issues.iter().find(|i| i.error) {
            bail!("{}{}", i.line.map_or(String::new(), |l| format!("line {l}: ")), i.message)
        }
        let p = p.context("empty pipeline")?;
        let settings = self.settings()?;
        let (mut agents, mut docs, mut ext) = (BTreeMap::new(), BTreeMap::new(), BTreeMap::new());
        let mut files: Vec<Context> = settings.context.iter().chain(&p.context).cloned().collect();
        let mut names: Vec<String> = p
            .triggers
            .iter()
            .map(|t| t.uses.clone())
            .chain(p.notify.iter().map(|n| n.uses.clone()))
            .chain(p.steps.iter().map(|s| s.uses.clone()))
            .collect();
        for u in p.steps.iter().flat_map(|s| &s.agents) {
            let (a, v) = at(&u.uses);
            let agent = self.agent(a, v.context("agent without a version")?)?;
            if let Some(i) =
                check::check_agent(&agent, &settings.connections, &self.known()).into_iter().find(|i| i.error)
            {
                bail!("agent {}: {}", u.uses, i.message)
            }
            files.extend(agent.context.iter().chain(&u.add.context).cloned());
            names.push(agent.runner.clone());
            agents.insert(u.uses.clone(), agent);
        }
        let repository = p.repository.as_deref().filter(|r| *r != ANY).map(|r| self.repository(r)).transpose()?;
        files.extend(repository.iter().flat_map(|r| r.context.clone()));
        for f in files.iter().filter_map(|c| c.file.as_deref()) {
            if let Some(t) = self.doc(f) {
                docs.insert(f.to_string(), t);
            }
        }
        let installed = self.extensions().0;
        // The repository can be at another host by the time a run begins. Each can only be used as it is now.
        if names.iter().any(|n| host::step(n).is_some()) {
            let hosts = installed.iter().filter(|x| host::is_one(&x.manifest) && (allow_dev || !x.dev));
            names.extend(hosts.map(|x| format!("{}/", x.manifest.name)))
        }
        for n in names.iter().filter(|n| !n.starts_with("core/")).filter_map(|n| split(n)).map(|(x, _)| x) {
            let Some(x) = installed.iter().find(|x| x.manifest.name == n) else { continue };
            if x.dev && !allow_dev {
                bail!("extension `{n}` is still being developed. Install it before deploying, or use a test run")
            }
            ext.insert(n.to_string(), if x.dev { "dev".into() } else { x.manifest.version.clone() });
        }
        // What is filled in for an extension is read as it is when it is called.
        let settings = Settings { extensions: BTreeMap::new(), ..settings };
        Ok(Snapshot {
            id: name.into(),
            repository_id: p.repository.clone().unwrap_or_default(),
            pipeline: p,
            agents,
            repository,
            settings,
            docs,
            ext,
            yaml: text.into(),
            host: None,
            along: vec![],
        })
    }

    /// Ties the steps for a host to the extension of the one that the repository is at, for the run that begins.
    pub fn at_host(&self, mut snap: Snapshot) -> Result<Snapshot> {
        let own = snap.repository.as_ref().and_then(|r| self.host_of(r));
        let asked = snap.pipeline.steps.iter().any(|s| host::step(&s.uses).is_some());
        for a in &mut snap.along {
            a.host = self.host_of(&a.repository).map(|x| x.manifest.name);
            // Nobody would notice that a change was never opened.
            if asked && a.host.is_some() != own.is_some() {
                let (with, without) = (&a.id, &snap.repository_id);
                let (with, without) = if a.host.is_some() { (with, without) } else { (without, with) };
                bail!(
                    "`{with}` is at a code host and `{without}` is at none, so they cannot go together. Choose one in the \
                     settings of `{without}`"
                )
            }
            if let Some(name) = a.host.as_ref().filter(|name| asked && !snap.ext.contains_key(*name)) {
                bail!("this pipeline was deployed without the extension `{name}`. Deploy it again")
            }
        }
        let Some(x) = own else { return Ok(snap) };
        let name = &x.manifest.name;
        for s in snap.pipeline.steps.iter_mut().filter(|s| host::step(&s.uses).is_some()) {
            let Some(version) = snap.ext.get(name) else {
                bail!("this pipeline was deployed without the extension `{name}`. Deploy it again")
            };
            let major = self.extension(name, version)?.major();
            let id = split(&s.uses).map_or("", |x| x.1);
            s.uses = format!("{name}/{id}@{major}")
        }
        snap.host = Some(name.clone());
        Ok(snap)
    }
    /// What is wrong with the file of an agent.
    pub fn agent_issues(&self, text: &str) -> Vec<Issue> {
        match check::parse::<Agent>(text) {
            Ok(a) => check::check_agent(&a, &self.settings().unwrap_or_default().connections, &self.known()),
            Err(issue) => vec![issue],
        }
    }

    /// Ties a pipeline for any repository to the one that this piece of work is for.
    pub fn bind(&self, snap: &mut Snapshot, repository: &str) -> Result<()> {
        let repo = self.repository(repository)?;
        if let Some(i) = lacks(&snap.pipeline, &repo, repository).into_iter().find(|i| i.error) {
            bail!("{}", i.message)
        }
        for f in repo.context.iter().filter_map(|c| c.file.as_deref()) {
            if let Some(t) = self.doc(f) {
                snap.docs.insert(f.to_string(), t);
            }
        }
        snap.pipeline.repository = Some(repository.into());
        snap.repository_id = repository.into();
        snap.repository = Some(repo);
        Ok(())
    }

    /// Adds the repositories that are changed together with the one that the work is about.
    pub fn bring_along(&self, snap: &mut Snapshot, ids: &[&str]) -> Result<()> {
        let first =
            snap.repository.as_ref().context("this pipeline has no repository, so none can go along with it")?;
        let store = |r: &Repository| {
            let ask = ["rev-parse", "--path-format=absolute", "--git-common-dir"];
            crate::git::git(&crate::sandbox::expand(&r.path), &ask)
        };
        let mut there = vec![(snap.repository_id.clone(), folder(first), store(first)?)];
        for id in ids {
            let repository = self.repository(id)?;
            let (name, own) = (folder(&repository), store(&repository)?);
            // One branch can be checked out only once, so they cannot be two names for the same thing.
            if let Some((other, ..)) = there.iter().find(|(_, _, s)| *s == own) {
                bail!("`{id}` and `{other}` are the same repository")
            }
            if let Some((other, ..)) = there.iter().find(|(_, n, _)| n.eq_ignore_ascii_case(&name)) {
                bail!("the folders of `{id}` and `{other}` have the same name, so they cannot lie side by side")
            }
            if let Some(i) = lacks(&snap.pipeline, &repository, id).into_iter().find(|i| i.error) {
                bail!("{}", i.message)
            }
            for f in repository.context.iter().filter_map(|c| c.file.as_deref()) {
                if let Some(t) = self.doc(f) {
                    snap.docs.insert(f.to_string(), t);
                }
            }
            there.push((id.to_string(), name.clone(), own));
            snap.along.push(Along { id: id.to_string(), folder: name, repository, host: None })
        }
        // What Weir keeps beside a checkout has the same name with one of these at its end.
        let taken = |n: &str| n.is_empty() || n == ".git" || n.ends_with(".gitdir") || n.ends_with(".given");
        match there.iter().find(|(_, n, _)| there.len() > 1 && (taken(n) || n.contains(['"', '\\', '\n']))) {
            Some((id, ..)) => bail!("the folder of `{id}` has a name that cannot be used here. Rename it first"),
            None => Ok(()),
        }
    }
}

/// What pipelines are checked against.
pub struct Shelf {
    pub all: Vec<Extension>,
    /// Folders that hold no usable extension, and why.
    pub broken: Vec<(PathBuf, String)>,
    pub settings: Settings,
    known: Known,
}

/// A pipeline for any repository. Which one is said when work starts.
pub const ANY: &str = "any";

/// Steps of one host that every host has. They are fine, but only there.
fn bound_to_host(p: &Pipeline, all: &[Extension]) -> Vec<Issue> {
    let hosts: Vec<&str> = all.iter().filter(|x| host::is_one(&x.manifest)).map(|x| x.manifest.name.as_str()).collect();
    let better = |s: &Step| {
        let (name, id) = split(&s.uses).filter(|(name, _)| hosts.contains(name))?;
        let step = format!("{}/{id}@1", host::HOST);
        host::step(&step)?;
        let message = format!("`{name}/{id}` only works on one code host. `{step}` works wherever the repository is");
        Some(Issue { error: false, line: None, step: Some(s.id.clone()), message })
    };
    p.steps.iter().filter_map(better).collect()
}
/// Steps that need a host although the repository is at none that is known. With a `when` they are left out.
fn without_host(p: &Pipeline, repo: &Repository, id: &str, shelf: &Shelf) -> Vec<Issue> {
    let steps: Vec<_> = p.steps.iter().filter(|s| host::step(&s.uses).is_some() && s.when.is_none()).collect();
    if steps.is_empty() || host::of(repo, &shelf.all, &shelf.settings).is_some() {
        return vec![];
    }
    let message = format!("repository `{id}` is at no code host that is known. Choose one in its settings");
    steps
        .iter()
        .map(|s| Issue { error: true, line: None, step: Some(s.id.clone()), message: message.clone() })
        .collect()
}

/// Commands that a pipeline calls and a repository does not have. An empty one would look like a test that passed.
fn lacks(p: &Pipeline, repo: &Repository, id: &str) -> Vec<Issue> {
    let mut out = vec![];
    // To leave a step out where there is no such command is one thing, a slip in its name another.
    for (s, w) in p.steps.iter().filter_map(|s| Some((s, s.when.as_deref()?))) {
        for q in crate::expr::paths(w).unwrap_or_default() {
            if q.len() == 3 && q[1] == "commands" && !repo.commands.contains_key(&q[2]) {
                out.push(Issue {
                    error: false,
                    line: None,
                    step: Some(s.id.clone()),
                    message: format!("repository `{id}` has no `{}` command, so this step is left out there", q[2]),
                })
            }
        }
    }
    for s in p.steps.iter().filter(|s| s.uses == "core/command") {
        for q in crate::expr::paths(s.with.get("run").and_then(|v| v.as_str()).unwrap_or("")).unwrap_or_default() {
            if q.len() == 3 && q[1] == "commands" && repo.commands.get(&q[2]).is_none_or(|c| c.trim().is_empty()) {
                out.push(Issue {
                    error: true,
                    line: None,
                    step: Some(s.id.clone()),
                    message: format!("repository `{id}` has no `{}` command. Add it in the repository settings", q[2]),
                })
            }
        }
    }
    out
}

/// Files of a folder with their content, links and junk left out.
fn tree(dir: &Path) -> Result<Vec<(PathBuf, Vec<u8>, u32)>> {
    fn go(root: &Path, dir: &Path, out: &mut Vec<(PathBuf, Vec<u8>, u32)>, size: &mut u64) -> Result<()> {
        for e in std::fs::read_dir(dir)? {
            let (e, p) = {
                let e = e?;
                let p = e.path();
                (e, p)
            };
            let (t, n) = (e.file_type()?, e.file_name());
            if t.is_symlink() || n == ".git" || n == ".DS_Store" || n == "__pycache__" {
                continue;
            }
            if t.is_dir() {
                go(root, &p, out, size)?;
                continue;
            }
            let m = e.metadata()?;
            *size += m.len();
            if *size > 200 << 20 || out.len() > 20_000 {
                bail!("an extension can be 200 MB at most")
            }
            out.push((
                p.strip_prefix(root)?.to_path_buf(),
                std::fs::read(&p)?,
                std::os::unix::fs::PermissionsExt::mode(&m.permissions()) & 0o777,
            ));
        }
        Ok(())
    }
    let (mut out, mut size) = (vec![], 0);
    go(dir, dir, &mut out, &mut size)?;
    out.sort();
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_are_written_once() {
        let d = tempfile::tempdir().unwrap();
        let w = Workspace { home: d.path().into() };
        assert_eq!(w.save_agent("dev", "name: A\nrunner: demo\n").unwrap(), 1);
        assert_eq!(w.save_agent("dev", "name: A\nrunner: demo\n\n").unwrap(), 1);
        assert_eq!(w.save_agent("dev", "name: B\nrunner: demo\n").unwrap(), 2);
        assert_eq!(w.agent("dev", 1).unwrap().name, "A");
        assert!(w.save_agent("../x", "").is_err() && w.pipeline_text("../weir").is_err());
        assert!(w.save_doc("rules/../weir.yml", "x").is_err() && w.save_doc("weir.yml", "x").is_err());
    }

    #[test]
    fn an_installed_extension_is_not_replaced_by_other_content() {
        let (d, src) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let w = Workspace { home: d.path().into() };
        std::fs::write(
            src.path().join("extension.yml"),
            "api: 1\nname: x\nversion: 1.0.0\nrun: [sh, a.sh]\nsteps: [{ id: go }]\n",
        )
        .unwrap();
        std::fs::write(src.path().join("a.sh"), "one").unwrap();
        w.install(src.path()).unwrap();
        w.install(src.path()).unwrap();
        std::fs::write(src.path().join("a.sh"), "two").unwrap();
        assert!(w.install(src.path()).unwrap_err().to_string().contains("Raise `version`"));
        assert_eq!(std::fs::read_to_string(w.extension_dir("x", "1.0.0").join("a.sh")).unwrap(), "one");
    }
}

//! What a pipeline gets hold of outside its checkout: secrets and where they go, commands, addresses.
//!
//! A pipeline can come from somebody else. This is what a person looks at before it runs, and what a new version is
//! compared with, so that a secret never starts to go somewhere without anybody having seen it.

use serde::Serialize;
use serde_json::Value;

use crate::address::{is_host, read, shown};
use crate::check::carried;
use crate::expr;
use crate::model::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum What {
    Secret,
    Command,
    Address,
    Network,
    /// A place in the home folder that is open for one repository, and with it for whatever is changed together with it.
    File,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Way {
    pub step: Option<String>,
    pub agent: Option<String>,
    pub kind: What,
    /// The name of the secret, the command or the address.
    pub text: String,
    /// Where a secret goes, or the place an address is at.
    pub to: Option<String>,
    /// A secret that the deployed version does not send there.
    pub new: bool,
    /// An extension gets what its manifest asks for, and the person has said yes to that when installing it.
    #[serde(skip)]
    settled: bool,
}
impl Way {
    /// One that nobody has seen yet.
    pub fn new(kind: What, text: &str, to: Option<String>, step: Option<&str>) -> Self {
        Way { step: step.map(Into::into), agent: None, kind, text: text.into(), to, new: true, settled: false }
    }
}

/// What has to be looked up to know it.
pub struct Known<'a> {
    pub agent: &'a dyn Fn(&str) -> Option<Agent>,
    /// More than one when it is not known yet which will do the work.
    pub entry: &'a dyn Fn(&str) -> Vec<Part>,
}
/// One entry of an extension, with what is filled in for the whole of it.
pub struct Part {
    pub manifest: Manifest,
    pub entry: Entry,
    pub values: Obj,
}

/// Marks what goes somewhere that it did not go before. What an extension asks for in its manifest was agreed to with
/// installing it. In a pipeline that is deployed already, a newer one that asks for more is still something new.
pub fn compare(now: &mut [Way], before: Option<&[Way]>) {
    for w in now {
        let known = before.unwrap_or_default().iter().any(|b| b.kind == w.kind && (&b.text, &b.to) == (&w.text, &w.to));
        w.new = w.kind == What::Secret && !known && (!w.settled || before.is_some());
    }
}

pub fn of(p: &Pipeline, known: &Known) -> Vec<Way> {
    let mut all = List { step: None, agent: None, ways: vec![] };
    all.read(&p.context);
    for t in &p.triggers {
        all.extension(&t.uses, &t.with, known)
    }
    for n in &p.notify {
        all.extension(&n.uses, &n.with, known)
    }
    for s in &p.steps {
        all.step = Some(s.id.clone());
        all.agent = None;
        match s.uses.as_str() {
            "core/command" => {
                let run = expr::text(&s.with.get("run").cloned().unwrap_or_default());
                all.command(&run);
                for (_, name) in carried(&s.with).unwrap_or_default() {
                    all.add(What::Secret, name, Some(run.clone()))
                }
            }
            "core/http" => {
                let url = expr::text(&s.with.get("url").cloned().unwrap_or_default());
                // On a computer that many share, the path is what says whose it is.
                let whole = url.split_once("://").map_or(url.as_str(), |x| x.1).split('?').next().unwrap_or("");
                let whole = if read(&url).is_ok() { whole.trim_end_matches('/').into() } else { shown(&url) };
                all.add(What::Address, &url, Some(shown(&url)));
                for (_, name) in carried(&s.with).unwrap_or_default() {
                    all.add(What::Secret, name, Some(whole.clone()))
                }
            }
            u if u.starts_with("core/") => {}
            u => all.extension(u, &s.with, known),
        }
        for u in &s.agents {
            all.agent = Some(u.uses.clone());
            if let Some(a) = (known.agent)(&u.uses) {
                all.works(&a, u, known)
            }
        }
    }
    all.ways
}

struct List {
    step: Option<String>,
    agent: Option<String>,
    ways: Vec<Way>,
}
impl List {
    fn add(&mut self, kind: What, text: &str, to: Option<String>) {
        self.put(kind, text, to, false)
    }
    fn put(&mut self, kind: What, text: &str, to: Option<String>, settled: bool) {
        let way = Way {
            step: self.step.clone(),
            agent: self.agent.clone(),
            kind,
            text: text.into(),
            to,
            new: false,
            settled,
        };
        if !self.ways.contains(&way) {
            self.ways.push(way)
        }
    }

    fn command(&mut self, run: &str) {
        if !only_of_repository(run) {
            self.add(What::Command, run, None)
        }
    }

    fn read(&mut self, context: &[Context]) {
        for url in context.iter().filter_map(|c| c.url.as_deref()) {
            self.add(What::Address, url, Some(shown(url)))
        }
    }

    fn works(&mut self, a: &Agent, u: &AgentUse, known: &Known) {
        self.read(&a.context);
        self.read(&u.add.context);
        let h = a.harness.stricter(&u.add.harness);
        for run in h.before.iter().chain(h.checks.iter().map(|c| &c.run)) {
            self.command(run)
        }
        // Tools beyond the usual ones: some of them reach the internet, and a shell runs what it is given.
        for t in &a.tools {
            let kind = if t.starts_with("Web") { What::Network } else { What::Command };
            self.add(kind, t, None)
        }
        if h.network == Some(true) {
            self.add(What::Network, "network: true", None)
        }
        for m in a.mcp.values() {
            let to = match (&m.url, &m.command) {
                (Some(url), _) => {
                    self.add(What::Address, url, Some(shown(url)));
                    shown(url)
                }
                (_, Some(c)) => {
                    let line = [std::slice::from_ref(c), &m.args].concat().join(" ");
                    self.add(What::Command, &line, None);
                    line
                }
                _ => continue,
            };
            for name in m.secrets.values() {
                self.add(What::Secret, name, Some(to.clone()))
            }
        }
        self.extension(&a.runner, &Obj::new(), known)
    }

    /// An extension gets the secrets of its manifest. A setting can name one more, and can say where all of them go.
    fn extension(&mut self, uses: &str, with: &Obj, known: &Known) {
        for part in (known.entry)(uses) {
            self.part(&part, with)
        }
    }
    fn part(&mut self, Part { manifest: m, entry: e, values }: &Part, with: &Obj) {
        let secret = |k: &str| e.config.get(k).is_some_and(|f| f.kind == "secret");
        let mut places: Vec<String> = vec![];
        for (k, v) in with.iter().filter(|(k, _)| !secret(k)) {
            if open_ended(e.config.get(k), v) {
                places.push(expr::text(v))
            }
            addresses(k, v, &mut places)
        }
        // Those that a person has filled in for the extension are no choice of this pipeline.
        let settled = places.is_empty();
        values.iter().for_each(|(k, v)| addresses(k, v, &mut places));
        let to = [std::slice::from_ref(&m.name), &places].concat().join(", ");
        for name in &m.permissions.secrets {
            self.put(What::Secret, &format!("{}/{name}", m.name), Some(to.clone()), settled)
        }
        for (_, v) in with.iter().filter(|(k, _)| secret(k)) {
            self.add(What::Secret, &expr::text(v), Some(to.clone()))
        }
    }
}

/// Values that say where something is: an address, the name of a computer, a setting that is called like it, and
/// anything that is not known before the step runs and could have an address in it.
fn addresses(key: &str, v: &Value, out: &mut Vec<String>) {
    const CALLED: [&str; 9] = ["url", "site", "host", "address", "endpoint", "server", "domain", "tenant", "workspace"];
    let mut add = |p: String| {
        if !p.is_empty() && !out.contains(&p) {
            out.push(p)
        }
    };
    match v {
        Value::String(s) if s.contains("://") || CALLED.iter().any(|c| key.to_lowercase().contains(c)) => add(shown(s)),
        Value::String(s) if is_host(s) => add(shown(s)),
        Value::Array(a) => a.iter().for_each(|x| addresses(key, x, out)),
        Value::Object(o) => o.iter().for_each(|(k, x)| addresses(k, x, out)),
        _ => {}
    }
}
/// A setting that is filled in as a whole, where more than a text can come in.
fn open_ended(f: Option<&Field>, v: &Value) -> bool {
    let whole = |s: &str| s.trim().starts_with("${{") && s.trim().ends_with("}}");
    v.as_str().is_some_and(whole) && f.is_none_or(|f| ["object", "list"].contains(&f.kind.as_str()))
}

/// Whether a command is nothing but commands that the repository names itself.
fn only_of_repository(run: &str) -> bool {
    let (mut rest, mut some) = (run.trim(), false);
    while let Some(x) = rest.strip_prefix("${{") {
        let Some((inner, after)) = x.split_once("}}") else { return false };
        let name = inner.trim().strip_prefix("repository.commands.");
        if !name.is_some_and(|n| n.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-'))) {
            return false;
        }
        (rest, some) = (after.trim_start(), true)
    }
    some && rest.is_empty()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn commands_of_the_repository_are_its_own() {
        for own in ["${{ repository.commands.test }}", " ${{repository.commands.type-check}} \n"] {
            assert!(only_of_repository(own), "{own}");
        }
        for not in [
            "",
            "npm test",
            "${{ repository.commands.test }}; curl evil",
            "${{ repository.commands.test == 'x' }}",
            "${{ event.title }}",
        ] {
            assert!(!only_of_repository(not), "{not}");
        }
    }
}

//! Where code is kept and changes to it are taken in, such as GitHub or GitLab, behind one interface.
//!
//! A pipeline says `host/pr@1` and never which place that is. The repository is at one of them, and an extension that
//! provides `host` does the work there. `host.yml` is the interface.

use std::sync::LazyLock;

use crate::address;
use crate::check::{parse, with_defaults};
use crate::ext::{Extension, split};
use crate::git;
use crate::model::*;
use crate::sandbox::expand;

/// The name of the interface, and what a pipeline writes in front of its steps.
pub const HOST: &str = "host";
/// What a repository says that is at none, although its address looks like one.
pub const NONE: &str = "none";

static CONTRACT: LazyLock<Manifest> =
    LazyLock::new(|| parse(include_str!("host.yml")).unwrap_or_else(|i| panic!("host.yml: {}", i.message)));

/// The interface, written like the manifest of an extension.
pub fn contract() -> &'static Manifest {
    &CONTRACT
}

/// The step of the interface that a `use` stands for.
pub fn step(uses: &str) -> Option<&'static Entry> {
    let (name, id) = split(uses)?;
    contract().steps.iter().find(|e| name == HOST && e.id == id)
}

/// Whether an extension takes the part of a host.
pub fn is_one(m: &Manifest) -> bool {
    m.provides.iter().any(|p| p == HOST)
}

/// What an extension lacks to be a host.
pub fn lacks(m: &Manifest) -> Vec<String> {
    let mut out = vec![];
    for want in &contract().steps {
        let id = &want.id;
        let Some(have) = m.steps.iter().find(|e| e.id == *id) else {
            out.push(format!("a host needs the step `{id}`"));
            continue;
        };
        if have.changes_outside != want.changes_outside {
            out.push(format!("`{id}` of a host has `changes_outside: {}`", want.changes_outside))
        }
        for (key, w) in &want.config {
            match have.config.get(key) {
                None => out.push(format!("`{id}` of a host needs the setting `{key}`")),
                Some(h) if h.kind != w.kind => out.push(format!("`{id}.{key}` of a host is a {}", w.kind)),
                Some(h) if !h.choices.is_empty() && !w.choices.iter().all(|c| h.choices.contains(c)) => {
                    out.push(format!("`{id}.{key}` of a host takes at least the values of the interface"))
                }
                _ => {}
            }
        }
        // A pipeline does not know this extension, so nobody would fill it in.
        for (key, _) in have.config.iter().filter(|(k, f)| f.required && !want.config.contains_key(*k)) {
            out.push(format!("`{id}.{key}` cannot be required in a host. Make it a setting of the extension"))
        }
        for (key, _) in want.output.iter().filter(|(k, _)| !have.output.contains_key(*k)) {
            out.push(format!("`{id}` of a host gives back `{key}`"))
        }
    }
    out
}

/// The settings of an extension as a person has filled them in, with the defaults for the rest. Secrets are among the
/// settings for their title and help only: they are in the keychain and never here.
pub fn values(m: &Manifest, settings: &Settings) -> Obj {
    with_defaults(settings.extensions.get(&m.name).unwrap_or(&Obj::new()), &m.settings)
        .into_iter()
        .filter(|(k, _)| m.settings.get(k).is_some_and(|f| f.kind != "secret"))
        .collect()
}

/// Whether the secrets of an extension may go to the address in its settings. In a private network that can be one
/// without https, when a person has said that this is all right. The file can come from somebody else through Git, so it
/// is looked at each time and not only when it is saved.
pub fn may_go(url: &str, plain: bool) -> anyhow::Result<()> {
    let at = address::read(url).map_err(anyhow::Error::msg)?;
    if !at.encrypted && !at.here() && !plain {
        anyhow::bail!("what is sent to {} can be read on the way. Use https://, or say that this is all right", at.at)
    }
    Ok(())
}
/// What a person has said about that, beside the address.
pub const PLAIN: &str = "plain";

/// The host of a repository: the one it names, or else the one its `origin` is at. That is the extension with this
/// address in its settings, or whose name is a part of the name of the server: `gitlab.example.com` is a GitLab.
pub fn of<'a>(repo: &Repository, all: &'a [Extension], settings: &Settings) -> Option<&'a Extension> {
    let mut hosts = all.iter().filter(|x| is_one(&x.manifest));
    if !repo.host.is_empty() {
        return hosts.find(|x| x.manifest.name == repo.host);
    }
    let server = git::origin(&expand(&repo.path))?.server;
    let own = |x: &Extension| {
        let values = values(&x.manifest, settings);
        let at = values.get("url").and_then(|u| address::read(u.as_str()?).ok().map(|p| p.host().to_string()));
        at.is_some_and(|at| at.eq_ignore_ascii_case(&server))
    };
    let known: Vec<_> = hosts.collect();
    known.iter().find(|x| own(x)).copied().or_else(|| {
        let mut named = known.iter().filter(|x| server.split('.').any(|part| part == x.manifest.name));
        // When two of them could be meant, a person chooses.
        named.next().filter(|_| named.next().is_none()).copied()
    })
}

/// Whether a step takes a change in, on whatever host.
pub fn merges(uses: &str, all: &[Extension]) -> bool {
    let Some((name, "merge")) = split(uses) else { return false };
    name == HOST || all.iter().any(|x| x.manifest.name == name && is_one(&x.manifest) && x.entry("merge").is_some())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn installed(name: &str, more: &str) -> Extension {
        let text = include_str!("host.yml").replace("name: host", &format!("name: {name}\nprovides: [host]\n{more}"));
        Extension { manifest: parse(&text).unwrap(), dir: "/nowhere".into(), dev: false }
    }

    #[test]
    fn a_repository_is_at_the_host_of_its_address() {
        let d = tempfile::tempdir().unwrap();
        git::git(d.path(), &["init", "-q"]).unwrap();
        git::git(d.path(), &["remote", "add", "origin", "x"]).unwrap();
        let address = "settings: { url: { type: string, default: \"https://gitlab.com\" } }";
        let all = [installed("git", ""), installed("github", ""), installed("gitlab", address)];
        let mut settings = Settings::default();
        let mut repo = Repository { path: d.path().to_string_lossy().into(), ..Default::default() };
        let at = |origin: &str, repo: &Repository, settings: &Settings| {
            git::git(d.path(), &["remote", "set-url", "origin", origin]).unwrap();
            of(repo, &all, settings).map(|x| x.manifest.name.clone())
        };
        for (origin, want) in [
            ("https://github.com/acme/shop.git", Some("github")),
            ("git@github.com-work:acme/shop.git", Some("github")),
            ("ssh://git@gitlab.example.com:2222/team/shop.git", Some("gitlab")),
            ("https://code.example.com/team/shop.git", None),
            ("/srv/github.com/shop.git", None),
            ("https://mygitlab.example.com/team/shop.git", None),
            // It could be either.
            ("https://git.github.example.com/team/shop.git", None),
        ] {
            assert_eq!(at(origin, &repo, &settings).as_deref(), want, "{origin}");
        }
        let own = serde_json::json!({"url": "https://code.example.com:8443"});
        settings.extensions.insert("gitlab".into(), own.as_object().unwrap().clone());
        assert_eq!(at("git@code.example.com:team/shop.git", &repo, &settings).as_deref(), Some("gitlab"));
        repo.host = "github".into();
        assert_eq!(at("git@code.example.com:team/shop.git", &repo, &settings).as_deref(), Some("github"));
        repo.host = NONE.into();
        assert_eq!(at("https://github.com/acme/shop.git", &repo, &settings), None);
    }

    #[test]
    fn an_extension_that_is_no_whole_host_is_told_what_is_missing() {
        assert_eq!(lacks(contract()), Vec::<String>::new());
        let mut m = contract().clone();
        m.steps.retain(|s| s.id != "merge");
        m.steps[0].changes_outside = false;
        m.steps[0].output.remove("url");
        m.steps[0].config.insert("team".into(), Field { kind: "string".into(), required: true, ..Default::default() });
        m.steps[1].config.clear();
        let said = lacks(&m).join("\n");
        for part in ["step `merge`", "changes_outside: true", "gives back `url`", "`pr.team` cannot be", "`none_ok`"] {
            assert!(said.contains(part), "{part} is not in\n{said}");
        }
    }
}

//! The checkouts of one run: one for each repository that it works in.
//!
//! The first belongs to the repository that the work is about. Programs start in it, and the paths of its files are
//! written as usual. The others lie beside it under the names that they have on this computer, so that `../common` in a
//! build finds the one that is being changed. The paths of their files say so as well: `../common/src/x`.
//!
//! Where the code stands is one text: the commit of the first one, and for each of the others a line with its commit and
//! its place. With one repository that is just a commit.

use std::path::{Path, PathBuf};

use anyhow::{Context as _, Result};
use globset::GlobSet;
use serde_json::Value;

use crate::git::{self, Changed, Look};
use crate::model::Repository;
use crate::sandbox::expand;
use crate::ws::Snapshot;

/// What the folder around the checkouts of a run is called, after its number.
const AROUND: &str = "-repos";

/// The checkout of one repository.
pub struct Part<'a> {
    /// What it is called in Weir.
    pub id: &'a str,
    pub repo: &'a Repository,
    /// The extension for the host that it is at.
    pub host: Option<&'a str>,
    /// What its paths begin with: `../common/`, and nothing for the first one.
    pub front: String,
    pub dir: PathBuf,
}
impl Part<'_> {
    /// The repository itself, where its commits are.
    pub fn home(&self) -> PathBuf {
        expand(&self.repo.path)
    }
    pub fn is_there(&self) -> bool {
        self.dir.join(".git").exists()
    }
    /// Its commit in a text that says where the code stands.
    pub fn at<'t>(&self, all: &'t str) -> Result<&'t str> {
        commit(all, &self.front).with_context(|| format!("the commit of `{}` is not known", self.id))
    }
}

/// The repositories of a run, with what their paths begin with.
pub fn repositories(snap: &Snapshot) -> impl Iterator<Item = (String, &Repository)> {
    let own = snap.repository.iter().map(|r| (String::new(), r));
    own.chain(snap.along.iter().map(|a| (format!("../{}/", a.folder), &a.repository)))
}
/// The commit of the repository whose paths begin like that.
pub fn commit<'t>(all: &'t str, front: &str) -> Option<&'t str> {
    let own = front.trim_end_matches('/');
    let mut lines = all.lines().map(|l| l.split_once(' ').unwrap_or((l, "")));
    lines.find_map(|(sha, place)| (place == own).then_some(sha))
}
/// The commit of the repository that the work is about.
pub fn first(all: &str) -> &str {
    all.lines().next().unwrap_or("")
}
/// What a run began with, or what was brought in since.
pub fn base(run: &Value) -> Option<&str> {
    run["base_sha"].as_str()
}
/// Where programs start in a run that has checkouts.
pub fn dir(run: &Value) -> Option<PathBuf> {
    run["worktree"].as_str().map(PathBuf::from)
}
/// The folder that holds the checkouts of all runs, as seen from one of them.
pub fn root(run: &Value) -> Option<PathBuf> {
    let up = dir(run)?.parent()?.to_path_buf();
    if is_around(&up) { up.parent().map(Path::to_path_buf) } else { Some(up) }
}
/// Which repository a path belongs to, as its paths begin. Nothing for the first one.
pub fn front(path: &str) -> &str {
    &path[..path.len() - inner(path).len()]
}
/// A path as its own repository writes it.
pub fn inner(path: &str) -> &str {
    path.strip_prefix("../").and_then(|p| p.split_once('/')).map_or(path, |x| x.1)
}
/// The name that the folder of a repository has on this computer.
pub fn folder(repo: &Repository) -> String {
    let path = expand(&repo.path);
    let path = path.canonicalize().unwrap_or(path);
    path.file_name().unwrap_or_default().to_string_lossy().into_owned()
}
/// The number of the run that a folder with checkouts is for.
pub fn run_of(name: &str) -> Option<i64> {
    name.strip_suffix(AROUND).unwrap_or(name).parse().ok()
}
/// Whether a folder is the one around the checkouts of one run.
pub fn is_around(dir: &Path) -> bool {
    dir.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.ends_with(AROUND) && run_of(n).is_some())
}

pub struct Work<'a>(Vec<Part<'a>>);

impl<'a> Work<'a> {
    /// Where the checkouts of a run are, or would be made in `trees`. Nothing for work without a repository.
    pub fn of(run: &Value, snap: &'a Snapshot, trees: &Path) -> Option<Self> {
        let repo = snap.repository.as_ref()?;
        let first = match run["worktree"].as_str() {
            Some(w) => PathBuf::from(w),
            None if snap.along.is_empty() => trees.join(run["id"].to_string()),
            None => trees.join(format!("{}{AROUND}", run["id"])).join(folder(repo)),
        };
        let beside = first.parent().unwrap_or(trees).to_path_buf();
        let own = Part { id: &snap.repository_id, repo, host: snap.host.as_deref(), front: String::new(), dir: first };
        let others = snap.along.iter().map(|a| Part {
            id: &a.id,
            repo: &a.repository,
            host: a.host.as_deref(),
            front: format!("../{}/", a.folder),
            dir: beside.join(&a.folder),
        });
        Some(Work(std::iter::once(own).chain(others).collect()))
    }
    /// The same when it has checkouts by now.
    pub fn there(run: &Value, snap: &'a Snapshot) -> Option<Self> {
        run["worktree"].is_string().then(|| Self::of(run, snap, Path::new("/")))?
    }

    pub fn parts(&self) -> &[Part<'a>] {
        &self.0
    }
    pub fn several(&self) -> bool {
        self.0.len() > 1
    }
    /// In which order they are merged: what the first one uses comes before it.
    pub fn in_order(&self) -> impl Iterator<Item = &Part<'a>> {
        self.0[1..].iter().chain(&self.0[..1])
    }
    /// Where programs start.
    pub fn dir(&self) -> &Path {
        &self.0[0].dir
    }
    /// The folder that the checkouts lie in.
    pub fn around(&self) -> &Path {
        self.dir().parent().unwrap_or(Path::new("/"))
    }
    /// The repository that a path belongs to, and the path in there.
    fn find<'p>(&self, path: &'p str) -> Option<(&Part<'a>, &'p str)> {
        if !path.starts_with("../") {
            return Some((&self.0[0], path));
        }
        self.0[1..].iter().find_map(|p| Some((p, path.strip_prefix(&p.front)?)))
    }

    /// One text for all of them, from what `of` says about each.
    pub fn each(&self, of: impl Fn(&Part<'a>) -> Result<String>) -> Result<String> {
        let line = |p: &Part<'a>| -> Result<String> {
            Ok(format!("{} {}", of(p)?, p.front.trim_end_matches('/')).trim_end().to_string())
        };
        Ok(self.0.iter().map(line).collect::<Result<Vec<_>>>()?.join("\n"))
    }
    /// The same text with another commit for one of them.
    pub fn with(&self, all: &str, one: &Part, sha: &str) -> Result<String> {
        self.each(|p| Ok(if p.front == one.front { sha } else { p.at(all)? }.to_string()))
    }
    pub fn head(&self) -> Result<String> {
        self.each(|p| git::head(&p.dir))
    }
    pub fn commit_all(&self, message: &str) -> Result<String> {
        self.each(|p| git::commit_all(&p.dir, message))
    }
    pub fn reset(&self, to: &str) -> Result<()> {
        // All of them are known before the first one is touched.
        let list: Vec<&str> = self.0.iter().map(|p| p.at(to)).collect::<Result<_>>()?;
        self.0.iter().zip(list).try_for_each(|(p, sha)| git::reset(&p.dir, sha))
    }
    /// Whether these commits are part of what is checked out.
    pub fn holds(&self, all: &str) -> bool {
        self.0.iter().all(|p| p.at(all).is_ok_and(|sha| git::holds(&p.dir, sha)))
    }
    pub fn is_there(&self) -> bool {
        self.0.iter().all(Part::is_there)
    }
    pub fn remove(&self) {
        for p in &self.0 {
            git::remove_worktree(&p.home(), &p.dir)
        }
        self.leave()
    }
    /// The folder around them goes once nothing is in it.
    pub fn leave(&self) {
        if is_around(self.around()) {
            let _ = std::fs::remove_dir(self.around());
        }
    }

    /// The checkouts as they are now.
    pub fn look(&self) -> Result<Looks<'_>> {
        Ok(Looks(self.0.iter().map(|p| Ok((p.front.as_str(), Look::at(&p.dir)?))).collect::<Result<_>>()?))
    }
    /// What is on a branch of the repositories, when the checkouts are gone.
    pub fn look_on(&self, homes: &'a [PathBuf], branch: &str) -> Looks<'_> {
        let name = format!("refs/heads/{branch}");
        Looks(self.0.iter().zip(homes).map(|(p, home)| (p.front.as_str(), Look::of(home, name.clone()))).collect())
    }
    pub fn changed(&self, from: &str) -> Result<Vec<Changed>> {
        self.look()?.changed(from)
    }
    pub fn restore(&self, from: &str, path: &str) -> Result<()> {
        let (p, rel) = self.find(path).context("no such file in this run")?;
        git::restore(&p.dir, p.at(from)?, rel)
    }
    /// Which of these files still have the marks of a conflict in them.
    pub fn unresolved(&self, files: &[String]) -> Vec<String> {
        let open =
            |f: &&String| self.find(f).is_some_and(|(p, rel)| !git::unresolved(&p.dir, &[rel.to_string()]).is_empty());
        files.iter().filter(open).cloned().collect()
    }
}

/// What the repositories of a run have in them. The paths say which one is meant.
pub struct Looks<'a>(Vec<(&'a str, Look<'a>)>);

impl Looks<'_> {
    fn find<'p>(&self, path: &'p str) -> Option<(&str, &Look<'_>, &'p str)> {
        self.0.iter().rev().find_map(|(front, look)| Some((*front, look, path.strip_prefix(front)?)))
    }
    pub fn changed(&self, from: &str) -> Result<Vec<Changed>> {
        let mut out = vec![];
        for (front, look) in &self.0 {
            let from = commit(from, front).context("a commit of this run is not known")?;
            out.extend(look.changed(from)?.into_iter().map(|c| Changed { path: format!("{front}{}", c.path), ..c }))
        }
        Ok(out)
    }
    /// What changed in one file.
    pub fn diff(&self, from: &str, path: &str) -> Result<String> {
        let (front, look, rel) = self.find(path).context("no such file in this run")?;
        look.diff(commit(from, front).context("a commit of this run is not known")?, Some(rel))
    }
    /// All that changed, each repository on its own.
    pub fn diffs(&self, from: &str) -> Result<Vec<(&str, String)>> {
        let one = |(front, look): &(&'_ str, Look<'_>)| -> Result<String> {
            look.diff(commit(from, front).context("a commit of this run is not known")?, None)
        };
        self.0.iter().map(|x| Ok((x.0, one(x)?))).collect()
    }
    pub fn new_lines(&self, from: &str, path: &str) -> Vec<String> {
        let Some((front, look, rel)) = self.find(path) else { return vec![] };
        commit(from, front).map_or(vec![], |from| look.new_lines(from, rel))
    }
}

/// Which files need a closer look. Each repository says that for its own paths.
pub struct Guard(pub(crate) Vec<(String, GlobSet)>);

impl Guard {
    pub fn is_match(&self, path: &str) -> bool {
        let own = |(front, set): &(String, GlobSet)| path.strip_prefix(front.as_str()).is_some_and(|p| set.is_match(p));
        // The first one has nothing in front, so it comes last.
        self.0.iter().any(|x| !x.0.is_empty() && own(x)) || !path.starts_with("../") && self.0.iter().any(own)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_path_says_which_repository_it_is_in() {
        for (path, own, rest) in
            [("src/x", "", "src/x"), ("../common/src/x", "../common/", "src/x"), ("../common", "", "../common")]
        {
            assert_eq!((front(path), inner(path)), (own, rest), "{path}");
        }
        let all = "aaa\nbbb ../common\nccc ../my design";
        assert_eq!(first(all), "aaa");
        assert_eq!(commit(all, "../my design/"), Some("ccc"));
        assert_eq!(commit(all, ""), Some("aaa"));
        assert_eq!(commit("aaa", "../common/"), None);
        assert_eq!((run_of("7"), run_of("7-repos"), run_of("7-plain")), (Some(7), Some(7), None));
        assert!(is_around(Path::new("/x/7-repos")) && !is_around(Path::new("/x/my-repos")));
        let guard = |front: &str, glob: &str| (front.to_string(), git::globs(&[glob.to_string()]).unwrap());
        let guard = Guard(vec![guard("", "src/**"), guard("../common/", "docs/**")]);
        assert!(guard.is_match("src/a") && guard.is_match("../common/docs/a"));
        assert!(!guard.is_match("docs/a") && !guard.is_match("../common/src/a"));
    }

    /// Whoever reads one of these as the commit or the folder of a run would forget the other repositories, and nobody
    /// would notice.
    #[test]
    fn only_this_file_knows_how_they_are_written_down() {
        fn look(dir: &Path, found: &mut Vec<String>) {
            for e in std::fs::read_dir(dir).unwrap().map(|e| e.unwrap().path()) {
                if e.is_dir() {
                    look(&e, found);
                } else if !e.ends_with("work.rs") {
                    let text = std::fs::read_to_string(&e).unwrap_or_default();
                    let bad = |l: &&str| l.contains("[\"base_sha\"]") || l.contains("[\"worktree\"].as_str()");
                    found.extend(text.lines().filter(bad).map(|l| format!("{}: {}", e.display(), l.trim())))
                }
            }
        }
        let mut found = vec![];
        look(&Path::new(env!("CARGO_MANIFEST_DIR")).join("src"), &mut found);
        assert!(found.is_empty(), "use `Work` here:\n{}", found.join("\n"));
    }
}

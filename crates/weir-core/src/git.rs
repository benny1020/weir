//! Git, always called with an argument list and never through a shell.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use anyhow::{Context, Result, bail};
use globset::{Glob, GlobSet, GlobSetBuilder};
use serde::Serialize;

use crate::proc::path_var;

pub fn git(dir: &Path, args: &[&str]) -> Result<String> {
    let out = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(["-c", "core.quotePath=false", "-c", "core.hooksPath=/dev/null", "-c", "core.fsmonitor=false"])
        .args(args)
        .env("PATH", path_var())
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_OPTIONAL_LOCKS", "0")
        .stdin(Stdio::null())
        .output()
        .context("git is not installed")?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr);
        bail!("git {}: {}", args.first().unwrap_or(&""), err.trim().lines().last().unwrap_or("failed"));
    }
    Ok(String::from_utf8_lossy(&out.stdout).trim_end_matches('\n').to_string())
}

pub fn head(dir: &Path) -> Result<String> {
    git(dir, &["rev-parse", "HEAD"])
}

/// Only ASCII letters and digits from the title; the run number keeps it unique.
pub fn branch(run: i64, title: &str) -> String {
    let mut slug = String::new();
    for c in title.chars() {
        if c.is_ascii_alphanumeric() {
            slug.push(c.to_ascii_lowercase())
        } else if !slug.is_empty() && !slug.ends_with('-') {
            slug.push('-')
        }
        if slug.len() >= 40 {
            break;
        }
    }
    let slug = slug.trim_matches('-');
    // Digits alone, left over from a title in another alphabet, say nothing.
    if !slug.contains(|c: char| c.is_ascii_alphabetic()) { format!("weir/{run}") } else { format!("weir/{run}-{slug}") }
}

/// The commit a run starts from: the remote's copy of the base branch when there is one.
pub fn base(repo: &Path, name: &str) -> Result<String> {
    let remote = git(repo, &["remote"]).unwrap_or_default();
    if remote.lines().any(|r| r == "origin") {
        let _ = git(repo, &["fetch", "--quiet", "origin", name]);
    }
    git(repo, &["rev-parse", "--verify", "--quiet", &format!("refs/remotes/origin/{name}^{{commit}}")])
        .or_else(|_| git(repo, &["rev-parse", "--verify", "--quiet", &format!("refs/heads/{name}^{{commit}}")]))
        .with_context(|| format!("branch `{name}` does not exist in {}", repo.display()))
}

pub fn add_worktree(repo: &Path, dir: &Path, branch: &str, sha: &str) -> Result<()> {
    if let Some(p) = dir.parent() {
        std::fs::create_dir_all(p)?;
    }
    git(repo, &["worktree", "prune"])?;
    git(repo, &["worktree", "add", "--quiet", "-B", branch, "--", &dir.to_string_lossy(), sha]).map(drop)
}

pub fn remove_worktree(repo: &Path, dir: &Path) {
    let _ = git(repo, &["worktree", "remove", "--force", &dir.to_string_lossy()]);
}

/// Back to exactly how the tree was at `sha`, dropping whatever a stopped step left.
pub fn reset(dir: &Path, sha: &str) -> Result<()> {
    git(dir, &["reset", "--hard", "--quiet", sha])?;
    git(dir, &["clean", "-fdq"]).map(drop)
}

/// Commit everything. Returns the new head, or the old one when nothing changed.
pub fn commit_all(dir: &Path, message: &str) -> Result<String> {
    git(dir, &["add", "-A"])?;
    if git(dir, &["diff", "--cached", "--quiet"]).is_ok() {
        return head(dir);
    }
    let who = git(dir, &["config", "user.email"]).unwrap_or_default();
    let mut args = vec![];
    if who.is_empty() {
        args.extend(["-c", "user.name=Weir", "-c", "user.email=weir@localhost"])
    }
    args.extend(["commit", "--quiet", "--no-verify", "-m", message]);
    git(dir, &args)?;
    head(dir)
}

#[derive(Debug, Clone, Default, Serialize, PartialEq)]
pub struct Changed {
    pub path: String,
    pub added: u32,
    pub removed: u32,
    pub kind: String,
}

/// Files that differ between `from` and the working tree, new files included.
pub fn changed(dir: &Path, from: &str) -> Result<Vec<Changed>> {
    git(dir, &["add", "-A", "-N"])?;
    let kinds = git(dir, &["diff", "--no-renames", "--name-status", "-z", from])?;
    let mut kinds_of = std::collections::HashMap::new();
    let mut it = kinds.split('\0');
    while let (Some(k), Some(p)) = (it.next(), it.next()) {
        kinds_of.insert(
            p.to_string(),
            match k {
                "A" => "add",
                "D" => "delete",
                _ => "modify",
            },
        );
    }
    Ok(git(dir, &["diff", "--no-renames", "--numstat", "-z", from])?
        .split('\0')
        .filter_map(|l| {
            let mut f = l.splitn(3, '\t');
            let (a, r, p) = (f.next()?, f.next()?, f.next()?);
            Some(Changed {
                path: p.into(),
                added: a.parse().unwrap_or(0),
                removed: r.parse().unwrap_or(0),
                kind: kinds_of.get(p).copied().unwrap_or("modify").into(),
            })
        })
        .collect())
}

pub fn diff(dir: &Path, from: &str, path: &str) -> Result<String> {
    git(dir, &["diff", "--no-renames", "--no-color", "-U4", from, "--", path])
}

/// Undo what was done to one file since `from`.
pub fn restore(dir: &Path, from: &str, path: &str) -> Result<()> {
    if git(dir, &["cat-file", "-e", &format!("{from}:{path}")]).is_ok() {
        return git(dir, &["checkout", "--quiet", from, "--", path]).map(drop);
    }
    let _ = git(dir, &["rm", "--cached", "--quiet", "--force", "--", path]);
    if let Some(p) = inside(dir, path) {
        let _ = std::fs::remove_file(p);
    }
    Ok(())
}

/// `owner/name` when the remote is on GitHub.
pub fn github(repo: &Path) -> Option<String> {
    let url = git(repo, &["remote", "get-url", "origin"]).ok()?;
    let rest = url
        .split_once("github.com")
        .or_else(|| url.split_once("github."))?
        .1
        .trim_start_matches(|c: char| c != '/' && c != ':')
        .trim_start_matches(['/', ':']);
    let mut p = rest.trim_end_matches('/').trim_end_matches(".git").split('/');
    Some(format!("{}/{}", p.next()?, p.next()?))
}

pub fn show(repo: &Path, sha: &str, path: &str) -> Option<String> {
    git(repo, &["show", &format!("{sha}:{path}")]).ok()
}

pub fn globs(list: &[String]) -> Result<GlobSet> {
    let mut b = GlobSetBuilder::new();
    for g in list {
        b.add(Glob::new(g)?);
        if let Some(d) = g.strip_suffix('/') {
            b.add(Glob::new(&format!("{d}/**"))?);
        }
    }
    Ok(b.build()?)
}

/// A path under `root`, or nothing if it would leave it, through `..` or a link.
pub fn inside(root: &Path, rel: &str) -> Option<PathBuf> {
    use std::path::Component::*;
    let mut out = root.canonicalize().ok()?;
    let top = out.clone();
    for c in Path::new(rel).components() {
        match c {
            Normal(n) if n != ".git" => {
                out.push(n);
                if let Ok(real) = out.canonicalize() {
                    if !real.starts_with(&top) {
                        return None;
                    }
                    out = real
                } else if out.is_symlink() {
                    return None;
                }
            }
            CurDir => {}
            _ => return None,
        }
    }
    (out != top).then_some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    pub fn repo() -> tempfile::TempDir {
        let d = tempfile::tempdir().unwrap();
        git(d.path(), &["init", "-q", "-b", "main"]).unwrap();
        std::fs::write(d.path().join("a.txt"), "one\n").unwrap();
        commit_all(d.path(), "init").unwrap();
        d
    }

    #[test]
    fn branch_names_are_safe_for_any_title() {
        assert_eq!(branch(7, "Fix: login & session expiry"), "weir/7-fix-login-session-expiry");
        assert_eq!(branch(7, "주문 취소 사유"), "weir/7");
        assert_eq!(branch(7, "--upload-pack=x ../../etc"), "weir/7-upload-pack-x-etc");
    }

    #[test]
    fn paths_cannot_leave_the_folder() {
        let d = repo();
        std::os::unix::fs::symlink("/tmp", d.path().join("out")).unwrap();
        for bad in ["../x", "/etc/passwd", "a/../../x", "out/x", ".git/config", ""] {
            assert!(inside(d.path(), bad).is_none(), "{bad}");
        }
        assert!(inside(d.path(), "docs/plans/1.md").unwrap().ends_with("docs/plans/1.md"));
    }

    #[test]
    fn a_worktree_is_separate_and_can_be_reset() {
        let (d, w) = (repo(), tempfile::tempdir().unwrap());
        let (sha, tree) = (base(d.path(), "main").unwrap(), w.path().join("w"));
        add_worktree(d.path(), &tree, "weir/1", &sha).unwrap();
        std::fs::write(tree.join("a.txt"), "two\nthree\n").unwrap();
        std::fs::write(tree.join("새 파일.txt"), "x\n").unwrap();
        let c = changed(&tree, &sha).unwrap();
        assert_eq!(
            c.iter().map(|c| (c.path.as_str(), c.added, c.removed, c.kind.as_str())).collect::<Vec<_>>(),
            [("a.txt", 2, 1, "modify"), ("새 파일.txt", 1, 0, "add")]
        );
        restore(&tree, &sha, "새 파일.txt").unwrap();
        assert_eq!(changed(&tree, &sha).unwrap().len(), 1);
        let new = commit_all(&tree, "step").unwrap();
        assert_ne!(new, sha);
        reset(&tree, &sha).unwrap();
        assert_eq!(std::fs::read_to_string(tree.join("a.txt")).unwrap(), "one\n");
        assert_eq!(head(d.path()).unwrap(), sha, "the user's own checkout moved");
        assert!(base(d.path(), "nope").is_err());
    }
}

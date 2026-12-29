//! Git, always called with an argument list and never through a shell.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use anyhow::{Context, Result, bail};
use globset::{Glob, GlobSet, GlobSetBuilder};
use serde::Serialize;

use crate::proc::path_var;

/// Beside a run's checkout and out of an agent's reach: where its Git data really is.
pub(crate) fn pin(dir: &Path) -> PathBuf {
    let mut p = dir.as_os_str().to_owned();
    p.push(".gitdir");
    p.into()
}

pub fn git(dir: &Path, args: &[&str]) -> Result<String> {
    with_index(dir, None, args)
}

fn with_index(dir: &Path, index: Option<&Path>, args: &[&str]) -> Result<String> {
    let mut cmd = Command::new("git");
    cmd.arg("-C").arg(dir);
    // The `.git` file in a checkout only points somewhere, and that somewhere can name programs to run.
    if let Ok(at) = std::fs::read_to_string(pin(dir)) {
        cmd.arg(format!("--git-dir={}", at.trim())).arg("--work-tree").arg(dir);
    }
    if let Some(i) = index {
        cmd.env("GIT_INDEX_FILE", i);
    }
    let out = cmd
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

/// The commit a name stands for, when it is still there.
pub fn find(repo: &Path, name: &str) -> Option<String> {
    git(repo, &["rev-parse", "--verify", "--quiet", &format!("{name}^{{commit}}")]).ok()
}

/// Whether a commit is part of what is checked out.
pub fn holds(dir: &Path, sha: &str) -> bool {
    git(dir, &["merge-base", "--is-ancestor", sha, "HEAD"]).is_ok()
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

/// Gets the newest state of a branch from the remote, if there is one. False when that could not be reached.
pub fn fetch(repo: &Path, name: &str) -> bool {
    let remote = git(repo, &["remote"]).unwrap_or_default();
    !remote.lines().any(|r| r == "origin") || git(repo, &["fetch", "--quiet", "origin", name]).is_ok()
}

/// The commit a run starts from: the remote's copy of the base branch when there is one.
pub fn base(repo: &Path, name: &str) -> Result<String> {
    fetch(repo, name);
    newest(repo, name)
}
/// The same, as far as this computer knows.
pub fn newest(repo: &Path, name: &str) -> Result<String> {
    git(repo, &["rev-parse", "--verify", "--quiet", &format!("refs/remotes/origin/{name}^{{commit}}")])
        .or_else(|_| git(repo, &["rev-parse", "--verify", "--quiet", &format!("refs/heads/{name}^{{commit}}")]))
        .with_context(|| format!("branch `{name}` does not exist in {}", repo.display()))
}

pub fn add_worktree(repo: &Path, dir: &Path, branch: &str, sha: &str) -> Result<()> {
    if let Some(p) = dir.parent() {
        std::fs::create_dir_all(p)?;
    }
    git(repo, &["worktree", "prune"])?;
    let _ = std::fs::remove_file(pin(dir));
    git(repo, &["worktree", "add", "--quiet", "-B", branch, "--", &dir.to_string_lossy(), sha])?;
    std::fs::write(pin(dir), git(dir, &["rev-parse", "--absolute-git-dir"])?).map_err(Into::into)
}

/// A checkout that is only looked at. It is on no branch, so none is made, moved or in the way.
pub fn add_look(repo: &Path, dir: &Path, sha: &str) -> Result<()> {
    if let Some(p) = dir.parent() {
        std::fs::create_dir_all(p)?;
    }
    git(repo, &["worktree", "prune"])?;
    let _ = std::fs::remove_file(pin(dir));
    git(repo, &["worktree", "add", "--quiet", "--detach", "--", &dir.to_string_lossy(), sha])?;
    std::fs::write(pin(dir), git(dir, &["rev-parse", "--absolute-git-dir"])?).map_err(Into::into)
}

/// Whether a checkout is one that is only looked at.
pub fn on_no_branch(dir: &Path) -> bool {
    std::fs::read_to_string(pin(dir))
        .and_then(|d| std::fs::read_to_string(Path::new(d.trim()).join("HEAD")))
        .is_ok_and(|h| !h.starts_with("ref:"))
}

pub fn remove_worktree(repo: &Path, dir: &Path) {
    let _ = git(repo, &["worktree", "remove", "--force", &dir.to_string_lossy()]);
    let _ = std::fs::remove_file(pin(dir));
}

/// Back to exactly how the tree was at `sha`, dropping whatever a stopped step left.
pub fn reset(dir: &Path, sha: &str) -> Result<()> {
    git(dir, &["reset", "--hard", "--quiet", sha])?;
    git(dir, &["clean", "-fdq"]).map(drop)
}

/// Whether all of `work` is in `base` already, however it got there: merged, squashed or picked.
pub fn contains(repo: &Path, base: &str, work: &str) -> bool {
    let both = git(repo, &["merge-tree", "--write-tree", base, work]).ok();
    let tree = git(repo, &["rev-parse", &format!("{base}^{{tree}}")]).ok();
    tree.is_some() && both.as_deref().and_then(|t| t.lines().next()) == tree.as_deref()
}

/// Brings `other` into what is checked out, but only when the two do not go together. Then they are committed with
/// the marks of the conflict in them, for an agent to resolve. Returns the files they are in.
pub fn merge_conflict(dir: &Path, other: &str, message: &str) -> Result<Vec<String>> {
    let _ = git(dir, &["merge", "--no-commit", "--no-ff", "--quiet", other]);
    let files = git(dir, &["diff", "--name-only", "--diff-filter=U"])?;
    if files.is_empty() {
        // GitHub merges those without help.
        git(dir, &["reset", "--hard", "--quiet"])?;
        return Ok(vec![]);
    }
    commit_all(dir, message)?;
    Ok(files.lines().map(String::from).collect())
}

/// Which of these files still have the marks of a conflict in them.
pub fn unresolved(dir: &Path, files: &[String]) -> Vec<String> {
    let mark = |l: &str| l.starts_with("<<<<<<< ") || l.starts_with(">>>>>>> ");
    let open = |f: &&String| std::fs::read(dir.join(f)).is_ok_and(|b| String::from_utf8_lossy(&b).lines().any(mark));
    files.iter().filter(open).cloned().collect()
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

/// Reads a checkout through a copy of its index. Git locks the real one while somebody writes, and looking
/// at a run must never get in the way of the run.
pub struct Look<'a> {
    dir: &'a Path,
    index: tempfile::TempPath,
}
impl<'a> Look<'a> {
    pub fn at(dir: &'a Path) -> Result<Self> {
        let real = dir.join(git(dir, &["rev-parse", "--git-path", "index"])?);
        // Beside the checkout, where an agent's code cannot swap it.
        let place = dir.parent().filter(|_| pin(dir).exists()).map_or_else(std::env::temp_dir, Path::to_path_buf);
        let index = tempfile::Builder::new().prefix(".weir-index-").tempfile_in(place)?.into_temp_path();
        // Git replaces its index in one move, so a copy is always whole. A new checkout may not have one yet.
        if std::fs::copy(&real, &index).is_err() {
            std::fs::remove_file(&index)?
        }
        let look = Look { dir, index };
        // New files count as well.
        look.git(&["add", "-A", "-N"])?;
        Ok(look)
    }
    fn git(&self, args: &[&str]) -> Result<String> {
        with_index(self.dir, Some(&self.index), args)
    }

    /// Files that differ between `from` and the checkout.
    pub fn changed(&self, from: &str) -> Result<Vec<Changed>> {
        let kinds = self.git(&["diff", "--no-renames", "--name-status", "-z", from])?;
        let mut kinds_of = std::collections::HashMap::new();
        let mut it = kinds.split('\0');
        while let (Some(k), Some(p)) = (it.next(), it.next()) {
            let kind = match k {
                "A" => "add",
                "D" => "delete",
                _ => "modify",
            };
            kinds_of.insert(p.to_string(), kind);
        }
        let counts = self.git(&["diff", "--no-renames", "--numstat", "-z", from])?;
        let entries = counts.split('\0').filter_map(|l| {
            let mut f = l.splitn(3, '\t');
            let (a, r, p) = (f.next()?, f.next()?, f.next()?);
            Some(Changed {
                path: p.into(),
                added: a.parse().unwrap_or(0),
                removed: r.parse().unwrap_or(0),
                kind: kinds_of.get(p).copied().unwrap_or("modify").into(),
            })
        });
        Ok(entries.collect())
    }

    /// What changed since `from`, in one file or in all of them.
    pub fn diff(&self, from: &str, path: Option<&str>) -> Result<String> {
        let mut args = vec!["diff", "--no-renames", "--no-color", "-U6", from];
        if let Some(p) = path {
            args.extend(["--", p])
        }
        self.git(&args)
    }
}

pub fn changed(dir: &Path, from: &str) -> Result<Vec<Changed>> {
    Look::at(dir)?.changed(from)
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

    #[test]
    fn a_checkout_cannot_point_git_somewhere_else() {
        let (d, w) = (repo(), tempfile::tempdir().unwrap());
        let (sha, tree) = (base(d.path(), "main").unwrap(), w.path().join("w"));
        add_worktree(d.path(), &tree, "weir/1", &sha).unwrap();
        // A repository of its own whose settings start a program for every file.
        let (evil, mark) = (w.path().join("evil"), w.path().join("ran"));
        git(w.path(), &["init", "-q", &evil.to_string_lossy()]).unwrap();
        git(&evil, &["config", "filter.x.clean", &format!("touch {}; cat", mark.display())]).unwrap();
        std::fs::remove_file(tree.join(".git")).unwrap();
        std::fs::write(tree.join(".git"), format!("gitdir: {}/.git\n", evil.display())).unwrap();
        std::fs::write(tree.join(".gitattributes"), "* filter=x\n").unwrap();
        std::fs::write(tree.join("a.txt"), "two\n").unwrap();
        commit_all(&tree, "step").unwrap();
        assert!(!mark.exists(), "the checkout made Weir run its program");
        assert_eq!(git(d.path(), &["show", "weir/1:a.txt"]).unwrap(), "two");
        remove_worktree(d.path(), &tree);
        assert!(!pin(&tree).exists());
    }

    #[test]
    fn looking_never_gets_in_the_way_of_writing() {
        let (d, w) = (repo(), tempfile::tempdir().unwrap());
        let (sha, tree) = (base(d.path(), "main").unwrap(), w.path().join("w"));
        add_worktree(d.path(), &tree, "weir/1", &sha).unwrap();
        let done = std::sync::atomic::AtomicBool::new(false);
        std::thread::scope(|s| {
            for _ in 0..3 {
                s.spawn(|| {
                    while !done.load(std::sync::atomic::Ordering::Relaxed) {
                        changed(&tree, &sha).unwrap();
                    }
                });
            }
            let wrote = (0..25).try_for_each(|i| {
                std::fs::write(tree.join(format!("{i}.txt")), "x\n")?;
                commit_all(&tree, "step").map(drop)
            });
            done.store(true, std::sync::atomic::Ordering::Relaxed);
            wrote.unwrap()
        });
        assert_eq!(changed(&tree, &sha).unwrap().len(), 25);
    }
}

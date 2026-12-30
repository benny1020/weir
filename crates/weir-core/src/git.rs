//! Git, always called with an argument list and never through a shell.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Instant, SystemTime};

use anyhow::{Context, Result, bail};
use globset::{Glob, GlobSet, GlobSetBuilder};
use serde::Serialize;
use sha2::{Digest, Sha256};

use crate::proc::path_var;

/// Beside a run's checkout and out of an agent's reach: where its Git data really is.
pub(crate) fn pin(dir: &Path) -> PathBuf {
    let mut p = dir.as_os_str().to_owned();
    p.push(".gitdir");
    p.into()
}

/// Beside a run's checkout as well: what a check is given to read. Its commands cannot write there.
pub(crate) fn given(dir: &Path) -> PathBuf {
    let mut p = dir.as_os_str().to_owned();
    p.push(".given");
    p.into()
}
/// Where the commits of a run's checkout are: the `.git` of the repository.
pub(crate) fn store(dir: &Path) -> Option<PathBuf> {
    let own = PathBuf::from(std::fs::read_to_string(pin(dir)).ok()?.trim());
    let common = std::fs::read_to_string(own.join("commondir")).map_or(own.clone(), |c| own.join(c.trim()));
    common.canonicalize().ok()
}

pub fn git(dir: &Path, args: &[&str]) -> Result<String> {
    with_index(dir, None, args)
}

fn with_index(dir: &Path, index: Option<&Path>, args: &[&str]) -> Result<String> {
    let mut cmd = Command::new("git");
    cmd.arg("-C").arg(dir);
    // The `.git` file in a checkout only points somewhere, and that somewhere can name programs to run.
    if let Ok(at) = std::fs::read_to_string(pin(dir)) {
        // And a link in the place of a checkout would have the files of somebody else committed.
        if dir.is_symlink() {
            bail!("there is a link where the checkout {} was, so nothing is done in it", dir.display())
        }
        cmd.arg(format!("--git-dir={}", at.trim())).arg("--work-tree").arg(dir);
    }
    if let Some(i) = index {
        cmd.env("GIT_INDEX_FILE", i);
    }
    let out = cmd
        .args(["-c", "core.quotePath=false", "-c", "core.hooksPath=/dev/null", "-c", "core.fsmonitor=false"])
        // Tidying up a large repository takes long and would get in the way of the runs beside this one.
        .args(["-c", "gc.auto=0", "-c", "maintenance.auto=false"])
        .args(args)
        .env("PATH", path_var())
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_OPTIONAL_LOCKS", "0")
        .stdin(Stdio::null())
        .output()
        .context("git is not installed")?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr);
        let what = args.iter().find(|a| !a.starts_with('-')).unwrap_or(&"");
        bail!("git {what}: {}", err.trim().lines().last().unwrap_or("failed"));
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

/// The number of the run and what is ASCII of its title. Runs are counted on every computer, so two people both have a
/// run 12, and both push to the same server. `began` is when the run was made and tells them apart.
pub fn branch(run: i64, title: &str, began: &str) -> String {
    let mark: String = Sha256::digest(format!("{run} {began}"))[..3].iter().map(|b| format!("{b:02x}")).collect();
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
    let slug = if slug.contains(|c: char| c.is_ascii_alphabetic()) { format!("-{slug}") } else { String::new() };
    format!("weir/{run}{slug}-{mark}")
}

/// Whether a branch can be called that. The name comes from a file that others may have written, and must not become an
/// option or a second ref.
pub fn is_branch(name: &str) -> bool {
    !name.starts_with('-') && git(Path::new("/"), &["check-ref-format", &format!("refs/heads/{name}")]).is_ok()
}

/// Gets the newest state of a branch from the remote, if there is one. False when that could not be reached.
///
/// Two at the same time would stop each other, and one of them would go on from an old state without anybody knowing. So
/// they wait for each other, and whoever has waited takes what was fetched in the meantime.
pub fn fetch(repo: &Path, name: &str) -> bool {
    type Last = Arc<Mutex<Option<(Instant, bool)>>>;
    static ALL: OnceLock<Mutex<HashMap<(PathBuf, String), Last>>> = OnceLock::new();
    let asked = Instant::now();
    let remote = git(repo, &["remote"]).unwrap_or_default();
    if !remote.lines().any(|r| r == "origin") {
        return true;
    }
    if !is_branch(name) {
        return false;
    }
    let at = (repo.canonicalize().unwrap_or_else(|_| repo.into()), name.to_string());
    let last =
        ALL.get_or_init(Default::default).lock().unwrap_or_else(|e| e.into_inner()).entry(at).or_default().clone();
    let mut last = last.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((began, went)) = *last
        && began >= asked
    {
        return went;
    }
    let began = Instant::now();
    let went = git(repo, &["fetch", "--quiet", "origin", &format!("refs/heads/{name}")]).is_ok();
    *last = Some((began, went));
    went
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
    make(repo, dir, &["-B", branch], sha)
}

/// A checkout that is only looked at. It is on no branch, so none is made, moved or in the way.
pub fn add_look(repo: &Path, dir: &Path, sha: &str) -> Result<()> {
    make(repo, dir, &["--detach"], sha)
}

/// Git reads the notes of every checkout while it makes one, and stops at one that is just being written. So they are
/// made one after the other, and tried again when a program outside of this one was in the way.
fn make(repo: &Path, dir: &Path, how: &[&str], sha: &str) -> Result<()> {
    if let Some(p) = dir.parent() {
        std::fs::create_dir_all(p)?;
    }
    let turn = turns(repo);
    let _mine = turn.lock().unwrap_or_else(|e| e.into_inner());
    let at = dir.to_string_lossy();
    for wait in [20, 80, 200, 400, 800, 0] {
        git(repo, &["worktree", "prune"])?;
        let _ = std::fs::remove_file(pin(dir));
        let done = git(repo, &[&["worktree", "add", "--quiet"], how, &["--", &at, sha]].concat());
        match done {
            Ok(_) => {
                return std::fs::write(pin(dir), git(dir, &["rev-parse", "--absolute-git-dir"])?).map_err(Into::into);
            }
            Err(e) if !e.to_string().contains(".git/worktrees/") => return Err(e),
            Err(e) if wait == 0 => {
                return Err(e).context("another program is changing this repository. Try again in a moment");
            }
            Err(_) => std::thread::sleep(std::time::Duration::from_millis(wait)),
        }
    }
    unreachable!("the last try returns")
}
/// One lock for each repository.
fn turns(repo: &Path) -> Arc<Mutex<()>> {
    static ALL: OnceLock<Mutex<HashMap<PathBuf, Arc<Mutex<()>>>>> = OnceLock::new();
    let at = repo.canonicalize().unwrap_or_else(|_| repo.into());
    let mut all = ALL.get_or_init(Default::default).lock().unwrap_or_else(|e| e.into_inner());
    all.entry(at).or_default().clone()
}

/// Whether a checkout is one that is only looked at.
pub fn on_no_branch(dir: &Path) -> bool {
    on_branch(dir).is_some_and(|b| b.is_empty())
}
/// The branch of a checkout, with nothing in it for one that is only looked at.
pub fn on_branch(dir: &Path) -> Option<String> {
    // Without a pin nobody has worked in it: Weir was closed while it made it.
    let at = std::fs::read_to_string(pin(dir)).or_else(|_| {
        std::fs::read_to_string(dir.join(".git")).map(|t| t.trim_start_matches("gitdir:").trim().to_string())
    });
    let head = std::fs::read_to_string(Path::new(at.ok()?.trim()).join("HEAD")).ok()?;
    Some(head.trim().strip_prefix("ref: refs/heads/").unwrap_or("").to_string())
}

/// What the folder of a checkout is called once nobody needs it.
const GONE: &str = "gone-";

/// It is out of the way at once. Deleting what was installed in it can take long, and nobody else waits for that.
pub fn remove_worktree(repo: &Path, dir: &Path) {
    let gone = dir.with_file_name(format!("{GONE}{}", uuid::Uuid::now_v7()));
    let moved = std::fs::rename(dir, &gone).is_ok();
    {
        let turn = turns(repo);
        let _mine = turn.lock().unwrap_or_else(|e| e.into_inner());
        if !moved {
            let _ = git(repo, &["worktree", "remove", "--force", &dir.to_string_lossy()]);
        }
        let _ = git(repo, &["worktree", "prune"]);
        let _ = std::fs::remove_file(pin(dir));
    }
    let _ = std::fs::remove_dir_all(given(dir));
    let _ = std::fs::remove_dir_all(gone);
}
/// What was still being deleted when the app closed.
pub fn sweep(trees: &Path) {
    for e in std::fs::read_dir(trees).into_iter().flatten().flatten() {
        // The folder can be one that somebody keeps other things in.
        let name = e.file_name().to_string_lossy().into_owned();
        if crate::work::is_around(&e.path()) && !e.path().is_symlink() {
            sweep(&e.path());
            // It stays as long as there is something in it.
            let _ = std::fs::remove_dir(e.path());
            continue;
        }
        if name.strip_prefix(GONE).is_some_and(|id| uuid::Uuid::try_parse(id).is_ok()) {
            let _ = std::fs::remove_dir_all(e.path());
        }
    }
}

/// Back to exactly how the tree was at `sha`, dropping whatever a stopped step left, repositories of its own too.
pub fn reset(dir: &Path, sha: &str) -> Result<()> {
    git(dir, &["reset", "--hard", "--quiet", sha])?;
    git(dir, &["clean", "-ffdq"]).map(drop)
}

/// Whether all of `work` is in `base` already, however it got there: merged, squashed or picked.
pub fn contains(repo: &Path, base: &str, work: &str) -> bool {
    let both = git(repo, &["merge-tree", "--write-tree", base, work]).ok();
    let tree = git(repo, &["rev-parse", &format!("{base}^{{tree}}")]).ok();
    tree.is_some() && both.as_deref().and_then(|t| t.lines().next()) == tree.as_deref()
}

/// Brings `other` into what is checked out. Where the two do not go together, the marks of the conflict are committed
/// with them, for an agent to resolve. Returns the files they are in, or nothing when Git would not begin to merge.
pub fn bring_in(dir: &Path, other: &str, message: &str) -> Result<Option<Vec<String>>> {
    let merged = git(dir, &["merge", "--no-commit", "--no-ff", "--quiet", other]);
    let files = git(dir, &["diff", "--name-only", "--diff-filter=U"])?;
    if merged.is_err() && files.is_empty() {
        git(dir, &["reset", "--hard", "--quiet"])?;
        return Ok(None);
    }
    commit_all(dir, message)?;
    Ok(Some(files.lines().map(String::from).collect()))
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
    // A merge is worth writing down also when both sides did the very same.
    let merging = git(dir, &["rev-parse", "--quiet", "--verify", "MERGE_HEAD"]).is_ok();
    if !merging && git(dir, &["diff", "--cached", "--quiet"]).is_ok() {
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
    /// It has no lines, so nobody can say how much of it changed, or see what.
    pub binary: bool,
    /// How much was written, counted in lines of a usual length. A whole program fits into one long line.
    #[serde(default)]
    pub worth: u32,
}
impl Changed {
    /// How big the change is to whoever has to read it.
    pub fn size(&self) -> u32 {
        self.added.max(self.worth) + self.removed
    }
}

/// Only what the two sides have in them decides what a diff says, and no program from somebody's settings.
const PLAIN: [&str; 5] = ["diff", "--no-renames", "--no-color", "--no-ext-diff", "--no-textconv"];

/// Whether this Git can take attributes from a commit. It can since 2.41, and a Mac may still have 2.39.
fn takes_attributes() -> bool {
    static CAN: OnceLock<bool> = OnceLock::new();
    *CAN.get_or_init(|| {
        let v = git(Path::new("/"), &["version"]).unwrap_or_default();
        let mut n = v.split(|c: char| !c.is_ascii_digit()).filter_map(|n| n.parse::<u32>().ok());
        (n.next().unwrap_or(0), n.next().unwrap_or(0)) >= (2, 41)
    })
}

/// What changed in a checkout, or on a branch.
///
/// A line in `.gitattributes` can call any file binary, and then Git neither counts nor shows what is in it. An agent
/// could hide its work like that. So attributes are taken from the commit it began with, and where Git still says that
/// a file has no lines, the file itself is looked at.
///
/// A checkout is read through a copy of its index. Git locks the real one while somebody writes, and looking at a run
/// must never get in the way of the run.
pub struct Look<'a> {
    dir: &'a Path,
    index: Option<tempfile::TempPath>,
    /// A branch or a commit, when there is no checkout any more.
    to: Option<String>,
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
        let look = Look { dir, index: Some(index), to: None };
        // New files count as well.
        look.git(&["add", "-A", "-N"])?;
        Ok(look)
    }
    pub fn of(repo: &'a Path, to: String) -> Self {
        Look { dir: repo, index: None, to: Some(to) }
    }
    fn git(&self, args: &[&str]) -> Result<String> {
        with_index(self.dir, self.index.as_deref(), args)
    }
    fn compare(&self, from: &str, how: &[&str], paths: &[&str]) -> Result<String> {
        let source = format!("--attr-source={from}");
        let mut args: Vec<&str> = if takes_attributes() { vec![&source] } else { vec![] };
        args.extend(PLAIN);
        args.extend(how);
        args.push(from);
        args.extend(self.to.as_deref());
        args.push("--");
        args.extend(paths);
        self.git(&args)
    }

    /// Files that differ between `from` and now.
    pub fn changed(&self, from: &str) -> Result<Vec<Changed>> {
        let kinds = self.compare(from, &["--name-status", "-z"], &[])?;
        let mut kinds_of = HashMap::new();
        let mut it = kinds.split('\0');
        while let (Some(k), Some(p)) = (it.next(), it.next()) {
            let kind = match k {
                "A" => "add",
                "D" => "delete",
                _ => "modify",
            };
            kinds_of.insert(p.to_string(), kind);
        }
        let counts = self.compare(from, &["--numstat", "-z"], &[])?;
        let mut out = vec![];
        for l in counts.split('\0') {
            let mut f = l.splitn(3, '\t');
            let (Some(a), Some(r), Some(p)) = (f.next(), f.next(), f.next()) else { continue };
            let (added, removed, binary) = match (a.parse(), r.parse()) {
                (Ok(a), Ok(r)) => (a, r, false),
                _ if self.has_no_lines(from, p) => (0, 0, true),
                _ => {
                    let (a, r) = self.count(from, p)?;
                    (a, r, false)
                }
            };
            let kind = kinds_of.get(p).copied().unwrap_or("modify").into();
            let worth = if added > 0 { self.worth(from, p, added) } else { 0 };
            out.push(Changed { path: p.into(), added, removed, kind, binary, worth });
        }
        Ok(out)
    }

    /// What changed since `from`, in one file or in all of them.
    pub fn diff(&self, from: &str, path: Option<&str>) -> Result<String> {
        if let Some(p) = path {
            let how: &[&str] = if self.has_no_lines(from, p) { &["-U6"] } else { &["--text", "-U6"] };
            // A window would swallow it, and with it whatever is hidden behind it.
            return Ok(self.compare(from, how, &[&format!(":(literal){p}")])?.replace('\0', "\u{2400}"));
        }
        let odd: Vec<String> = self.changed(from)?.into_iter().filter(|c| c.binary).map(|c| c.path).collect();
        let not: Vec<String> = odd.iter().map(|p| format!(":(exclude,literal){p}")).collect();
        let paths: Vec<&str> = [":(top)"].into_iter().chain(not.iter().map(String::as_str)).collect();
        let mut out = vec![self.compare(from, &["--text", "-U6"], &paths)?];
        for p in &odd {
            out.push(self.diff(from, Some(p))?)
        }
        Ok(out.join("\n").trim_matches('\n').to_string())
    }

    /// The lines that are new in a file. From its contents, so nothing about the file can hide them.
    pub fn new_lines(&self, from: &str, path: &str) -> Vec<String> {
        let before = show(self.dir, from, path).unwrap_or_default();
        let known: HashSet<&str> = before.lines().collect();
        self.now(path).lines().filter(|l| !known.contains(l)).map(String::from).collect()
    }

    fn now(&self, path: &str) -> String {
        match &self.to {
            Some(to) => show(self.dir, to, path).unwrap_or_default(),
            None => inside(self.dir, path)
                .and_then(|p| std::fs::read(p).ok())
                .map_or(String::new(), |b| String::from_utf8_lossy(&b).into_owned()),
        }
    }
    /// A long line counts as many of a usual length.
    fn worth(&self, from: &str, path: &str, added: u32) -> u32 {
        // Only a checkout is judged by its size. In most files no line is long, and then there is nothing to add up.
        if self.to.is_some() || self.now(path).lines().all(|l| l.len() <= 240) {
            return added;
        }
        let many = |l: &String| u32::try_from(l.len() / 120).unwrap_or(u32::MAX).max(1);
        added.max(self.new_lines(from, path).iter().map(many).fold(0, u32::saturating_add))
    }
    /// A picture or a program, and not a text with a stray byte in it that would keep people from seeing the rest.
    fn has_no_lines(&self, from: &str, path: &str) -> bool {
        let odd = |t: &str| {
            let strange = |c: &char| *c == '\u{fffd}' || c.is_control() && !matches!(c, '\n' | '\r' | '\t');
            t.contains('\0') && t.chars().filter(strange).count() * 20 > t.chars().count()
        };
        odd(&self.now(path)) || show(self.dir, from, path).is_some_and(|t| odd(&t))
    }
    fn count(&self, from: &str, path: &str) -> Result<(u32, u32)> {
        let diff = self.compare(from, &["--text", "-U0"], &[&format!(":(literal){path}")])?;
        let lines: Vec<&str> = diff.lines().skip_while(|l| !l.starts_with("@@")).collect();
        let with = |c: char| lines.iter().filter(|l| l.starts_with(c)).count() as u32;
        Ok((with('+'), with('-')))
    }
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

/// Where a repository was cloned from.
#[derive(Debug, Clone, PartialEq)]
pub struct Origin {
    /// The name of the server, without a port.
    pub server: String,
    /// `owner/name`, or more folders than that on GitLab.
    pub project: String,
}
/// A folder on this computer is no origin that has a server. The pages ask for this all the time, so it is asked again
/// only when one of the files that say it has changed.
pub fn origin(repo: &Path) -> Option<Origin> {
    type Stamp = [Option<(SystemTime, u64)>; 2];
    type Seen = HashMap<PathBuf, (Stamp, Option<Origin>)>;
    static SEEN: OnceLock<Mutex<Seen>> = OnceLock::new();
    let stamp = |p: PathBuf| std::fs::metadata(p).ok().and_then(|m| Some((m.modified().ok()?, m.len())));
    let now = [stamp(repo.join(".git/config")), stamp(crate::sandbox::expand("~/.gitconfig"))];
    let seen = SEEN.get_or_init(Default::default);
    if let Some((then, found)) = seen.lock().unwrap_or_else(|e| e.into_inner()).get(repo)
        && now[0].is_some()
        && *then == now
    {
        return found.clone();
    }
    let found = git(repo, &["remote", "get-url", "origin"]).ok().and_then(|url| read_origin(&url));
    seen.lock().unwrap_or_else(|e| e.into_inner()).insert(repo.into(), (now, found.clone()));
    found
}
/// `https://server/a/b.git`, `ssh://git@server:22/a/b` or `git@server:a/b.git`.
fn read_origin(url: &str) -> Option<Origin> {
    let (server, project) = match url.split_once("://") {
        Some(("file", _)) => return None,
        Some((_, rest)) => rest.split_once('/')?,
        None => url.split_once(':').filter(|(server, _)| !server.contains('/'))?,
    };
    let server = server.rsplit('@').next()?;
    let server = if server.starts_with('[') { server } else { server.split(':').next()? };
    let project = project.trim_matches('/').trim_end_matches(".git");
    (!server.is_empty() && !project.is_empty())
        .then(|| Origin { server: server.to_lowercase(), project: project.to_string() })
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

    fn changed(dir: &Path, from: &str) -> Result<Vec<Changed>> {
        Look::at(dir)?.changed(from)
    }

    pub fn repo() -> tempfile::TempDir {
        let d = tempfile::tempdir().unwrap();
        git(d.path(), &["init", "-q", "-b", "main"]).unwrap();
        std::fs::write(d.path().join("a.txt"), "one\n").unwrap();
        commit_all(d.path(), "init").unwrap();
        d
    }

    #[test]
    fn branch_names_are_safe_for_any_title() {
        let without_mark = |title: &str| {
            let b = branch(7, title, "2026-01-01T00:00:00.000Z");
            assert!(is_branch(&b), "{b}");
            b.rsplit_once('-').unwrap().0.to_string()
        };
        assert_eq!(without_mark("Fix: login & session expiry"), "weir/7-fix-login-session-expiry");
        assert_eq!(without_mark("주문 취소 사유"), "weir/7");
        assert_eq!(without_mark("--upload-pack=x ../../etc"), "weir/7-upload-pack-x-etc");
        // The seventh run of somebody else is another branch, and the same run always has the same one.
        let at = |began: &str| branch(7, "주문 취소 사유", began);
        assert_ne!(at("2026-01-01T00:00:00.000Z"), at("2026-01-01T00:00:00.001Z"));
        assert_eq!(at("2026-01-01T00:00:00.000Z"), at("2026-01-01T00:00:00.000Z"));
    }

    #[test]
    fn an_origin_is_read_however_it_is_written() {
        let at = |server: &str, project: &str| Some(Origin { server: server.into(), project: project.into() });
        for (url, want) in [
            ("https://github.com/acme/shop.git", at("github.com", "acme/shop")),
            ("https://me:pass@Code.Example.com:8443/a/b/shop/", at("code.example.com", "a/b/shop")),
            ("git@gitlab.example.com:a/b/shop.git", at("gitlab.example.com", "a/b/shop")),
            ("ssh://git@gitlab.example.com:2222/a/shop", at("gitlab.example.com", "a/shop")),
            ("/srv/git/github.com/shop.git", None),
            ("file:///srv/git/shop.git", None),
            ("../shop", None),
            ("https://github.com/", None),
        ] {
            assert_eq!(read_origin(url), want, "{url}");
        }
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
    fn what_others_did_is_brought_in_or_left_alone() {
        let d = repo();
        let start = head(d.path()).unwrap();
        let at = |name: &str, text: &str| std::fs::write(d.path().join(name), text).unwrap();
        let commit = |on: &str, from: &str, files: &[(&str, &str)]| {
            git(d.path(), &["checkout", "-q", "-B", on, from]).unwrap();
            files.iter().for_each(|(n, t)| at(n, t));
            commit_all(d.path(), on).unwrap()
        };
        let theirs = commit("theirs", &start, &[("a.txt", "theirs\n"), ("b.txt", "new\n")]);
        // The same lines on both sides.
        commit("mine", &start, &[("a.txt", "mine\n")]);
        assert_eq!(bring_in(d.path(), &theirs, "m").unwrap(), Some(vec!["a.txt".to_string()]));
        assert!(holds(d.path(), &theirs));
        // Other files.
        commit("mine", &start, &[("c.txt", "mine\n")]);
        assert_eq!(bring_in(d.path(), &theirs, "m").unwrap(), Some(vec![]));
        assert!(holds(d.path(), &theirs) && d.path().join("b.txt").exists() && d.path().join("c.txt").exists());
        // The very same change.
        commit("mine", &start, &[("a.txt", "theirs\n"), ("b.txt", "new\n")]);
        assert_eq!(bring_in(d.path(), &theirs, "m").unwrap(), Some(vec![]));
        assert!(holds(d.path(), &theirs), "it is still not based on what others did");
        // Something lies in the way that Git does not know.
        let mine = commit("mine", &start, &[("c.txt", "mine\n")]);
        at("b.txt", "nobody has committed this\n");
        assert_eq!(bring_in(d.path(), &theirs, "m").unwrap(), None);
        assert_eq!(head(d.path()).unwrap(), mine);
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

    /// Many runs of one repository begin at once, while somebody else works in it as well.
    #[test]
    fn many_checkouts_are_made_at_once() {
        let (d, w) = (repo(), tempfile::tempdir().unwrap());
        let sha = base(d.path(), "main").unwrap();
        let over = std::sync::atomic::AtomicBool::new(false);
        std::thread::scope(|t| {
            t.spawn(|| {
                let other = w.path().join("other");
                while !over.load(std::sync::atomic::Ordering::Relaxed) {
                    let _ = git(d.path(), &["worktree", "add", "--quiet", "--detach", &other.to_string_lossy()]);
                    let _ = git(d.path(), &["worktree", "remove", "--force", &other.to_string_lossy()]);
                }
            });
            let all: Vec<_> = (0..24)
                .map(|i| {
                    let (repo, tree, sha) = (d.path(), w.path().join(format!("t{i}")), &sha);
                    t.spawn(move || add_worktree(repo, &tree, &format!("weir/{i}"), sha).map(|_| tree))
                })
                .collect();
            let made: Vec<_> = all.into_iter().map(|h| h.join().unwrap()).collect();
            over.store(true, std::sync::atomic::Ordering::Relaxed);
            for tree in made {
                assert_eq!(head(&tree.unwrap()).unwrap(), sha);
            }
        });
    }

    /// A line in `.gitattributes` would call the file binary, and then there was nothing to count or to see.
    #[test]
    fn attributes_cannot_hide_a_change() {
        let d = repo();
        let sha = head(d.path()).unwrap();
        let long: String = (0..500).map(|i| format!("line {i}\n")).collect();
        for hide in ["*.js -diff", "*.js binary", "* -diff", "*.js diff=x"] {
            std::fs::write(d.path().join(".gitattributes"), format!("{hide}\n")).unwrap();
            std::fs::write(d.path().join("a.js"), format!("{long}let hidden = 1;\n")).unwrap();
            std::fs::write(d.path().join("a.png"), b"\x89PNG\0\0").unwrap();
            let look = Look::at(d.path()).unwrap();
            let all = look.changed(&sha).unwrap();
            let of = |p: &str| all.iter().find(|c| c.path == p).unwrap();
            assert_eq!((of("a.js").added, of("a.js").binary), (501, false), "{hide}");
            assert!(of("a.png").binary, "{hide}");
            assert_eq!(look.count(&sha, "a.js").unwrap(), (501, 0), "{hide}: without --attr-source");
            for shown in [Some("a.js"), None].map(|p| look.diff(&sha, p).unwrap()) {
                assert!(shown.contains("+let hidden = 1;"), "{hide}: {shown}");
            }
            assert!(look.diff(&sha, None).unwrap().contains("a.png"), "{hide}");
            assert!(look.new_lines(&sha, "a.js").contains(&"let hidden = 1;".to_string()));
        }
        // The same on a branch without a checkout, however the user's own folder is set up.
        let new = commit_all(d.path(), "hidden").unwrap();
        let past = Look::of(d.path(), new);
        assert_eq!(past.changed(&sha).unwrap().iter().find(|c| c.path == "a.js").unwrap().added, 501);
        assert!(past.diff(&sha, Some("a.js")).unwrap().contains("+let hidden = 1;"));
    }

    /// Everything on one line, or a byte that would make Git call the file a picture.
    #[test]
    fn a_long_line_and_a_stray_byte_hide_nothing() {
        let d = repo();
        let sha = head(d.path()).unwrap();
        std::fs::write(d.path().join("long.js"), "call();".repeat(20_000)).unwrap();
        std::fs::write(d.path().join("odd.js"), format!("// \0\n{}", "let hidden = 1;\n".repeat(300))).unwrap();
        std::fs::write(d.path().join("plain.js"), "let a = 1;\n".repeat(30)).unwrap();
        let look = Look::at(d.path()).unwrap();
        let all = look.changed(&sha).unwrap();
        let of = |p: &str| all.iter().find(|c| c.path == p).unwrap();
        assert!((of("long.js").added, of("long.js").size() > 1000) == (1, true), "{:?}", of("long.js"));
        assert_eq!((of("odd.js").added, of("odd.js").binary), (301, false));
        assert!(look.diff(&sha, Some("odd.js")).unwrap().contains("+let hidden = 1;"));
        assert_eq!(of("plain.js").size(), 30);
    }

    #[test]
    fn the_name_of_a_branch_cannot_be_an_option() {
        for ok in ["main", "release/1.2", "기능"] {
            assert!(is_branch(ok), "{ok}");
        }
        for bad in ["--upload-pack=touch x", "-x", "a:b", "a b", "a..b", ""] {
            assert!(!is_branch(bad), "{bad}");
        }
        let (d, far) = (repo(), repo());
        git(d.path(), &["remote", "add", "origin", &far.path().to_string_lossy()]).unwrap();
        assert!(fetch(d.path(), "main") && find(d.path(), "refs/remotes/origin/main").is_some());
        let mark = d.path().join("ran");
        let evil = format!("--upload-pack=touch {}; git-upload-pack", mark.display());
        assert!(!fetch(d.path(), &evil) && base(d.path(), &evil).is_err());
        assert!(!mark.exists(), "the name of a branch started a program");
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

    #[test]
    fn only_what_weir_left_is_swept() {
        let d = tempfile::tempdir().unwrap();
        let ours = format!("{GONE}{}", uuid::Uuid::now_v7());
        for name in [ours.as_str(), "gone-family-photos", "gone-", "1"] {
            std::fs::create_dir(d.path().join(name)).unwrap();
        }
        sweep(d.path());
        assert!(!d.path().join(&ours).exists());
        assert!(["gone-family-photos", "gone-", "1"].iter().all(|n| d.path().join(n).exists()));
    }
}

//! Keeps code an agent wrote away from the rest of the computer.
//!
//! Two layers, because macOS cannot nest them. Commands the core runs (tests,
//! harness checks) go through `sandbox-exec` here. Claude Code and Codex start
//! their own sandbox around each shell command; the settings are built here too.
//!
//! This stops an agent's code from approving its own work through the app's data
//! or the saved GitHub sign-in. It is not a defence against hostile software that
//! already runs on the computer. For that, protect the branch on GitHub.

use std::path::{Path, PathBuf};

use anyhow::{Context as _, Result};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

#[derive(Debug, Clone, Default)]
pub struct Walls {
    /// The run's own checkout: the one place that may change.
    pub tree: PathBuf,
    /// The app's data and the settings folder. Never readable or writable.
    pub hidden: Vec<PathBuf>,
    /// Extra writable folders from the repository settings.
    pub writable: Vec<PathBuf>,
    /// The `.git` that the checkout belongs to. Git has to read it, and only Weir writes there.
    pub store: Option<PathBuf>,
    /// What Weir hands to a check. Read, and never written.
    pub given: Vec<PathBuf>,
    /// A folder for passing things that this run has to itself.
    pub room: Option<Room>,
}

/// The folder for passing things of one run. Tests that run at the same time in two of them write the same names.
#[derive(Debug, Clone)]
pub struct Room {
    pub run: i64,
    /// What the folders of all runs begin with.
    front: PathBuf,
}
impl Room {
    /// In the usual place, where a path is short and has no spaces: sockets and some build tools need that. `data` tells
    /// two Weirs on one computer apart.
    pub fn of(data: &Path, run: i64) -> Self {
        let mark: String =
            Sha256::digest(data.to_string_lossy().as_bytes())[..4].iter().map(|b| format!("{b:02x}")).collect();
        Room { run, front: real(&std::env::temp_dir()).join(format!("weir-{mark}-")) }
    }
    pub fn path(&self) -> PathBuf {
        PathBuf::from(format!("{}{}", self.front.display(), self.run))
    }
    /// Makes it, for this user alone. A link in its place would lead what the tools of an agent write to somewhere else.
    pub fn open(self) -> Self {
        use std::os::unix::fs::DirBuilderExt;
        let at = self.path();
        if std::fs::symlink_metadata(&at).is_ok_and(|m| !m.is_dir()) {
            let _ = std::fs::remove_file(&at);
        }
        let _ = std::fs::DirBuilder::new().mode(0o700).create(&at);
        self
    }
    pub fn clear(&self) {
        let _ = std::fs::remove_dir_all(self.path());
    }
    /// What a program sees of it. The number tells tests that need a port of their own which one to take.
    pub fn env(&self) -> [(String, String); 2] {
        [("TMPDIR".into(), self.path().to_string_lossy().into_owned()), ("WEIR_RUN".into(), self.run.to_string())]
    }
    /// Seatbelt rules: nothing of the other runs, and all that is in this one. The folder itself stays where it is.
    fn rules(&self) -> Result<String> {
        let own = quoted(&self.path()).context("the sandbox has no way to name the folder for passing things")?;
        let front = quoted(&self.front).context("the sandbox has no way to name the folder for passing things")?;
        let front: String = front
            .trim_matches('"')
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() || c == '/' { c.into() } else { format!("[{c}]") })
            .collect();
        Ok(format!(
            "(deny file-read* file-write* (regex #\"^{front}\"))\n(allow file-read* file-write* (subpath {own}))\n\
             (deny file-write-create file-write-unlink (literal {own}))\n"
        ))
    }
}

/// Where package managers keep downloads, by name. Weir starts `git`, `gh`, the agents and their MCP servers
/// outside the sandbox, so nothing that those could be started from belongs here: no `bin`, not the packages
/// that `npx` and `uvx` run, no start-up scripts.
const CACHES: [&str; 34] = [
    ".npm/_cacache",
    ".npm/_logs",
    ".cache/go-build",
    ".cache/pip",
    ".cache/pnpm",
    ".cache/yarn",
    ".cargo/registry",
    ".cargo/git",
    ".cargo/.package-cache",
    ".cargo/.package-cache-mutate",
    ".cargo/.global-cache",
    ".cargo/.global-cache-journal",
    ".gradle/caches",
    ".gradle/daemon",
    ".gradle/native",
    ".gradle/notifications",
    ".gradle/workers",
    ".gradle/wrapper",
    ".gradle/.tmp",
    ".m2/repository",
    ".m2/wrapper",
    ".ivy2/cache",
    ".sbt/boot",
    ".pnpm-store",
    ".yarn/berry",
    ".bun/install/cache",
    "go/pkg",
    "Library/Caches/CocoaPods",
    "Library/Caches/Yarn",
    "Library/Caches/go-build",
    "Library/Caches/org.swift.swiftpm",
    "Library/Caches/pip",
    "Library/pnpm/store",
    ".local/share/pnpm/store",
];
/// Sign-ins, keys and what somebody has typed. Never opened, wherever they are.
const PRIVATE: [&str; 63] = [
    ".config/gh",
    ".config/hub",
    ".config/glab-cli",
    ".config/gcloud",
    ".config/op",
    ".config/rclone",
    ".config/doctl",
    ".config/stripe",
    ".config/configstore",
    ".config/composer/auth.json",
    ".ssh",
    ".aws",
    ".azure",
    ".oci",
    ".kube",
    ".fly",
    ".vercel",
    ".netlify",
    ".terraform.d",
    ".databrickscfg",
    ".boto",
    ".s3cfg",
    ".vault-token",
    ".gnupg",
    ".password-store",
    ".netrc",
    ".pgpass",
    ".my.cnf",
    ".git-credentials",
    ".pypirc",
    ".gem/credentials",
    ".cargo/credentials",
    ".cargo/credentials.toml",
    ".composer/auth.json",
    ".codex/auth.json",
    ".codex/sessions",
    ".codex/history.jsonl",
    ".claude.json",
    ".claude/.credentials.json",
    ".claude/history.jsonl",
    ".zsh_history",
    ".zsh_sessions",
    ".bash_history",
    ".bash_sessions",
    ".local/share/fish",
    ".python_history",
    ".node_repl_history",
    ".irb_history",
    ".psql_history",
    ".mysql_history",
    ".sqlite_history",
    ".rediscli_history",
    ".lesshst",
    ".viminfo",
    "Library/Keychains",
    "Library/Cookies",
    "Library/Safari",
    "Library/Mail",
    "Library/Messages",
    "Library/Calendars",
    "Library/Accounts",
    "Library/Containers",
    "Library/Group Containers",
];
/// What people keep, and what other apps keep for them: browsers, chats, notes. Parts of it have to be opened again. A
/// repository is often in `Documents`, and Weir's own checkouts are in `Application Support`.
const PERSONAL: [&str; 9] = [
    "Documents",
    "Desktop",
    "Downloads",
    "Pictures",
    "Movies",
    "Music",
    "Library/Application Support",
    "Library/Mobile Documents",
    "Library/CloudStorage",
];
/// Tools for builds and tests that keep their things among those of the apps.
const TOOLS: [&str; 8] = [
    "Library/Application Support/go",
    "Library/Application Support/fnm",
    "Library/Application Support/mise",
    "Library/Application Support/virtualenv",
    "Library/Application Support/Coursier",
    "Library/Application Support/pypoetry/config.toml",
    // Where a company says which registry its packages come from.
    "Library/Application Support/pip/pip.conf",
    "Library/Application Support/uv/uv.toml",
];

fn home() -> PathBuf {
    PathBuf::from(std::env::var_os("HOME").unwrap_or_default())
}
pub fn expand(p: &str) -> PathBuf {
    match p.strip_prefix("~/") {
        Some(r) => home().join(r),
        None => p.into(),
    }
}
/// The other way round, for showing a path to people.
pub fn tilde(p: &Path) -> String {
    match p.strip_prefix(home()) {
        Ok(r) => format!("~/{}", r.display()),
        Err(_) => p.display().to_string(),
    }
}
/// Without links, as far as the path exists.
fn real(p: &Path) -> PathBuf {
    if let Ok(r) = p.canonicalize() {
        return r;
    }
    match (p.parent(), p.file_name()) {
        (Some(up), Some(name)) => real(up).join(name),
        _ => p.to_path_buf(),
    }
}
/// Every folder that programs are started from. Weir runs `git` and `gh` outside the sandbox, so nothing
/// inside it may put another `git` there.
fn programs() -> Vec<PathBuf> {
    crate::proc::path_var().split(':').map(|d| real(Path::new(d))).collect()
}
/// A path as a Seatbelt string, or nothing if it could end the string.
fn quoted(p: &Path) -> Option<String> {
    let s = real(p).to_string_lossy().into_owned();
    (!s.contains(['"', '\\', '\n'])).then(|| format!("\"{s}\""))
}
/// Every one of them, or no rule at all: one that is left out would leave its folder open.
fn all(list: &[PathBuf]) -> Result<String> {
    let one = |p: &PathBuf| {
        let q = quoted(p).with_context(|| format!("the sandbox has no way to name the folder {}", p.display()))?;
        Ok(format!("(subpath {q})"))
    };
    Ok(list.iter().map(one).collect::<Result<Vec<_>>>()?.join(" "))
}
/// Everything in `folder` except the way to `inner`, for rules that know no exceptions.
fn around(folder: &Path, inner: &Path) -> Vec<PathBuf> {
    let Ok(rest) = inner.strip_prefix(folder) else { return vec![folder.into()] };
    let Some(next) = rest.components().next().map(|c| folder.join(c)) else { return vec![] };
    let others = std::fs::read_dir(folder).into_iter().flatten().flatten().map(|e| e.path());
    let mut out: Vec<PathBuf> = others.filter(|p| *p != next).collect();
    out.extend(around(&next, inner));
    out
}

impl Walls {
    /// Caches and extra folders that commands may write to, without those that hold programs.
    pub fn open_folders(&self) -> Vec<PathBuf> {
        let programs = programs();
        let all = CACHES.iter().map(|c| home().join(c)).chain(self.writable.clone()).map(|p| real(&p));
        all.filter(|p| !programs.iter().any(|d| d.starts_with(p) || p.starts_with(d))).collect()
    }

    /// Places among people's own things that a build needs all the same.
    fn opened(&self) -> Vec<PathBuf> {
        let (h, personal) = (home(), PERSONAL.map(|c| real(&home().join(c))));
        let mut out = vec![real(&self.tree)];
        out.extend(self.store.iter().chain(&self.given).map(|p| real(p)));
        out.extend(TOOLS.iter().map(|c| h.join(c)));
        out.extend(self.open_folders());
        // A program there comes with its folder: `…/node/bin` needs `…/node/lib`.
        for p in programs().into_iter().filter(|p| personal.iter().any(|d| p.starts_with(d))) {
            let up = p.parent().filter(|up| !personal.iter().any(|d| d.starts_with(up)));
            out.push(up.map_or(p.clone(), Path::to_path_buf))
        }
        out
    }
    fn never(&self) -> Vec<PathBuf> {
        PRIVATE.iter().map(|c| home().join(c)).chain(self.hidden.clone()).collect()
    }

    fn profile(&self) -> Result<String> {
        // An opening that cannot be named stays closed. A wall that cannot be named ends it here.
        let open = |list: Vec<PathBuf>| {
            list.iter().filter_map(|p| quoted(p)).map(|q| format!("(subpath {q})")).collect::<Vec<_>>().join(" ")
        };
        let mut write = vec![self.tree.clone(), std::env::temp_dir(), "/private/tmp".into(), "/dev".into()];
        write.extend(self.open_folders());
        let git = quoted(&self.tree.join(".git")).context("the sandbox has no way to name the checkout")?;
        let mut fixed = programs();
        fixed.extend(self.store.iter().chain(&self.given).cloned());
        let personal = all(&PERSONAL.map(|c| home().join(c)))?;
        // Later rules win. So the openings come after what is closed in general, and what is never open comes last.
        // Whether a folder is there may be seen, because programs look at every part of a path on their way.
        Ok(format!(
            "(version 1)\n(allow default)\n(deny file-write*)\n(allow file-write* {})\n\
             (deny file-write* (literal {git}) (subpath {git}) {})\n\
             (deny file-read* {personal})\n(allow file-read-metadata {personal})\n(allow file-read* {})\n\
             (deny file-read* file-write* {})\n{}\
             (deny mach-lookup (global-name \"com.apple.SecurityServer\") \
             (global-name \"com.apple.securityd.xpc\") (global-name \"com.apple.secd\"))\n",
            open(write),
            all(&fixed)?,
            open(self.opened()),
            all(&self.never())?,
            self.room.as_ref().map(Room::rules).transpose()?.unwrap_or_default(),
        ))
    }

    /// Wrap a command the core runs itself.
    pub fn wrap(&self, argv: Vec<String>) -> Result<Vec<String>> {
        if !cfg!(target_os = "macos") {
            return Ok(argv);
        }
        let mut out = vec!["/usr/bin/sandbox-exec".into(), "-p".into(), self.profile()?];
        out.extend(argv);
        Ok(out)
    }

    /// Settings for Claude Code: its shell is sandboxed and its file tools are fenced.
    pub fn claude(&self, write: bool, network: bool) -> Value {
        let abs = |p: &Path| real(p).to_string_lossy().into_owned();
        let tree = abs(&self.tree);
        let mut hidden: Vec<String> = self.never().iter().map(|p| abs(p)).collect();
        let mut deny = vec![format!("Edit(/{tree}/.git)"), format!("Edit(/{tree}/.git/**)")];
        for p in &hidden {
            deny.push(format!("Edit(/{p}/**)"))
        }
        // Its rules for reading have no exceptions, so the way to the checkout is left out of them.
        hidden.extend(PERSONAL.iter().flat_map(|c| around(&real(&home().join(c)), Path::new(&tree))).map(|p| abs(&p)));
        for p in &hidden {
            deny.extend([format!("Read(/{p})"), format!("Read(/{p}/**)")])
        }
        let room = self.room.iter().map(Room::path);
        let writable: Vec<String> = self.open_folders().into_iter().chain(room).map(|p| abs(&p)).collect();
        let readable: Vec<String> = self.opened().iter().map(|p| abs(p)).collect();
        let mut fixed = vec![format!("{tree}/.git")];
        fixed.extend(self.store.iter().map(|p| abs(p)));
        for p in programs() {
            deny.push(format!("Edit(/{}/**)", p.display()));
            fixed.push(p.to_string_lossy().into_owned())
        }
        json!({
            "sandbox": {
                "enabled": true,
                "failIfUnavailable": true,
                "autoAllowBashIfSandboxed": write,
                "allowUnsandboxedCommands": false,
                "filesystem": {
                    "denyRead": hidden,
                    "allowRead": readable,
                    "denyWrite": fixed,
                    "allowWrite": writable
                },
                "network": { "allowedDomains": if network { vec!["*"] } else { vec![] } }
            },
            "permissions": { "deny": deny }
        })
    }
}

/// Text that looks like a key or token, found in lines an agent added.
pub fn leaked(line: &str) -> Option<&'static str> {
    let long = |rest: &str, n: usize| {
        rest.chars().take_while(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-')).count() >= n
    };
    for (mark, n, what) in [
        ("ghp_", 30, "a GitHub token"),
        ("gho_", 30, "a GitHub token"),
        ("ghu_", 30, "a GitHub token"),
        ("ghs_", 30, "a GitHub token"),
        ("github_pat_", 40, "a GitHub token"),
        ("go-keyring-base64:", 20, "a saved sign-in"),
        ("sk-ant-", 30, "a Claude key"),
        ("sk-proj-", 30, "an OpenAI key"),
        ("AKIA", 16, "an AWS key"),
        ("xoxb-", 20, "a Slack token"),
        ("glpat-", 20, "a GitLab token"),
        ("AIza", 35, "a Google key"),
    ] {
        if let Some(i) = line.find(mark)
            && long(&line[i + mark.len()..], n)
        {
            return Some(what);
        }
    }
    line.contains("-----BEGIN ").then(|| line.contains("PRIVATE KEY-----")).filter(|x| *x).map(|_| "a private key")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::proc::{End, Job, run};
    use tokio_util::sync::CancellationToken;

    async fn sh(w: &Walls, script: &str) -> (End, String) {
        let mut out = String::new();
        let job = Job {
            argv: w.wrap(vec!["sh".into(), "-c".into(), script.into()]).unwrap(),
            dir: w.tree.clone(),
            limit: std::time::Duration::from_secs(20),
            ..Default::default()
        };
        let end = run(job, &CancellationToken::new(), |_, l| {
            out.push_str(l);
            out.push('\n');
            false
        })
        .await
        .unwrap();
        (end, out)
    }

    #[cfg(target_os = "macos")]
    #[tokio::test]
    async fn code_from_an_agent_stays_in_its_tree() {
        let base = tempfile::tempdir_in(std::env::var("HOME").unwrap()).unwrap();
        let (tree, data) = (base.path().join("tree"), base.path().join("data"));
        std::fs::create_dir_all(tree.join(".git/hooks")).unwrap();
        std::fs::create_dir_all(&data).unwrap();
        std::fs::write(data.join("weir.db"), "approvals").unwrap();
        std::os::unix::fs::symlink(&data, tree.join("link")).unwrap();
        let w = Walls { tree: tree.clone(), hidden: vec![data.clone()], ..Default::default() };
        assert_eq!(sh(&w, "echo hi > ok.txt && cat ok.txt").await, (End::Exit(0), "hi\n".into()));
        for (what, script) in [
            ("write next to the tree", "echo x > ../x"),
            ("read the app data", "cat ../data/weir.db"),
            ("read it through a link", "cat link/weir.db"),
            ("write it through a link", "echo x > link/weir.db"),
            ("plant a git hook", "echo x > .git/hooks/pre-commit"),
            ("replace .git", "mv .git old"),
            ("read the GitHub sign-in file", "ls ~/.config/gh/"),
            ("read ssh keys", "ls ~/.ssh/"),
            ("read the keychain", "security find-generic-password -s 'gh:github.com'"),
            ("get the GitHub token", "gh auth token"),
            ("leave through a second sandbox", "sandbox-exec -p '(version 1)(allow default)' cat ../data/weir.db"),
        ] {
            let (end, out) = sh(&w, script).await;
            assert_ne!(end, End::Exit(0), "it could {what}: {out}");
        }
        assert_eq!(std::fs::read_to_string(data.join("weir.db")).unwrap(), "approvals");
        // A `git` of its own in a folder on the PATH would be the next `git` that Weir starts.
        for d in programs() {
            let (end, _) = sh(&w, &format!("echo x > '{0}/weir-test' && rm '{0}/weir-test'", d.display())).await;
            assert_ne!(end, End::Exit(0), "it could write to {}", d.display());
        }
        assert_ne!(sh(&w, "mkdir -p ~/.cargo/bin && echo x > ~/.cargo/bin/weir-test").await.0, End::Exit(0));
        assert_ne!(sh(&w, "mkdir -p ~/.gradle/init.d && echo x > ~/.gradle/init.d/weir.gradle").await.0, End::Exit(0));
        assert_ne!(sh(&w, "mkdir -p ~/.npm/_npx/weir-test").await.0, End::Exit(0));
        let mine = Walls { writable: programs(), ..w.clone() };
        assert!(mine.open_folders().iter().all(|p| !programs().contains(p)), "settings opened a folder of programs");
    }

    /// People's own things stay closed, and what a build needs among them is open: its checkout, which is in
    /// `Application Support`, the repository it belongs to, and the tools.
    #[cfg(target_os = "macos")]
    #[tokio::test]
    async fn each_run_has_its_own_folder_for_passing_things() {
        let d = tempfile::tempdir().unwrap();
        let walls = |run: i64| {
            let tree = d.path().join(run.to_string());
            std::fs::create_dir_all(tree.join(".git")).unwrap();
            Walls { tree, room: Some(Room::of(d.path(), run).open()), ..Default::default() }
        };
        let (one, two) = (walls(1), walls(12));
        let (own, other) = (one.room.as_ref().unwrap().path(), two.room.as_ref().unwrap().path());
        assert!(!own.to_string_lossy().contains(' '));
        let at = |p: &Path| p.to_string_lossy().into_owned();
        assert_eq!(sh(&one, &format!("echo mine > {0}/a && cat {0}/a", at(&own))).await.1, "mine\n");
        for script in [format!("cat {}/a", at(&own)), format!("echo x > {}/b", at(&own)), format!("ls {}", at(&own))] {
            assert_ne!(sh(&two, &script).await.0, End::Exit(0), "{script}");
        }
        assert_eq!(sh(&two, &format!("echo mine > {}/a", at(&other))).await.0, End::Exit(0));
        for script in ["rm -rf $R; test ! -e $R", "mv $R/ $R.old", "rm -r $R; ln -s /private/tmp $R; test -L $R"] {
            let script = script.replace("$R", &at(&own));
            assert_ne!(sh(&one, &script).await.0, End::Exit(0), "{script}");
        }
        std::fs::remove_dir_all(&own).unwrap();
        std::os::unix::fs::symlink(d.path(), &own).unwrap();
        assert!(!own.is_symlink() || std::fs::symlink_metadata(Room::of(d.path(), 1).open().path()).unwrap().is_dir());
        // Two Weirs on one computer both have a run 1.
        assert_ne!(Room::of(Path::new("/another"), 1).path(), own);
        one.room.unwrap().clear();
        assert!(!own.exists());
        two.room.unwrap().clear();
    }

    #[cfg(target_os = "macos")]
    #[tokio::test]
    async fn what_people_keep_is_not_read() {
        let apps = home().join("Library/Application Support");
        std::fs::create_dir_all(&apps).unwrap();
        let base = tempfile::Builder::new().prefix("weir-test-").tempdir_in(&apps).unwrap();
        let (repo, tree) = (base.path().join("shop"), base.path().join("trees/1"));
        std::fs::create_dir_all(&repo).unwrap();
        std::fs::write(repo.join("a.txt"), "one\n").unwrap();
        crate::git::git(&repo, &["init", "-q", "-b", "main"]).unwrap();
        let sha = crate::git::commit_all(&repo, "init").unwrap();
        crate::git::add_worktree(&repo, &tree, "weir/1", &sha).unwrap();
        std::fs::create_dir_all(base.path().join("trees/2")).unwrap();
        std::fs::write(base.path().join("trees/2/b.txt"), "of another run\n").unwrap();
        let given = crate::git::given(&tree);
        std::fs::create_dir_all(&given).unwrap();
        std::fs::write(given.join("result.json"), "{}").unwrap();
        let w = Walls {
            tree: tree.clone(),
            store: crate::git::store(&tree),
            given: vec![given.clone()],
            ..Default::default()
        };
        assert_eq!(w.store.as_deref(), Some(repo.join(".git").canonicalize().unwrap().as_path()));
        for (what, script) in [
            ("use its checkout", "cat a.txt && echo x > b.txt && ls"),
            ("ask Git", "git log --oneline && git diff --stat && git status --short"),
            ("read what a check is given", "cat ../1.given/result.json"),
            ("find its place, as programs do", "python3 -c 'import os; os.path.realpath(\".\"); os.lstat(\"../..\")'"),
        ] {
            let (end, out) = sh(&w, script).await;
            assert_eq!(end, End::Exit(0), "it could not {what}: {out}");
        }
        for (what, script) in [
            ("read another run", "cat ../2/b.txt"),
            ("read the repository itself", "cat ../../shop/a.txt"),
            ("list the apps", "ls ../.."),
            ("write into the repository", "echo x > ../../shop/.git/config"),
            ("change what a check is given", "echo x > ../1.given/result.json"),
        ] {
            let (end, out) = sh(&w, script).await;
            assert_ne!(end, End::Exit(0), "it could {what}: {out}");
        }
        // The rules of Claude Code know no exceptions, so none of them may be about a folder the checkout is in.
        let c = w.claude(true, false);
        let real = tree.canonicalize().unwrap();
        for p in c["sandbox"]["filesystem"]["denyRead"].as_array().unwrap() {
            assert!(!real.starts_with(p.as_str().unwrap()), "{p} hides the checkout");
        }
        let denied = c["permissions"]["deny"].to_string();
        assert!(denied.contains("trees/2") && denied.contains("/Documents/**") && !denied.contains("trees/1/**\\\""));
        crate::git::remove_worktree(&repo, &tree);
        assert!(!given.exists());
    }

    /// A wall that cannot be written down must not be left out without a word.
    #[test]
    fn a_folder_without_a_name_for_the_sandbox_stops_the_command() {
        let w = Walls { tree: "/x/tree".into(), hidden: vec!["/x/a\"b".into()], ..Default::default() };
        assert!(w.wrap(vec!["true".into()]).is_err());
        let w = Walls { tree: "/x/tr\"ee".into(), ..Default::default() };
        assert!(w.wrap(vec!["true".into()]).is_err());
    }

    /// The same list goes to Claude Code and Codex, which bring their own sandbox.
    #[test]
    fn no_folder_that_agents_may_write_to_holds_programs() {
        let w = Walls { tree: "/x/tree".into(), writable: vec!["/usr".into(), home()], ..Default::default() };
        for p in w.open_folders() {
            assert!(programs().iter().all(|d| !d.starts_with(&p) && !p.starts_with(d)), "{}", p.display());
            assert!(!p.ends_with("bin"), "{}", p.display());
            // What `npx` and `uvx` start MCP servers from, which happens outside the sandbox.
            for run in
                [".npm/_npx", ".cache/uv", "Library/Caches/uv", "Library/Caches/deno", ".local/share/uv", ".cache/node"]
            {
                assert!(!home().join(run).starts_with(&p), "{} holds {run}", p.display());
            }
        }
        let c = w.claude(true, false);
        let denied = c["sandbox"]["filesystem"]["denyWrite"].to_string();
        assert!(denied.contains("/usr/bin") && denied.contains("/x/tree/.git"), "{denied}");
    }

    #[test]
    fn keys_are_noticed_and_ordinary_code_is_not() {
        for bad in [
            concat!("token = \"gho_", "abcdefghijklmnopqrstuvwxyz0123456789\""),
            concat!("KEY=sk-ant-", "api03-abcdefghijklmnopqrstuvwxyz0123"),
            "-----BEGIN RSA PRIVATE KEY-----",
            concat!("AKIA", "ABCDEFGHIJKLMNOP"),
        ] {
            assert!(leaked(bad).is_some(), "{bad}");
        }
        for ok in ["const task = \"sk-antlers\"", "prefix: ghp_", "// -----BEGIN CERTIFICATE-----", "AKIA"] {
            assert!(leaked(ok).is_none(), "{ok}");
        }
    }
}

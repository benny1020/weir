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
    /// The run's own checkout, where programs start. What it holds may change.
    pub tree: PathBuf,
    /// Its checkouts of other repositories, beside that one. They may change as well.
    pub along: Vec<PathBuf>,
    /// The app's data and the settings folder. Never readable or writable.
    pub hidden: Vec<PathBuf>,
    /// Where the checkouts of all runs are.
    pub trees: Vec<PathBuf>,
    /// Extra writable folders from the repository settings.
    pub writable: Vec<PathBuf>,
    /// Files and folders of the home folder that somebody has opened for the repository.
    pub readable: Vec<PathBuf>,
    /// The `.git` that each checkout belongs to. Git has to read it, and only Weir writes there.
    pub stores: Vec<PathBuf>,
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
/// Sign-ins, keys and what somebody has typed. Never opened, also when a folder around them is, and not by a setting.
const PRIVATE: [&str; 66] = [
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
    ".config/git/credentials",
    ".pub-cache/credentials.json",
    ".local/share/uv/credentials",
    ".dotnet/corefx/cryptography",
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
/// What builds and tests start from in the home folder: programs with their libraries, and settings that hold no secrets.
/// All the rest of it is closed: what somebody writes, what other apps keep, other repositories, other runs.
const TOOLS: [&str; 65] = [
    ".gitconfig",
    ".config/git",
    ".gitignore_global",
    ".CFUserTextEncoding",
    ".local/bin",
    ".local/lib",
    // Java, Kotlin, Scala, Android
    ".sdkman/candidates",
    ".jenv",
    ".jabba/jdk",
    ".gradle/jdks",
    ".m2/toolchains.xml",
    ".konan",
    ".ghcup",
    ".opam",
    ".ivy2",
    ".sbt",
    ".android/debug.keystore",
    "Library/Java",
    "Library/Android/sdk",
    "Library/Application Support/Coursier",
    "Library/Caches/Coursier",
    // JavaScript
    ".nvm",
    ".fnm",
    ".volta",
    ".nodenv",
    ".bun",
    ".deno",
    ".cache/node",
    ".cache/prisma",
    ".cache/puppeteer",
    "Library/Application Support/fnm",
    "Library/Caches/Cypress",
    "Library/Caches/deno",
    "Library/Caches/ms-playwright",
    "Library/Caches/node-gyp",
    "Library/pnpm",
    // Python, Ruby
    ".pyenv",
    ".virtualenvs",
    ".cache/uv",
    ".cache/pre-commit",
    ".local/share/uv",
    ".local/pipx",
    "Library/Application Support/virtualenv",
    "Library/Caches/pypoetry",
    ".rbenv",
    ".rvm",
    ".gem/ruby",
    // Rust, Go, .NET, Dart, Swift
    ".rustup",
    ".cargo/bin",
    ".cargo/env",
    ".cargo/config.toml",
    "go/bin",
    ".goenv",
    "Library/Application Support/go",
    ".dotnet",
    ".nuget/packages",
    ".pub-cache",
    "Library/Developer/Xcode",
    "Library/Developer/CoreSimulator",
    // Several of them
    ".asdf",
    ".proto",
    ".local/share/mise",
    "Library/Application Support/mise",
    ".testcontainers.properties",
    "Library/Fonts",
];
/// Where build tools are told which registry to use, and often with which password. They stay closed until somebody
/// opens them for a repository, whatever else is open around them. So it is said when a repository looks like it needs
/// one: these files point to it.
const ASKED: [(&str, &[&str]); 19] = [
    (".npmrc", &["package.json"]),
    (".yarnrc.yml", &["yarn.lock"]),
    (".bunfig.toml", &["bun.lock", "bun.lockb"]),
    (".gradle/gradle.properties", GRADLE),
    (".gradle/init.gradle", GRADLE),
    (".gradle/init.gradle.kts", GRADLE),
    (".gradle/init.d", GRADLE),
    (".m2/settings.xml", &["pom.xml", "build.gradle", "build.gradle.kts"]),
    (".m2/settings-security.xml", &["pom.xml"]),
    (".sbt/.credentials", &["build.sbt"]),
    (".sbt/1.0/credentials.sbt", &["build.sbt"]),
    (".ivy2/.credentials", &["build.sbt"]),
    (".config/pip/pip.conf", PYTHON),
    ("Library/Application Support/pip/pip.conf", PYTHON),
    (".config/uv/uv.toml", PYTHON),
    ("Library/Application Support/pypoetry/config.toml", PYTHON),
    (".pypirc", PYTHON),
    (".bundle/config", &["Gemfile"]),
    (".docker/config.json", &["Dockerfile", "compose.yml", "compose.yaml", "docker-compose.yml"]),
];
const GRADLE: &[&str] = &["build.gradle", "build.gradle.kts", "settings.gradle", "settings.gradle.kts"];
const PYTHON: &[&str] = &["pyproject.toml", "requirements.txt", "setup.py", "uv.lock"];

/// Settings of build tools on this computer that a repository may need, as `~/.npmrc`.
pub fn asked_for(repo: &Path) -> Vec<String> {
    let needs = |marks: &[&str]| marks.iter().any(|m| repo.join(m).exists());
    let there = ASKED.iter().filter(|(file, marks)| needs(marks) && home().join(file).exists());
    there.map(|(file, _)| format!("~/{file}")).collect()
}

/// Which settings a build tool may miss when a registry for packages does not know who asks. A closed file looks as if
/// it were not there, so the tool says this and not which file it wanted. A test of the product can print `401` as well,
/// so only the words of the tools count, and each of them points to its own file and to no other.
pub fn refused_by_registry(line: &str) -> Option<&'static str> {
    let has = |words: &[&str]| words.iter().any(|w| line.contains(w));
    let refused = has(&["401", "403"]);
    [
        (has(&["code E401", "code E403", "ENEEDAUTH", "ERR_PNPM_FETCH_401", "ERR_PNPM_FETCH_403"]), ".npmrc"),
        (has(&["Response Code: 401", "Response Code: 403"]), ".yarnrc.yml"),
        (has(&["401 Error, Credentials not correct"]), "pip.conf"),
        (has(&["pull access denied for"]), ".docker/config.json"),
        (has(&["Could not GET", "Could not HEAD"]) && refused, ".gradle/"),
        (has(&["Could not transfer artifact"]) && refused, ".m2/settings.xml"),
    ]
    .into_iter()
    .find_map(|(yes, file)| yes.then_some(file))
}

/// The path that a line of an error says was closed, for people as `~/…`.
pub fn closed(line: &str) -> Option<String> {
    if !["Operation not permitted", "EPERM", "AccessDenied"].iter().any(|w| line.contains(w)) {
        return None;
    }
    let own = home().to_string_lossy().into_owned();
    let from = &line[line.find(&format!("{own}/"))?..];
    let path = from.split(['\'', '"', '`', ':', ',', ')', ' ']).next()?;
    Some(tilde(Path::new(path)))
}

/// Whether this is a build for tests that is in a sandbox already: a run of Weir that works on Weir. macOS puts no sandbox
/// into another one, and the one around it holds for everything in it. The system is asked and no variable is believed.
pub fn within_another() -> bool {
    #[cfg(target_os = "macos")]
    {
        unsafe extern "C" {
            fn sandbox_check(pid: libc::pid_t, operation: *const libc::c_char, kind: libc::c_int, ...) -> libc::c_int;
        }
        // SAFETY: without an operation it only says whether there is a sandbox around this process.
        cfg!(debug_assertions) && unsafe { sandbox_check(libc::getpid(), std::ptr::null(), 0) } == 1
    }
    #[cfg(not(target_os = "macos"))]
    false
}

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
pub(crate) fn programs() -> Vec<PathBuf> {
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
/// Whether a folder in the home folder holds one program and what belongs to it, and not half of somebody's life. A
/// folder like `~/.docker` has a `bin` next to the sign-ins of its tool. Those that builds need are among the tools.
fn of_one_program(inner: &Path) -> bool {
    let name = inner.file_name().unwrap_or_default().to_string_lossy();
    !name.starts_with('.')
        && !["", "Library", "Documents", "Desktop", "Downloads", "go"].iter().any(|d| inner == Path::new(d))
}
/// Whether a path is, or is in, what stays closed whatever a repository says.
pub fn never_opened(p: &Path) -> bool {
    let p = real(p);
    PRIVATE.iter().any(|c| p.starts_with(real(&home().join(c))))
}

impl Walls {
    /// Every checkout that the run has.
    fn own(&self) -> Vec<PathBuf> {
        std::iter::once(&self.tree).chain(&self.along).cloned().collect()
    }

    /// Caches and extra folders that commands may write to, without those that hold programs or the checkouts of others.
    pub fn open_folders(&self) -> Vec<PathBuf> {
        let mut shut = programs();
        shut.extend(self.trees.iter().map(|p| real(p)));
        let all = CACHES.iter().map(|c| home().join(c)).chain(self.writable.clone()).map(|p| real(&p));
        all.filter(|p| !shut.iter().any(|d| d.starts_with(p) || p.starts_with(d))).collect()
    }

    /// What is closed, apart from what is opened below: the home folder, and the checkouts of the other runs.
    fn closed(&self) -> Vec<PathBuf> {
        std::iter::once(home()).chain(self.trees.clone()).map(|p| real(&p)).collect()
    }
    /// What this run may read all the same.
    fn opened(&self) -> Vec<PathBuf> {
        let h = real(&home());
        let mut out: Vec<PathBuf> = self.own().iter().map(|p| real(p)).collect();
        out.extend(self.stores.iter().chain(&self.given).map(|p| real(p)));
        out.extend(TOOLS.iter().map(|c| real(&h.join(c))));
        out.extend(self.open_folders());
        out.extend(self.readable.iter().map(|p| real(p)));
        // A program comes with its folder: `…/node/bin` needs `…/node/lib`. But `~/bin` does not need all of home.
        for p in programs().into_iter().filter(|p| p.starts_with(&h)) {
            let whole = p.parent().filter(|up| p.ends_with("bin") && up.strip_prefix(&h).is_ok_and(of_one_program));
            out.push(whole.map_or(p.clone(), Path::to_path_buf))
        }
        out.retain(|p| !h.starts_with(p));
        out
    }
    /// Closed whatever is open around it: what is private, and the settings with passwords that nobody has opened.
    fn never(&self) -> Vec<PathBuf> {
        let named: Vec<PathBuf> = self.readable.iter().map(|p| real(p)).collect();
        let asked = ASKED.iter().map(|(file, _)| home().join(file));
        let asked = asked.filter(|p| !named.iter().any(|n| real(p).starts_with(n)));
        PRIVATE.iter().map(|c| home().join(c)).chain(asked).chain(self.hidden.clone()).collect()
    }

    fn profile(&self) -> Result<String> {
        // An opening that cannot be named stays closed. A wall that cannot be named ends it here.
        let open = |list: Vec<PathBuf>| {
            list.iter().filter_map(|p| quoted(p)).map(|q| format!("(subpath {q})")).collect::<Vec<_>>().join(" ")
        };
        let mut write = self.own();
        write.extend([std::env::temp_dir(), "/private/tmp".into(), "/dev".into()]);
        write.extend(self.open_folders());
        // A checkout stays where it is, and so does its `.git`: Weir calls Git in there without any walls, and a link in
        // that place would lead it to somebody's own files.
        let mut stays = String::new();
        for dir in self.own() {
            let tree = quoted(&dir).context("the sandbox has no way to name the checkout")?;
            let git = quoted(&dir.join(".git")).context("the sandbox has no way to name the checkout")?;
            stays += &format!(
                "(deny file-write-create file-write-unlink (literal {tree}))\n\
                 (deny file-write* (literal {git}) (subpath {git}))\n"
            )
        }
        let mut fixed = programs();
        fixed.extend(self.stores.iter().chain(&self.given).cloned());
        let closed = all(&self.closed())?;
        // The checkouts may be in a folder that everybody can write to. Beside each one is what Weir goes by: which
        // `.git` it belongs to, and what its checks are given.
        let others = match self.trees.is_empty() {
            true => String::new(),
            false => format!("(deny file-write* {})\n(allow file-write* {})\n", all(&self.trees)?, all(&self.own())?),
        };
        // Later rules win. So the openings come after what is closed in general, and what is never open comes last.
        // Whether a folder is there may be seen, because programs look at every part of a path on their way. A file that is
        // closed looks as if it were not there, so that a tool does without its settings instead of giving up.
        Ok(format!(
            "(version 1)\n(allow default)\n(deny file-write*)\n(allow file-write* {})\n{others}{stays}\
             (deny file-write* {})\n\
             (deny file-read* {closed})\n\
             (allow file-read-metadata (require-all (require-any {closed}) (require-not (vnode-type REGULAR-FILE))))\n\
             (allow file-read* {})\n\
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
        if within_another() {
            return self.profile().map(|_| argv);
        }
        let mut out = vec!["/usr/bin/sandbox-exec".into(), "-p".into(), self.profile()?];
        out.extend(argv);
        Ok(out)
    }

    /// What a program with rules for each folder is told: where it may write, where it may only read, and what is closed.
    /// The longer path wins.
    pub fn table(&self, write: bool) -> Value {
        let mut out = serde_json::Map::new();
        let mut put = |list: Vec<PathBuf>, how: &str| {
            for p in list {
                out.insert(real(&p).to_string_lossy().into_owned(), how.into());
            }
        };
        put(vec!["/".into()], "read");
        put(self.closed(), "none");
        put(self.opened(), "read");
        let mut own = vec![std::env::temp_dir(), "/private/tmp".into()];
        own.extend(self.room.iter().map(Room::path));
        own.extend(self.open_folders());
        own.extend(self.own().into_iter().filter(|_| write));
        put(own, "write");
        put(programs(), "read");
        let git = self.own().into_iter().map(|p| p.join(".git"));
        put(self.stores.iter().chain(&self.given).cloned().chain(git).collect(), "read");
        put(self.never(), "none");
        Value::Object(out)
    }

    /// Settings for Claude Code: its shell is sandboxed and its file tools are fenced.
    pub fn claude(&self, write: bool, network: bool) -> Value {
        let abs = |p: &Path| real(p).to_string_lossy().into_owned();
        let git: Vec<String> = self.own().iter().map(|p| format!("{}/.git", abs(p))).collect();
        let mut hidden: Vec<String> = self.never().iter().map(|p| abs(p)).collect();
        let mut deny: Vec<String> =
            git.iter().flat_map(|g| [format!("Edit(/{g})"), format!("Edit(/{g}/**)")]).collect();
        for p in &hidden {
            deny.push(format!("Edit(/{p}/**)"))
        }
        for p in &hidden {
            deny.extend([format!("Read(/{p})"), format!("Read(/{p}/**)")])
        }
        hidden.extend(self.closed().iter().map(|p| abs(p)));
        let room = self.room.iter().map(Room::path);
        let mut writable: Vec<String> = self.open_folders().into_iter().chain(room).map(|p| abs(&p)).collect();
        // Where it starts it may write anyway.
        writable.extend(self.along.iter().filter(|_| write).map(|p| abs(p)));
        let readable: Vec<String> = self.opened().iter().map(|p| abs(p)).collect();
        let mut fixed = git;
        fixed.extend(self.stores.iter().map(|p| abs(p)));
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
                // Tests start servers of their own. A port on this computer is not the internet.
                "network": { "allowedDomains": if network { vec!["*"] } else { vec![] }, "allowLocalBinding": true }
            },
            // Its own tools stay in the checkouts. A shell in the sandbox can look into the libraries.
            "permissions": { "deny": deny, "blockReadsOutsideWorkingDirectories": true }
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

    /// In a run of Weir the walls themselves cannot be tried out. The checks of the pull request do that.
    fn untested() -> bool {
        if within_another() {
            eprintln!("left out: there is no sandbox in a sandbox")
        }
        within_another()
    }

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
        if untested() {
            return;
        }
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

    /// Weir calls Git in a checkout without any walls. A link in its place would lead that to somebody's own files.
    #[cfg(target_os = "macos")]
    #[tokio::test]
    async fn a_checkout_stays_where_it_is() {
        if untested() {
            return;
        }
        let base = tempfile::tempdir_in(std::env::var("HOME").unwrap()).unwrap();
        let at = |name: &str| base.path().join(name);
        for d in ["trees/7-repos/shop/.git", "trees/7-repos/common/.git", "private", "cache"] {
            std::fs::create_dir_all(at(d)).unwrap();
        }
        let (shop, common) = (at("trees/7-repos/shop"), at("trees/7-repos/common"));
        std::fs::write(crate::git::pin(&common), "its own").unwrap();
        let w = Walls {
            tree: shop.clone(),
            along: vec![common.clone()],
            trees: vec![at("trees")],
            hidden: vec![crate::git::pin(&shop), crate::git::pin(&common)],
            writable: vec![at("cache")],
            ..Default::default()
        };
        // Both can be worked in, and a build finds the one beside it.
        for script in ["echo x > a.txt", "echo x > ../common/a.txt && cat ../common/a.txt", "mkdir ../common/build"] {
            assert_eq!(sh(&w, script).await.0, End::Exit(0), "{script}");
        }
        for (dir, n) in [(&shop, 1), (&common, 2)] {
            let (dir, old, private) = (dir.display(), at("cache").join(n.to_string()), at("private"));
            let swap = format!("cd / && mv '{dir}' '{0}'; ln -s '{1}' '{dir}'", old.display(), private.display());
            let (_, said) = sh(&w, &swap).await;
            assert!(!old.exists(), "it was moved away:\n{said}")
        }
        for dir in [&shop, &common] {
            assert!(dir.symlink_metadata().is_ok_and(|m| m.is_dir()) && dir.join(".git").is_dir(), "{}", dir.display())
        }
        // Around them nothing can be made or read, and least of all what says where their Git data is.
        for script in [
            "echo x > ../b.txt",
            "mkdir ../another",
            "mv ../common ../old",
            "echo x > ../common.gitdir",
            "cat ../common.gitdir",
            "rm ../common.gitdir",
            "echo x > ../common/.git/config",
            "mv ../common/.git ../common/old",
        ] {
            assert_ne!(sh(&w, script).await.0, End::Exit(0), "{script}");
        }
        // The tools are told the same.
        let (own, near) = (shop.canonicalize().unwrap(), common.canonicalize().unwrap());
        let t = w.table(true);
        let how = |p: &Path| t[p.to_string_lossy().as_ref()].clone();
        assert_eq!((how(&own), how(&near), how(&near.join(".git"))), (json!("write"), json!("write"), json!("read")));
        assert_eq!(
            (how(own.parent().unwrap()), how(&near.with_file_name("common.gitdir"))),
            (json!(null), json!("none"))
        );
        let list =
            |write: bool, k: &str| w.claude(write, false)["sandbox"]["filesystem"][k].as_array().unwrap().clone();
        assert!(list(true, "allowWrite").contains(&json!(near)) && !list(false, "allowWrite").contains(&json!(near)));
        assert!(list(true, "denyWrite").contains(&json!(near.join(".git"))));
        // And a link that got there all the same is not followed.
        std::fs::remove_dir_all(&common).unwrap();
        std::os::unix::fs::symlink(at("private"), &common).unwrap();
        let why = crate::git::commit_all(&common, "x").unwrap_err().to_string();
        assert!(why.contains("there is a link where the checkout"), "{why}");
    }

    /// People's own things stay closed, and what a build needs among them is open: its checkout, which is in
    /// `Application Support`, the repository it belongs to, and the tools.
    #[cfg(target_os = "macos")]
    #[tokio::test]
    async fn each_run_has_its_own_folder_for_passing_things() {
        if untested() {
            return;
        }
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
        if untested() {
            return;
        }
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
            stores: crate::git::store(&tree).into_iter().collect(),
            given: vec![given.clone()],
            ..Default::default()
        };
        assert_eq!(w.stores, [repo.join(".git").canonicalize().unwrap()]);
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
        // Settings with a password in them look as if they were not there, until somebody opens them.
        let settings = base.path().join("npmrc");
        std::fs::write(&settings, "password\n").unwrap();
        assert_eq!(sh(&w, "test ! -e ../../npmrc && ! cat ../../npmrc 2>/dev/null").await.0, End::Exit(0));
        let (_, said) = sh(&w, "cat \"$PWD/../../npmrc\" 2>&1").await;
        assert!(said.contains("Operation not permitted"), "{said}");
        let open = Walls { readable: vec![settings.clone()], ..w.clone() };
        assert_eq!(sh(&open, "cat ../../npmrc").await, (End::Exit(0), "password\n".into()));
        assert_ne!(sh(&open, "echo x > ../../npmrc").await.0, End::Exit(0));

        // The tools are told the same. A closed folder comes with the checkout opened again in it.
        let c = w.claude(true, false);
        let (h, real) = (real(&home()), tree.canonicalize().unwrap());
        let list = |k: &str| c["sandbox"]["filesystem"][k].as_array().unwrap().clone();
        assert!(list("denyRead").contains(&json!(h)) && list("allowRead").contains(&json!(real)));
        assert!(!list("allowRead").iter().any(|p| h.starts_with(p.as_str().unwrap())), "all of home is open");
        assert_eq!(c["permissions"]["blockReadsOutsideWorkingDirectories"], true);
        let t = w.table(true);
        let how = |p: &Path| t[p.to_string_lossy().as_ref()].clone();
        assert_eq!((how(&h), how(&real), how(&real.join(".git"))), (json!("none"), json!("write"), json!("read")));
        assert_eq!(how(&h.join(".ssh")), "none");
        assert_eq!(w.table(false)[real.to_string_lossy().as_ref()], "read");
        crate::git::remove_worktree(&repo, &tree);
        assert!(!given.exists());
    }

    /// A folder for the checkouts that somebody has chosen may be anywhere, also outside of the home folder.
    #[cfg(target_os = "macos")]
    #[tokio::test]
    async fn runs_are_closed_to_each_other_wherever_they_are() {
        if untested() {
            return;
        }
        let trees = tempfile::tempdir().unwrap();
        let walls = |run: &str| {
            let tree = trees.path().join(run);
            std::fs::create_dir_all(tree.join(".git")).unwrap();
            std::fs::write(tree.join("a.txt"), run).unwrap();
            Walls { tree, trees: vec![trees.path().into()], ..Default::default() }
        };
        let (one, _two) = (walls("1"), walls("2"));
        assert_eq!(sh(&one, "cat a.txt").await.0, End::Exit(0));
        assert_eq!(sh(&one, "echo x > b.txt && mkdir -p c && rm b.txt").await.0, End::Exit(0));
        std::fs::write(trees.path().join("2.gitdir"), "its own").unwrap();
        for script in [
            "cat ../2/a.txt",
            "ls ..",
            "test -e ../2/a.txt",
            // This folder is in the one for temporary files, which commands may write to.
            "echo x > ../2.gitdir",
            "echo x > ../3.gitdir",
            "mv ../2 ../4",
        ] {
            assert_ne!(sh(&one, script).await.0, End::Exit(0), "{script}");
        }
        assert_eq!(std::fs::read_to_string(trees.path().join("2.gitdir")).unwrap(), "its own");
        // Not by a setting either: the tools are given the same list, and cannot open one folder in a closed one.
        let wide = Walls { writable: vec![trees.path().into(), trees.path().join("2")], ..one.clone() };
        assert!(!wide.open_folders().iter().any(|p| p.starts_with(real(trees.path()))), "{:?}", wide.open_folders());
    }

    /// What is around a file with a password can be open for many reasons. The file is not, until somebody says so.
    #[test]
    fn a_password_stays_closed_in_an_open_folder() {
        let at = |c: &str| real(&home().join(c));
        let open = |w: &Walls, p: &Path| {
            let longest = |l: Vec<PathBuf>| {
                l.iter().map(|x| real(x)).filter(|x| p.starts_with(x)).map(|x| x.as_os_str().len()).max()
            };
            longest(w.opened()).is_some() && longest(w.never()).is_none()
        };
        let all = ["", ".docker", ".gradle", ".config", ".sbt", ".ivy2"].map(at).to_vec();
        for w in [Walls::default(), Walls { writable: all, ..Default::default() }] {
            for (file, _) in ASKED {
                assert!(!open(&w, &at(file)), "{file}");
                assert_eq!(w.table(true)[at(file).to_string_lossy().as_ref()], "none", "{file}");
            }
            for file in
                [".config/git/credentials", ".pub-cache/credentials.json", ".ssh/id_rsa", ".config/gh/hosts.yml"]
            {
                assert!(!open(&w, &at(file)), "{file}");
            }
        }
        // Somebody opens the file, or the folder that it is in. What is private is not theirs to open.
        for named in [".docker/config.json", ".docker"] {
            let w = Walls { readable: vec![at(named), at(".ssh"), at(".config/gh")], ..Default::default() };
            assert!(open(&w, &at(".docker/config.json")) && !open(&w, &at(".npmrc")), "{named}");
            assert!(!open(&w, &at(".ssh/id_rsa")) && !open(&w, &at(".config/gh/hosts.yml")), "{named}");
        }
        assert!(never_opened(&at(".ssh/id_rsa")) && !never_opened(&at(".npmrc")) && !never_opened(&at(".config")));
        // `~/.docker/bin` is a folder of programs, and so is `~/node/bin`. Only the second one is a program as a whole.
        for (folder, whole) in [(".docker", false), (".claude", false), ("go", false), ("node", true), ("a/.b/c", true)]
        {
            assert_eq!(of_one_program(Path::new(folder)), whole, "{folder}");
        }
    }

    #[test]
    fn a_repository_is_told_which_settings_it_may_need() {
        let line = format!("npm error EPERM: operation not permitted, open '{}/.npmrc'", home().display());
        assert_eq!(closed(&line).as_deref(), Some("~/.npmrc"));
        assert_eq!(closed("cat: /etc/master.passwd: Permission denied"), None);
        for (line, file) in [
            ("npm error code E401", ".npmrc"),
            ("> Could not GET 'https://repo.example.com/a.pom'. Received status code 401 from server", ".gradle/"),
            ("Could not transfer artifact a:b:pom:1 from/to own (https://x): status code: 403", ".m2/settings.xml"),
        ] {
            assert_eq!(refused_by_registry(line), Some(file), "{line}");
            assert!(ASKED.iter().any(|(f, _)| f.contains(file)), "{file} is nothing that can be opened");
        }
        for line in ["expected 401 to equal 200", "GET /orders 403 Forbidden", "Could not GET 'https://x/': timed out"]
        {
            assert_eq!(refused_by_registry(line), None, "{line}");
        }
        let repo = tempfile::tempdir().unwrap();
        assert_eq!(asked_for(repo.path()), Vec::<String>::new());
        for (file, marks) in ASKED {
            assert!(!marks.is_empty() && !TOOLS.contains(&file), "{file} is open for everybody");
        }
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

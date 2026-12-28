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

use serde_json::{Value, json};

#[derive(Debug, Clone, Default)]
pub struct Walls {
    /// The run's own checkout: the one place that may change.
    pub tree: PathBuf,
    /// The app's data and the settings folder. Never readable or writable.
    pub hidden: Vec<PathBuf>,
    /// Extra writable folders from the repository settings.
    pub writable: Vec<PathBuf>,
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
const PRIVATE: [&str; 13] = [
    ".config/gh",
    ".config/gcloud",
    ".config/op",
    ".ssh",
    ".aws",
    ".azure",
    ".kube",
    ".gnupg",
    ".netrc",
    ".git-credentials",
    ".codex/auth.json",
    ".claude/.credentials.json",
    "Library/Keychains",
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
/// A path as a Seatbelt string. Anything that could end the string is refused.
fn quoted(p: &Path) -> Option<String> {
    let s = real(p).to_string_lossy().into_owned();
    (!s.contains(['"', '\\', '\n'])).then(|| format!("\"{s}\""))
}

impl Walls {
    /// Caches and extra folders that commands may write to, without those that hold programs.
    pub fn open_folders(&self) -> Vec<PathBuf> {
        let programs = programs();
        let all = CACHES.iter().map(|c| home().join(c)).chain(self.writable.clone()).map(|p| real(&p));
        all.filter(|p| !programs.iter().any(|d| d.starts_with(p) || p.starts_with(d))).collect()
    }

    fn profile(&self) -> String {
        let h = home();
        let sub = |list: Vec<PathBuf>| {
            list.iter().filter_map(|p| quoted(p)).map(|q| format!("(subpath {q})")).collect::<Vec<_>>().join(" ")
        };
        let mut write = vec![self.tree.clone(), std::env::temp_dir(), "/private/tmp".into(), "/dev".into()];
        write.extend(self.open_folders());
        let mut hide: Vec<PathBuf> = PRIVATE.iter().map(|c| h.join(c)).collect();
        hide.extend(self.hidden.clone());
        // Later rules win, so the walls come after the openings.
        format!(
            "(version 1)\n(allow default)\n(deny file-write*)\n(allow file-write* {})\n\
             (deny file-write* (literal {git}) (subpath {git}) {})\n(deny file-read* file-write* {})\n\
             (deny mach-lookup (global-name \"com.apple.SecurityServer\") \
             (global-name \"com.apple.securityd.xpc\") (global-name \"com.apple.secd\"))\n",
            sub(write),
            sub(programs()),
            sub(hide),
            git = quoted(&self.tree.join(".git")).unwrap_or_else(|| "\"/dev/null/none\"".into())
        )
    }

    /// Wrap a command the core runs itself.
    pub fn wrap(&self, argv: Vec<String>) -> Vec<String> {
        if !cfg!(target_os = "macos") {
            return argv;
        }
        let mut out = vec!["/usr/bin/sandbox-exec".into(), "-p".into(), self.profile()];
        out.extend(argv);
        out
    }

    /// Settings for Claude Code: its shell is sandboxed and its file tools are fenced.
    pub fn claude(&self, write: bool, network: bool) -> Value {
        let abs = |p: &Path| real(p).to_string_lossy().into_owned();
        let tree = abs(&self.tree);
        let hidden: Vec<String> =
            PRIVATE.iter().map(|c| abs(&home().join(c))).chain(self.hidden.iter().map(|p| abs(p))).collect();
        let mut deny = vec![format!("Edit(/{tree}/.git)"), format!("Edit(/{tree}/.git/**)")];
        for p in &hidden {
            deny.extend([format!("Read(/{p})"), format!("Read(/{p}/**)"), format!("Edit(/{p}/**)")])
        }
        let writable: Vec<String> = self.open_folders().iter().map(|p| abs(p)).collect();
        let mut fixed = vec![format!("{tree}/.git")];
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
                "filesystem": { "denyRead": hidden, "denyWrite": fixed, "allowWrite": writable },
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
            argv: w.wrap(vec!["sh".into(), "-c".into(), script.into()]),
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
        let w = Walls { tree: tree.clone(), hidden: vec![data.clone()], writable: vec![] };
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

    /// The same list goes to Claude Code and Codex, which bring their own sandbox.
    #[test]
    fn no_folder_that_agents_may_write_to_holds_programs() {
        let w = Walls { tree: "/x/tree".into(), hidden: vec![], writable: vec!["/usr".into(), home()] };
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

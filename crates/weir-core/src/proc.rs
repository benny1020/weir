//! Running other programs without letting them hurt the app.
//!
//! Every child gets its own process group, so a timeout or a cancel also ends
//! whatever the child started. Output is read line by line with a size cap.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::process::Stdio;
use std::sync::OnceLock;
use std::time::Duration;

use anyhow::{Context as _, Result};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWriteExt};
use tokio::process::Command;
use tokio::sync::mpsc;
use tokio::time::{Instant, sleep_until, timeout};
use tokio_util::sync::CancellationToken;

const LINE_CAP: usize = 8 << 20;
const GRACE: Duration = Duration::from_secs(2);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stream {
    Out,
    Err,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum End {
    Exit(i32),
    Timeout,
    Cancelled,
}

#[derive(Default)]
pub struct Job {
    pub argv: Vec<String>,
    pub dir: PathBuf,
    /// Added on top of the base environment.
    pub env: BTreeMap<String, String>,
    pub stdin: Vec<u8>,
    /// Written to stdin on cancel, before the process group is ended.
    pub cancel_line: Option<String>,
    pub limit: Duration,
    /// Told the process group when it starts (true) and once it is gone (false).
    pub track: Option<Track>,
}

pub type Track = std::sync::Arc<dyn Fn(i32, bool) + Send + Sync>;

/// `PATH` as the user's own shell sees it. Apps opened from the Finder only get
/// the system folders, which would hide `claude`, `codex`, `gh` and `node`.
pub fn path_var() -> &'static str {
    static PATH: OnceLock<String> = OnceLock::new();
    PATH.get_or_init(|| {
        let mut dirs: Vec<String> = vec![];
        let mut add = |list: &str| {
            for d in list.split(':') {
                if d.starts_with('/') && !dirs.iter().any(|x| x == d) {
                    dirs.push(d.into())
                }
            }
        };
        add(&std::env::var("PATH").unwrap_or_default());
        add(login().get("PATH").map_or("", String::as_str));
        let home = std::env::var("HOME").unwrap_or_default();
        add(&format!(
            "/opt/homebrew/bin:/usr/local/bin:{home}/.local/bin:{home}/.cargo/bin:/usr/bin:/bin:/usr/sbin:/sbin"
        ));
        dirs.join(":")
    })
}

/// How programs get out of a network with a proxy, and the certificates that it signs with.
const NETWORK: [&str; 11] = [
    "HTTPS_PROXY",
    "HTTP_PROXY",
    "NO_PROXY",
    "ALL_PROXY",
    "https_proxy",
    "http_proxy",
    "no_proxy",
    "all_proxy",
    "NODE_EXTRA_CA_CERTS",
    "SSL_CERT_FILE",
    "CURL_CA_BUNDLE",
];

/// `PATH` and the way out of the network, as the user's own shell has them. Asked once.
fn login() -> &'static BTreeMap<String, String> {
    static LOGIN: OnceLock<BTreeMap<String, String>> = OnceLock::new();
    LOGIN.get_or_init(|| {
        if std::env::var_os("WEIR_NO_LOGIN_PATH").is_some() {
            return BTreeMap::new();
        }
        ask_login().unwrap_or_default()
    })
}
fn ask_login() -> Option<BTreeMap<String, String>> {
    let shell = std::env::var("SHELL").ok()?;
    let say = |name: &str| format!("printf '\\n__weir__{name}=%s\\n' \"${name}\"");
    let script = std::iter::once("PATH").chain(NETWORK).map(say).collect::<Vec<_>>().join("; ");
    let mut child = std::process::Command::new(shell)
        .args(["-lic", &script])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    for _ in 0..60 {
        if child.try_wait().ok()?.is_some() {
            let out = child.wait_with_output().ok()?;
            let said = String::from_utf8_lossy(&out.stdout);
            let found = said.lines().filter_map(|l| l.strip_prefix("__weir__")?.split_once('='));
            return Some(found.filter(|(_, v)| !v.is_empty()).map(|(k, v)| (k.into(), v.into())).collect());
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    let _ = child.kill();
    None
}

/// When a process started, to tell it apart from a later one with the same number.
pub fn started(pid: i32) -> Option<String> {
    let out = std::process::Command::new("/bin/ps").args(["-o", "lstart=", "-p", &pid.to_string()]).output().ok()?;
    Some(String::from_utf8_lossy(&out.stdout).trim().to_string()).filter(|s| !s.is_empty())
}

/// End a process group left behind by an earlier run of the app.
pub fn end_group(group: i32) {
    signal(group, libc::SIGKILL)
}

pub fn which(name: &str) -> Option<PathBuf> {
    if name.contains('/') {
        return Some(PathBuf::from(name)).filter(|p| p.exists());
    }
    path_var().split(':').map(|d| PathBuf::from(d).join(name)).find(|p| p.is_file())
}

/// Little enough that nothing private gets along. The token of `weir serve` never reaches a child: whoever holds it can
/// approve.
fn base_env(cmd: &mut Command) {
    cmd.env_clear();
    for k in ["HOME", "LANG", "LC_ALL", "TMPDIR", "USER", "SHELL"] {
        if let Some(v) = std::env::var_os(k) {
            cmd.env(k, v);
        }
    }
    for k in NETWORK {
        if let Some(v) = std::env::var(k).ok().or_else(|| login().get(k).cloned()) {
            cmd.env(k, v);
        }
    }
    cmd.env("PATH", path_var());
}

async fn pump(mut from: impl AsyncRead + Unpin, which: Stream, to: mpsc::Sender<(Stream, String)>) {
    let (mut buf, mut line, mut cut) = ([0u8; 16384], Vec::new(), false);
    while let Ok(n) = from.read(&mut buf).await {
        if n == 0 {
            break;
        }
        for part in buf[..n].split_inclusive(|b| *b == b'\n') {
            let room = LINE_CAP.saturating_sub(line.len());
            if part.len() > room {
                cut = true
            }
            line.extend_from_slice(&part[..part.len().min(room)]);
            if part.ends_with(b"\n") {
                while line.last().is_some_and(|b| matches!(b, b'\n' | b'\r')) {
                    line.pop();
                }
                let mut text = String::from_utf8_lossy(&line).into_owned();
                if cut {
                    text.push_str(" … (line cut)");
                }
                if to.send((which, text)).await.is_err() {
                    return;
                }
                line.clear();
                cut = false;
            }
        }
    }
    if !line.is_empty() {
        let _ = to.send((which, String::from_utf8_lossy(&line).into_owned())).await;
    }
}

fn signal(group: i32, sig: i32) {
    if group > 1 {
        unsafe {
            libc::kill(-group, sig);
        }
    }
}

/// Ends the group when the future is dropped, so nothing outlives its step.
struct Group(i32, Option<Track>);
impl Drop for Group {
    fn drop(&mut self) {
        signal(self.0, libc::SIGKILL);
        if let Some(t) = &self.1 {
            t(self.0, false)
        }
    }
}

/// Run a job. `on_line` returns true once it has what it needs.
pub async fn run(job: Job, cancel: &CancellationToken, mut on_line: impl FnMut(Stream, &str) -> bool) -> Result<End> {
    let (name, args) = job.argv.split_first().context("nothing to run")?;
    let program = which(name).with_context(|| format!("`{name}` is not installed or not on PATH"))?;
    let mut cmd = Command::new(program);
    cmd.args(args)
        .current_dir(&job.dir)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .process_group(0);
    base_env(&mut cmd);
    cmd.envs(&job.env);
    let mut child = cmd.spawn().with_context(|| format!("could not start `{name}`"))?;
    let group = Group(child.id().map_or(0, |i| i as i32), job.track);
    if let Some(t) = &group.1 {
        t(group.0, true)
    }

    let (tx, mut rx) = mpsc::channel(256);
    tokio::spawn(pump(child.stdout.take().unwrap(), Stream::Out, tx.clone()));
    tokio::spawn(pump(child.stderr.take().unwrap(), Stream::Err, tx));
    let mut stdin = child.stdin.take();
    let keep = job.cancel_line.is_some();
    let input = job.stdin;
    // Written beside the reads: a child that talks before it listens must not block us.
    let writer = tokio::spawn(async move {
        if let Some(w) = stdin.as_mut() {
            let _ = w.write_all(&input).await;
            let _ = w.flush().await;
        }
        if keep { stdin } else { None }
    });

    let deadline = Instant::now() + job.limit;
    let mut end = None;
    let mut done = false;
    let mut exited = None;
    loop {
        tokio::select! {
            biased;
            _ = cancel.cancelled(), if end.is_none() => { end = Some(End::Cancelled); break }
            _ = sleep_until(deadline) => { end = Some(End::Timeout); break }
            line = rx.recv() => match line {
                Some((s, l)) => if on_line(s, &l) { done = true; break },
                None => break,
            },
            st = child.wait(), if exited.is_none() => {
                exited = Some(st?);
                // Something the child started may still hold the pipe. Take what is there and go.
                while let Ok(Some((s, l))) = timeout(Duration::from_millis(300), rx.recv()).await {
                    if on_line(s, &l) {
                        break;
                    }
                }
                break
            }
        }
    }
    let pipe = if keep {
        timeout(Duration::from_millis(200), writer).await.ok().and_then(Result::ok).flatten()
    } else {
        writer.abort();
        None
    };
    if end.is_some() || done {
        if let (Some(mut w), Some(l), true) = (pipe, &job.cancel_line, end.is_some()) {
            let _ = timeout(GRACE, w.write_all(format!("{l}\n").as_bytes())).await;
        } else if end.is_some() {
            signal(group.0, libc::SIGTERM)
        }
        let _ = timeout(GRACE, async { while rx.recv().await.is_some() {} }).await;
    }
    let status = match exited {
        Some(s) => Some(s),
        None => timeout(if end.is_some() || done { GRACE } else { Duration::from_secs(5) }, child.wait())
            .await
            .ok()
            .and_then(Result::ok),
    };
    drop(group);
    if status.is_none() {
        let _ = child.wait().await;
    }
    Ok(end.unwrap_or_else(|| End::Exit(if done { 0 } else { status.and_then(|s| s.code()).unwrap_or(-1) })))
}

/// Hides secret values in anything that is saved or shown.
#[derive(Clone, Default)]
pub struct Redact(Vec<String>);
impl Redact {
    pub fn new(values: impl IntoIterator<Item = String>) -> Self {
        let mut v: Vec<String> = values.into_iter().filter(|s| s.len() >= 4).collect();
        // A key of several lines comes out line by line.
        let lines = v.iter().filter(|s| s.contains('\n')).flat_map(|s| s.lines()).map(str::trim);
        v.extend(lines.filter(|l| l.len() >= 8).map(String::from).collect::<Vec<_>>());
        v.sort_by_key(|s| std::cmp::Reverse(s.len()));
        Redact(v)
    }
    pub fn text(&self, s: &str) -> String {
        let mut t = s.to_string();
        for v in &self.0 {
            if t.contains(v.as_str()) {
                t = t.replace(v.as_str(), "•••");
            }
        }
        t
    }
    pub fn value(&self, v: &serde_json::Value) -> serde_json::Value {
        use serde_json::Value::*;
        match v {
            String(s) => String(self.text(s)),
            Array(a) => Array(a.iter().map(|x| self.value(x)).collect()),
            Object(o) => Object(o.iter().map(|(k, x)| (k.clone(), self.value(x))).collect()),
            other => other.clone(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sh(script: &str, secs: f64) -> Job {
        Job {
            argv: vec!["sh".into(), "-c".into(), script.into()],
            dir: ".".into(),
            limit: Duration::from_secs_f64(secs),
            ..Default::default()
        }
    }

    #[tokio::test]
    async fn collects_lines_and_the_exit_code() {
        let mut got = vec![];
        let end = run(sh("echo one; echo two >&2; printf three; exit 3", 5.0), &CancellationToken::new(), |s, l| {
            got.push((s, l.to_string()));
            false
        })
        .await
        .unwrap();
        assert_eq!(end, End::Exit(3));
        assert!(
            got.contains(&(Stream::Out, "one".into()))
                && got.contains(&(Stream::Err, "two".into()))
                && got.contains(&(Stream::Out, "three".into()))
        );
    }

    #[tokio::test]
    async fn a_timeout_ends_the_whole_family() {
        let mark = std::env::temp_dir().join(format!("weir-family-{}", std::process::id()));
        let started = std::time::Instant::now();
        let end = run(
            sh(&format!("(sleep 5; touch {}) & sleep 30", mark.display()), 0.3),
            &CancellationToken::new(),
            |_, _| false,
        )
        .await
        .unwrap();
        assert_eq!(end, End::Timeout);
        assert!(started.elapsed() < Duration::from_secs(4));
        tokio::time::sleep(Duration::from_millis(5200).saturating_sub(started.elapsed())).await;
        assert!(!mark.exists(), "a grandchild outlived its step");
    }

    #[tokio::test]
    async fn a_background_child_does_not_hold_the_step_open() {
        let started = std::time::Instant::now();
        assert_eq!(
            run(sh("sleep 20 & echo ready", 15.0), &CancellationToken::new(), |_, _| false).await.unwrap(),
            End::Exit(0)
        );
        assert!(started.elapsed() < Duration::from_secs(3));
    }

    #[tokio::test]
    async fn a_big_input_to_a_talkative_child_does_not_lock_up() {
        let mut job = sh("head -c 300000 /dev/zero | tr '\\0' 'x'; echo; wc -c", 10.0);
        job.stdin = vec![b'a'; 1_000_000];
        let mut n = 0;
        assert_eq!(
            run(job, &CancellationToken::new(), |_, l| {
                n = n.max(l.len());
                false
            })
            .await
            .unwrap(),
            End::Exit(0)
        );
        assert_eq!(n, 300_000);
    }

    #[tokio::test]
    async fn children_do_not_see_the_app_environment() {
        unsafe { std::env::set_var("WEIR_TOKEN", "approve-everything") };
        unsafe { std::env::set_var("https_proxy", "http://proxy.example.com:3128") };
        let mut seen = String::new();
        run(sh("env", 5.0), &CancellationToken::new(), |_, l| {
            seen += &format!("{l}\n");
            false
        })
        .await
        .unwrap();
        assert!(!seen.contains("approve-everything"));
        assert!(seen.contains("https_proxy=http://proxy.example.com:3128"), "nothing gets past a proxy like this");
    }

    #[test]
    fn secrets_are_hidden_longest_first() {
        let r = Redact::new(["tokn".to_string(), "tokn-long".into(), "ab".into()]);
        assert_eq!(r.text("a tokn-long tokn ab"), "a ••• ••• ab");
    }

    #[test]
    fn a_key_of_several_lines_is_hidden_line_by_line() {
        let key = "-----BEGIN KEY-----\nabcdefghijkl\nxy\n-----END KEY-----\n";
        let hide = Redact::new([key.to_string()]);
        assert_eq!(hide.text("got abcdefghijkl"), "got •••");
        assert_eq!(hide.text(key), "•••");
        assert_eq!(hide.text("xy stays, as it is in every other word"), "xy stays, as it is in every other word");
    }
}

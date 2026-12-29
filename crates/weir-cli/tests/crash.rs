//! Ends the real process with `kill -9` at awkward moments and starts it again.
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

const TOKEN: &str = "a-token-only-this-test-knows";
struct Weir {
    child: Child,
    port: u16,
}
impl Weir {
    fn start(dir: &Path) -> Weir {
        let mut child = Command::new(env!("CARGO_BIN_EXE_weir"))
            .args(["serve", "--port", "0", "--home"])
            .arg(dir.join("home"))
            .arg("--data")
            .arg(dir.join("data"))
            .env("WEIR_TOKEN", TOKEN)
            .env("WEIR_NO_LOGIN_PATH", "1")
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let mut line = String::new();
        BufReader::new(child.stdout.take().unwrap()).read_line(&mut line).unwrap();
        let port = line.split("127.0.0.1:").nth(1).unwrap().split('/').next().unwrap().parse().unwrap();
        Weir { child, port }
    }
    fn raw(&self, head: &str, body: &str) -> String {
        let mut s = TcpStream::connect(("127.0.0.1", self.port)).unwrap();
        write!(s, "POST /api/call HTTP/1.1\r\n{head}Content-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len())
            .unwrap();
        let mut out = String::new();
        s.read_to_string(&mut out).unwrap();
        out
    }
    fn call(&self, method: &str, params: Value) -> Value {
        let r = self.raw(
            &format!("Host: 127.0.0.1:{}\r\nx-weir-token: {TOKEN}\r\n", self.port),
            &json!({"method": method, "params": params}).to_string(),
        );
        let v: Value = serde_json::from_str(r.split("\r\n\r\n").nth(1).unwrap()).unwrap();
        assert!(v["error"].is_null(), "{method}: {v}");
        v["ok"].clone()
    }
    fn until(&self, id: &Value, f: impl Fn(&Value) -> bool) -> Value {
        let t = Instant::now();
        loop {
            let v = self.call("runs.get", json!({"id": id}));
            if f(&v) {
                return v;
            }
            assert!(t.elapsed() < Duration::from_secs(25), "{v:#}");
            std::thread::sleep(Duration::from_millis(15))
        }
    }
    fn kill(mut self) {
        self.child.kill().unwrap();
        self.child.wait().unwrap();
    }
}
impl Drop for Weir {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn lab(yaml: &str) -> (tempfile::TempDir, PathBuf) {
    // In /private/tmp, which commands behind the walls may write to.
    let d = tempfile::tempdir_in("/private/tmp").unwrap();
    let h = d.path().join("home");
    let put = |p: &str, t: &str| {
        let p = h.join(p);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, t).unwrap()
    };
    let count = d.path().join("count");
    std::fs::write(&count, "").unwrap();
    put("pipelines/p.yml", &yaml.replace("COUNT", count.to_str().unwrap()));
    put(
        "extensions/x/1.0.0/extension.yml",
        "api: 1\nname: x\nversion: 1.0.0\nrun: [sh, main.sh]\nsteps:\n  - { id: send, changes_outside: true }\n",
    );
    put(
        "extensions/x/1.0.0/main.sh",
        &format!(
            "read l; echo sent >> {0}; sleep 1.5; echo late >> {0}; echo '{{\"id\":1,\"result\":{{}}}}'",
            count.display()
        ),
    );
    (d, count)
}
fn lines(p: &Path, what: &str) -> usize {
    std::fs::read_to_string(p).unwrap().lines().filter(|l| *l == what).count()
}

#[test]
fn a_run_survives_being_killed_over_and_over() {
    let steps: String = (1..=6)
        .map(|i| {
            format!(
                "  - {{ id: s{i}, use: core/command, with: {{ run: \"echo s{i} >> COUNT; sleep 0.25; \
        echo e{i} >> COUNT\" }} }}\n"
            )
        })
        .collect();
    let (d, count) = lab(&format!("version: 1\nname: P\nsteps:\n{steps}"));
    let mut w = Weir::start(d.path());
    w.call("pipelines.deploy", json!({"id": "p"}));
    let id = w.call("runs.start", json!({"pipeline": "p", "request": "go"}))["run"].clone();
    // Different moments each time: before, inside and right after a step.
    for wait in [40, 610, 130, 480, 290, 350, 90] {
        std::thread::sleep(Duration::from_millis(wait));
        w.kill();
        w = Weir::start(d.path());
    }
    let v = w.until(&id, |v| v["run"]["status"] == "done");
    let all = v["steps"].as_array().unwrap();
    for i in 1..=6 {
        let of = |st: &str| all.iter().filter(|s| s["step"] == format!("s{i}") && s["status"] == st).count();
        assert_eq!(of("done"), 1, "s{i} counted twice");
        // A finished step never starts again: it started once for each attempt on record.
        assert!(lines(&count, &format!("s{i}")) <= of("done") + of("interrupted"), "s{i} ran without a record");
        assert!(lines(&count, &format!("e{i}")) >= 1);
    }
    let done: Vec<&str> = all.iter().filter(|s| s["status"] == "done").map(|s| s["step"].as_str().unwrap()).collect();
    assert_eq!(done, ["s1", "s2", "s3", "s4", "s5", "s6"]);
    assert!(all.iter().any(|s| s["status"] == "interrupted"), "the test never hit a working step");
}

#[test]
fn what_a_crash_leaves_running_is_ended_and_outside_work_is_not_repeated() {
    // What is running on the computer cannot be asked for in there.
    if weir_core::sandbox::within_another() {
        return eprintln!("left out: there is no sandbox in a sandbox");
    }
    let (d, count) = lab(r#"version: 1
name: P
steps:
  - { id: send, use: x/send@1 }
  - { id: after, use: core/command, with: { run: "echo after >> COUNT" } }
"#);
    let w = Weir::start(d.path());
    w.call("pipelines.deploy", json!({"id": "p"}));
    let id = w.call("runs.start", json!({"pipeline": "p", "request": "go"}))["run"].clone();
    let t = Instant::now();
    while lines(&count, "sent") == 0 {
        assert!(t.elapsed() < Duration::from_secs(10));
        std::thread::sleep(Duration::from_millis(10))
    }
    w.kill();
    let w = Weir::start(d.path());
    let v = w.until(&id, |v| v["run"]["status"] == "waiting");
    assert_eq!((v["wait"]["kind"].as_str(), v["steps"][0]["status"].as_str()), (Some("unclear"), Some("unclear")));
    std::thread::sleep(Duration::from_millis(1800));
    assert_eq!(
        (lines(&count, "sent"), lines(&count, "late"), lines(&count, "after")),
        (1, 0, 0),
        "the old process went on, or it was sent twice"
    );
    // The question is still there after another crash. A person says that it went through.
    w.kill();
    let w = Weir::start(d.path());
    let v = w.until(&id, |v| v["wait"]["kind"] == "unclear");
    w.call("waits.decide", json!({"id": v["wait"]["id"], "decision": {"action": "skip"}}));
    w.until(&id, |v| v["run"]["status"] == "done");
    assert_eq!((lines(&count, "sent"), lines(&count, "after")), (1, 1));
}

#[test]
fn the_door_is_closed_to_everyone_else() {
    let (d, _) = lab("version: 1\nname: P\nsteps:\n  - { id: a, use: core/approval }\n");
    let w = Weir::start(d.path());
    let own = format!("127.0.0.1:{}", w.port);
    let body = r#"{"method":"overview","params":{}}"#;
    let ok = |h: &str| w.raw(h, body).starts_with("HTTP/1.1 200");
    assert!(ok(&format!("Host: {own}\r\nx-weir-token: {TOKEN}\r\n")));
    assert!(!ok(&format!("Host: {own}\r\n")), "no token");
    assert!(!ok(&format!("Host: {own}\r\nx-weir-token: wrong\r\n")));
    assert!(!ok(&format!("Host: evil.example\r\nx-weir-token: {TOKEN}\r\n")), "a name that points here");
    assert!(!ok(&format!("Host: {own}\r\nOrigin: https://evil.example\r\nx-weir-token: {TOKEN}\r\n")), "another page");
    // A second engine on the same data refuses to start, and the command line cannot approve.
    let run = |args: &[&str]| {
        let o = Command::new(env!("CARGO_BIN_EXE_weir"))
            .args(args)
            .arg("--home")
            .arg(d.path().join("home"))
            .arg("--data")
            .arg(d.path().join("data"))
            .env("WEIR_NO_LOGIN_PATH", "1")
            .output()
            .unwrap();
        (o.status.success(), String::from_utf8_lossy(&o.stdout).into_owned() + &String::from_utf8_lossy(&o.stderr))
    };
    assert!(run(&["serve", "--port", "0"]).1.contains("already running"));
    assert!(!run(&["approve", "1"]).0);
    w.call("pipelines.deploy", json!({"id": "p"}));
    // Work added by the command line is moved by the engine that is already there.
    assert!(run(&["run", "p", "from the terminal"]).1.contains("picks it up"));
    w.until(&json!(1), |v| v["run"]["status"] == "waiting");
}

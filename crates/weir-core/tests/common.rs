#![allow(dead_code)]
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use serde_json::{Value, json};
use weir_core::engine::{Core, Options};
use weir_core::git;
use weir_core::secrets::Memory;
use weir_core::store::now;
use weir_core::triggers::{NewRun, queue};

pub struct Lab {
    pub dir: tempfile::TempDir,
    pub core: Arc<Core>,
}

pub const AGENTS: [&str; 5] = ["architect", "reviewer", "security", "developer", "helper"];

pub fn write(p: PathBuf, s: &str) {
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(p, s).unwrap()
}

impl Lab {
    pub async fn new(pipeline: &str, demo: Value) -> Lab {
        Self::with(pipeline, demo, |_| {}).await
    }
    pub async fn with(pipeline: &str, demo: Value, more: impl FnOnce(&Path)) -> Lab {
        let dir = tempfile::tempdir().unwrap();
        let (home, repo) = (dir.path().join("home"), dir.path().join("repo"));
        std::fs::create_dir_all(&repo).unwrap();
        git::git(&repo, &["init", "-q", "-b", "main"]).unwrap();
        write(repo.join("src/order.txt"), "cancel()\n");
        write(repo.join("test/order.test.txt"), "expects a reason\n");
        write(repo.join("check.sh"), "grep -q reason src/order.txt\n");
        git::commit_all(&repo, "init").unwrap();
        for a in AGENTS {
            write(home.join(format!("agents/{a}/1.yml")), &format!("name: {a}\nrunner: demo\n"))
        }
        write(
            home.join("repositories/shop.yml"),
            &format!(
                "name: shop\npath: {}\nprotected: [\"src/pay/**\"]\ncommands: {{ test: sh check.sh }}\n",
                repo.display()
            ),
        );
        write(home.join("pipelines/p.yml"), pipeline);
        more(&home);
        let core = Core::open(Options {
            home,
            data: dir.path().join("data"),
            secrets: Arc::new(Memory::default()),
            demo,
            tick: Duration::from_millis(20),
        })
        .unwrap();
        Lab { dir, core }
    }
    pub fn repo(&self) -> PathBuf {
        self.dir.path().join("repo")
    }
    pub fn deploy(&self) {
        let snap = self.core.ws.snapshot("p", &self.core.ws.pipeline_text("p").unwrap(), false).unwrap();
        self.core
            .db
            .exec(
                "INSERT INTO deployments(pipeline, number, snapshot, created_at) VALUES('p', (SELECT \
            coalesce(max(number), 0) + 1 FROM deployments), ?1, ?2)",
                [serde_json::to_string(&snap).unwrap(), now()],
            )
            .unwrap();
    }
    pub fn start(&self, title: &str) -> i64 {
        let snap = self.core.ws.snapshot("p", &self.core.ws.pipeline_text("p").unwrap(), true).unwrap();
        self.core
            .db
            .tx(|t| {
                queue(
                    t,
                    &NewRun {
                        snap: &snap,
                        number: 1,
                        source: "manual",
                        title: title.into(),
                        inputs: json!({"request": title}),
                        event: Value::Null,
                        test: false,
                    },
                )
            })
            .unwrap()
    }
    pub fn branch(&self, id: i64) -> String {
        self.run(id)["branch"].as_str().unwrap().into()
    }
    pub fn run(&self, id: i64) -> Value {
        self.core.db.row("SELECT * FROM runs WHERE id = ?1", [id]).unwrap().unwrap()
    }
    pub async fn until(&self, id: i64, status: &str) -> Value {
        // Long enough for a computer that runs every other test at the same time.
        for _ in 0..2250 {
            let r = self.run(id);
            if r["status"] == status {
                return r;
            }
            if ["failed", "done", "rejected"].contains(&r["status"].as_str().unwrap()) {
                break;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        panic!(
            "wanted {status}, got {}\n{:#}\n{:#}",
            self.run(id)["status"],
            self.run(id)["error"],
            json!([self.steps(id), self.core.current_wait(id).unwrap()])
        );
    }
    /// The open request that a person has to answer.
    pub async fn asked(&self, id: i64, kind: &str) -> Value {
        self.until(id, "waiting").await;
        let w = self.core.current_wait(id).unwrap().unwrap();
        assert_eq!(w["kind"], kind, "{w:#}");
        w
    }
    pub fn steps(&self, id: i64) -> Vec<String> {
        self.core
            .db
            .rows("SELECT step, status, stale FROM step_runs WHERE run_id = ?1 ORDER BY id", [id])
            .unwrap()
            .iter()
            .map(|s| {
                format!(
                    "{}:{}{}",
                    s["step"].as_str().unwrap(),
                    s["status"].as_str().unwrap(),
                    if s["stale"] == 1 { "~" } else { "" }
                )
            })
            .collect()
    }
    /// Say something to the first agent of a step.
    pub fn say(&self, id: i64, step: &str, words: &str, quote: Option<&str>) -> anyhow::Result<i64> {
        let (_, snap, _) = self.core.run(id).unwrap();
        let s = snap.pipeline.steps.iter().find(|s| s.id == step).unwrap();
        self.core.talk(id, step, &s.agents[0].uses, words, quote)
    }
    /// The answer in this message, once it is there.
    pub async fn answer(&self, message: i64) -> Value {
        for _ in 0..500 {
            let m = self.core.db.row("SELECT * FROM messages WHERE id = ?1", [message]).unwrap().unwrap();
            if m["status"] != "pending" {
                return m;
            }
            tokio::time::sleep(Duration::from_millis(10)).await
        }
        panic!("no answer")
    }
    pub async fn approve(&self, w: &Value, choices: Value) -> anyhow::Result<Value> {
        let must_view = w["payload"]["must_view"].as_array().unwrap();
        let viewed: Vec<Value> = must_view.iter().map(|m| m["path"].clone()).collect();
        let decision = json!({"action": "approve", "choices": choices, "viewed": viewed});
        self.core.decide(w["id"].as_i64().unwrap(), &decision).await
    }
}

/// A model's command line tool that does what the test wants. It has to be there before the first search for a tool,
/// because the places to look are found once per process. [`put_in`] says which lab it belongs to.
pub fn stand_in(tool: &str, body: &str) -> tempfile::TempDir {
    let bin = std::env::temp_dir().join(format!("weir-bin-{}", std::process::id()));
    std::fs::create_dir_all(&bin).unwrap();
    let at = bin.join(tool);
    std::fs::write(&at, format!("#!/bin/sh\nexec sh \"$(cat \"$PWD/../../stand-in\")/{tool}.sh\" \"$@\"\n")).unwrap();
    std::fs::set_permissions(&at, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    unsafe {
        std::env::set_var("PATH", format!("{}:{}", bin.display(), std::env::var("PATH").unwrap()));
        std::env::set_var("WEIR_NO_LOGIN_PATH", "1")
    }
    let d = tempfile::tempdir().unwrap();
    std::fs::write(d.path().join(format!("{tool}.sh")), body).unwrap();
    d
}
pub fn put_in(home: &Path, stand_in: &tempfile::TempDir) {
    write(home.parent().unwrap().join("data/stand-in"), &stand_in.path().display().to_string())
}

pub fn says(title: &str, body: &str) -> Value {
    json!({"result": {"title": title, "conclusion": format!("{title}."), "body": body, "verdict": "none"}})
}
pub fn votes(v: &str, why: &str) -> Value {
    let findings =
        if v == "fail" { json!([{"text": why, "severity": "must", "file": "", "line": 0}]) } else { json!([]) };
    json!({"result": {"title": "Review", "conclusion": why, "body": why, "verdict": v, "findings": findings}})
}
pub fn writes(files: Value) -> Value {
    json!({"write": files, "result": {"title": "Change", "conclusion": "Changed.", "body": "Done.", "verdict": "none"}})
}

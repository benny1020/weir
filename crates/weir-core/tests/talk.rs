//! Talking with the agents of a run, from the first question to long after the run has ended.
mod common;
use std::path::{Path, PathBuf};
use std::time::Duration;

use common::*;
use serde_json::{Value, json};
use weir_core::git;
use weir_core::people::Redo;

const WORK: &str = r#"
version: 1
name: Work
repository: shop
steps:
  - { id: design, name: Design, use: core/agent, agents: [architect@1] }
  - { id: review, use: core/agent, agents: [reviewer@1] }
  - { id: plan, use: core/approval, show: [design], chat_with: design }
  - { id: dev, name: Build, use: core/agent, writes: code, agents: [developer@1] }
"#;

fn reply(words: &str, task: &str) -> Value {
    json!({"result": {"reply": words, "edits": [], "task": task}})
}
fn script() -> Value {
    json!({
        "design": [says("Ask why", "Store the reason.")],
        "review": [votes("pass", "Fine")],
        "dev": [writes(json!({"src/order.txt": "cancel(reason)\n"}))],
        "talk": [reply("Because support asked for it.", "")],
    })
}
async fn finished(l: &Lab) -> i64 {
    let id = l.start("Add a reason");
    let w = l.asked(id, "approval").await;
    l.approve(&w, json!({})).await.unwrap();
    l.until(id, "done").await;
    id
}
fn tree(l: &Lab, id: i64) -> PathBuf {
    l.run(id)["worktree"].as_str().unwrap().into()
}

#[tokio::test]
async fn an_agent_can_be_asked_after_the_run_has_ended() {
    let l = Lab::new(WORK, script()).await;
    let id = finished(&l).await;
    let (dir, branch) = (tree(&l, id), l.run(id)["branch"].as_str().unwrap().to_string());
    let head = git::git(&l.repo(), &["rev-parse", &branch]).unwrap();
    assert!(!dir.exists(), "the folder of a finished run should be gone");
    // The person has the branch checked out to try it, which must not get in the way.
    git::git(&l.repo(), &["checkout", "-q", &branch]).unwrap();

    let m = l.answer(l.say(id, "design", "Why?", None).unwrap()).await;
    assert_eq!((m["status"].as_str(), m["body"].as_str()), (Some("ready"), Some("Because support asked for it.")));
    assert_eq!(std::fs::read_to_string(dir.join("src/order.txt")).unwrap(), "cancel(reason)\n");
    assert!(git::on_no_branch(&dir));
    assert_eq!(git::git(&l.repo(), &["rev-parse", &branch]).unwrap(), head, "talking moved the branch");
    assert_eq!(git::git(&l.repo(), &["status", "--porcelain"]).unwrap(), "");
    let r = l.run(id);
    assert_eq!((r["status"].as_str(), r["error"].is_null()), (Some("done"), true));
    assert!(l.core.open_waits().unwrap().is_empty());

    // Once the branch is merged and deleted its commits are still there, and it does not come back.
    git::git(&l.repo(), &["checkout", "-q", "main"]).unwrap();
    git::git(&l.repo(), &["worktree", "remove", "--force", dir.to_str().unwrap()]).unwrap();
    git::git(&l.repo(), &["branch", "-D", &branch]).unwrap();
    assert_eq!(l.answer(l.say(id, "dev", "What changed?", None).unwrap()).await["status"], "ready");
    assert_eq!(std::fs::read_to_string(dir.join("src/order.txt")).unwrap(), "cancel(reason)\n");
    assert!(git::git(&l.repo(), &["rev-parse", "--verify", "--quiet", &branch]).is_err(), "the branch came back");
}

#[tokio::test]
async fn work_after_a_conversation_goes_onto_the_branch() {
    let mut s = script();
    s["dev"] = json!([
        writes(json!({"src/order.txt": "cancel(reason)\n"})),
        writes(json!({"src/order.txt": "cancel(reason, note)\n"})),
    ]);
    s["dev:chat"] = json!([reply("Yes, a note is missing.", "Also store a note")]);
    let l = Lab::new(WORK, s).await;
    let id = finished(&l).await;
    let m = l.answer(l.say(id, "dev", "Is something missing?", None).unwrap()).await;
    assert_eq!(m["proposal"]["task"], "Also store a note");
    assert!(git::on_no_branch(&tree(&l, id)));
    // There is no open approval, so the change goes through the step again and not into a document.
    assert!(l.core.apply(m["id"].as_i64().unwrap()).await.is_err());
    let again = json!({"id": id, "step": "dev", "note": "Also store a note", "message": m["id"]});
    l.core.call("runs.restart", again).await.unwrap();
    l.until(id, "done").await;
    let branch = l.run(id)["branch"].as_str().unwrap().to_string();
    assert_eq!(git::git(&l.repo(), &["show", &format!("{branch}:src/order.txt")]).unwrap(), "cancel(reason, note)");
    assert_eq!(l.answer(m["id"].as_i64().unwrap()).await["status"], "applied");
    let told = l.core.db.row("SELECT prompt FROM agent_runs WHERE step = 'dev' ORDER BY id DESC", []).unwrap().unwrap();
    assert!(told["prompt"].as_str().unwrap().contains("Also store a note"));
}

#[tokio::test]
async fn only_the_agent_of_the_document_holds_up_an_approval() {
    let mut s = script();
    s["talk"] = json!([{"ms": 1500, "result": {"reply": "Nothing else.", "edits": [], "task": ""}}]);
    let l = Lab::new(WORK, s).await;
    let id = l.start("Add a reason");
    assert!(l.say(id, "dev", "Hello?", None).unwrap_err().to_string().contains("not worked"));
    let w = l.asked(id, "approval").await;
    let m = l.say(id, "review", "Did you see anything else?", None).unwrap();
    assert!(l.say(id, "review", "And?", None).unwrap_err().to_string().contains("still answering"));
    l.approve(&w, json!({})).await.unwrap();
    l.until(id, "done").await;
    // The run ended while the reviewer was still reading. The folder stays until it is done.
    assert_eq!(l.answer(m).await["status"], "ready");
    assert!(tree(&l, id).exists());
}

#[tokio::test]
async fn an_answer_is_sent_as_it_is_written() {
    let mut s = script();
    s["talk"] = json!([{
        "ms": 60,
        "say": ["Let me look.", "> Read src/order.txt"],
        "result": {"reply": "It asks 왜 now 😀 and stores it.", "edits": [], "task": "Store a note"},
    }]);
    let l = Lab::new(WORK, s).await;
    let id = finished(&l).await;
    let mut bus = l.core.bus.subscribe();
    let m = l.answer(l.say(id, "design", "What does it do?", None).unwrap()).await;
    let (mut seen, mut text) = (vec![], String::new());
    while seen.last().map(String::as_str) != Some("RUN_FINISHED") {
        let v = tokio::time::timeout(Duration::from_secs(5), bus.recv()).await.unwrap().unwrap();
        if v["type"] != "talk" {
            continue;
        }
        let e = &v["event"];
        if e["type"] == "TEXT_MESSAGE_CONTENT" {
            assert_eq!(e["metadata"]["at"], text.encode_utf16().count());
            text += e["delta"].as_str().unwrap()
        }
        if e["type"] == "RUN_FINISHED" {
            assert_eq!(e["threadId"], format!("run-{id}/design/architect@1"));
            assert_eq!(e["outcome"]["interrupts"][0]["message"], "Store a note")
        }
        let kind = e["type"].as_str().unwrap().to_string();
        if seen.last() != Some(&kind) {
            seen.push(kind)
        }
    }
    assert_eq!(
        seen,
        [
            "RUN_STARTED",
            "TEXT_MESSAGE_CHUNK",
            "TOOL_CALL_START",
            "TOOL_CALL_ARGS",
            "TOOL_CALL_END",
            "TEXT_MESSAGE_START",
            "TEXT_MESSAGE_CONTENT",
            "TEXT_MESSAGE_END",
            "RUN_FINISHED"
        ]
    );
    // The last word comes with the finished answer.
    assert_eq!(text, "It asks 왜 now 😀 and stores");
    assert_eq!(m["body"], "It asks 왜 now 😀 and stores it.");
    assert_eq!(
        (m["parts"][0]["kind"].as_str(), m["parts"][1]["text"].as_str()),
        (Some("say"), Some("Read src/order.txt"))
    );
}

#[tokio::test]
async fn what_was_written_stays_when_someone_stops_it() {
    let mut s = script();
    let long = "word ".repeat(400);
    s["talk"] = json!([{"ms": 10, "result": {"reply": long, "edits": [], "task": ""}}, reply("Short.", "")]);
    let l = Lab::new(WORK, s).await;
    let id = finished(&l).await;
    let m = l.say(id, "design", "Tell me everything", None).unwrap();
    let to = json!({"run": id, "step": "design", "agent": "architect@1"});
    // A window that is opened in the middle sees what is there already.
    loop {
        let v = l.core.call("talk.get", to.clone()).await.unwrap();
        if v["messages"][1]["body"].as_str().unwrap().len() > 20 {
            assert_eq!(v["messages"][1]["status"], "pending");
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await
    }
    l.core.call("talk.stop", json!({"id": m})).await.unwrap();
    let a = l.answer(m).await;
    assert_eq!(a["status"], "stopped");
    assert!(a["body"].as_str().unwrap().starts_with("word word"));
    assert_eq!(l.answer(l.say(id, "design", "In short?", None).unwrap()).await["body"], "Short.");
}

/// A runner that gives back what it was told, and forgets its sessions when a file says so.
fn echo(home: &Path) {
    let dir = home.join("extensions/x/1.0.0");
    write(
        dir.join("extension.yml"),
        "api: 1\nname: x\nversion: 1.0.0\nrun: [node, main.mjs]\nrunners:\n  - { id: run }\n",
    );
    write(
        dir.join("main.mjs"),
        r#"import { createInterface } from "node:readline";
import { appendFileSync, existsSync } from "node:fs";
const lines = createInterface({ input: process.stdin });
for await (const line of lines) {
  const { id, params: p } = JSON.parse(line);
  const send = (m) => process.stdout.write(JSON.stringify({ jsonrpc: "2.0", ...m }) + "\n");
  appendFileSync(`${p.dir}/../../resumed`, `${p.resume ?? "-"}\n`);
  if (p.prompt.includes("fail now")) send({ id, error: { code: 1, message: "it broke" } });
  else if (p.resume && existsSync(`${p.dir}/../../forget`)) send({ id, error: { code: 1, message: "No conversation found" } });
  else {
    const said = `resume=${p.resume ?? ""} write=${p.write}\n${p.prompt}`;
    const result = p.schema.required.includes("reply")
      ? { reply: said, edits: [], task: "" }
      : { title: "T", conclusion: "The plan", body: "The body", verdict: "none" };
    send({ id, result: { result, session: "s1", tokens: 5, cost_usd: 0.5 } });
  }
  process.exit(0);
}
"#,
    );
    write(home.join("agents/helper/1.yml"), "name: Helper\nrunner: x/run@1\nmodel: claude-opus-5-6\n");
}
const HELP: &str = "version: 1\nname: Help\nrepository: shop\nsteps:\n  - { id: look, name: Look, use: core/agent, agents: [helper@1], on_fail: { then: stop } }\n  - { id: after, name: After, use: core/command, with: { run: \"echo later\" } }\n";

#[tokio::test]
async fn an_agent_goes_on_where_it_stopped_and_can_be_told_everything_again() {
    let l = Lab::with(HELP, json!({}), echo).await;
    let id = l.start("Look at it");
    l.until(id, "done").await;
    let a = l.answer(l.say(id, "look", "Why so?", Some("The plan")).unwrap()).await;
    let said = a["body"].as_str().unwrap();
    assert!(said.starts_with("resume=s1 write=false"), "{said}");
    assert!(said.contains("> The plan\n\nWhy so?") && said.contains("- After (after): done"), "{said}");
    assert!(!said.contains("# Task"), "a session that is still there was told everything again: {said}");
    assert_eq!((a["cost_usd"].as_f64(), a["tokens"].as_i64()), (Some(0.5), Some(5)));
    let r = l.core.call("runs.get", json!({"id": id})).await.unwrap();
    assert_eq!((r["run"]["cost_usd"].as_f64(), r["talk"]["cost_usd"].as_f64()), (Some(0.5), Some(0.5)));

    // The tool has cleaned up its old sessions.
    std::fs::write(l.dir.path().join("data/forget"), "").unwrap();
    let a = l.answer(l.say(id, "look", "And now?", None).unwrap()).await;
    let said = a["body"].as_str().unwrap();
    assert!(said.starts_with("resume= write=false") && said.contains("# Task") && said.contains("The body"), "{said}");
    assert!(said.contains("Why so?") && said.contains("And now?"), "the earlier words are missing: {said}");
}

#[tokio::test]
async fn finished_work_is_adjusted_on_top_of_what_is_there() {
    let mut s = script();
    s["dev"] = json!([
        writes(json!({"src/order.txt": "cancel(reason)\n"})),
        writes(json!({"src/note.txt": "a note\n"})),
        writes(json!({"src/other.txt": "another way\n"})),
    ]);
    let l = Lab::new(WORK, s).await;
    let id = finished(&l).await;
    let branch = l.run(id)["branch"].as_str().unwrap().to_string();
    let files = || git::git(&l.repo(), &["ls-tree", "--name-only", &branch, "src/"]).unwrap();
    // A folder with the branch open is in the way, and the run stays what it was.
    git::git(&l.repo(), &["checkout", "-q", &branch]).unwrap();
    let e = l.core.restart(id, "dev", "Add a note", Redo::OnTop).await.unwrap_err().to_string();
    assert!(e.contains("open in another folder"), "{e}");
    assert_eq!(l.run(id)["status"], "done");
    git::git(&l.repo(), &["checkout", "-q", "main"]).unwrap();

    l.core.restart(id, "dev", "Add a note", Redo::OnTop).await.unwrap();
    l.until(id, "done").await;
    assert_eq!(files(), "src/note.txt\nsrc/order.txt", "the first change is gone");
    assert_eq!(l.steps(id), ["design:done", "review:done", "plan:done", "dev:done~", "dev:done"]);

    l.core.restart(id, "dev", "Another way", Redo::Before).await.unwrap();
    l.until(id, "done").await;
    assert_eq!(files(), "src/order.txt\nsrc/other.txt", "the work of the step was not taken back");
    assert_eq!(git::git(&l.repo(), &["show", &format!("{branch}:src/order.txt")]).unwrap(), "cancel()");

    // Back to a step in front of an approval: it is asked for again before anything is built.
    l.core.restart(id, "design", "Keep it small", Redo::OnTop).await.unwrap();
    l.asked(id, "approval").await;
    assert_eq!(files(), "src/order.txt\nsrc/other.txt");
}

#[tokio::test]
async fn a_step_done_again_goes_on_in_the_same_conversation() {
    let l = Lab::with(HELP, json!({}), echo).await;
    let id = l.start("Look at it");
    l.until(id, "done").await;
    l.answer(l.say(id, "look", "Is it short enough?", None).unwrap()).await;
    let prompts = || l.core.db.rows("SELECT prompt, session, tokens FROM agent_runs ORDER BY id", []).unwrap();
    let resumed = || std::fs::read_to_string(l.dir.path().join("data/resumed")).unwrap();
    l.core.restart(id, "look", "Make it shorter", Redo::OnTop).await.unwrap();
    l.until(id, "done").await;
    assert_eq!(resumed().lines().last(), Some("s1"));
    let p = prompts();
    assert!(p[1]["prompt"].as_str().unwrap().contains("in the work that is there: Make it shorter"));
    // What was said before is known to this conversation, so it is not repeated.
    let said = l.answer(l.say(id, "look", "Better?", None).unwrap()).await;
    assert!(!said["body"].as_str().unwrap().contains("Is it short enough?"), "{said:#}");

    l.core.restart(id, "look", "From scratch", Redo::Before).await.unwrap();
    l.until(id, "done").await;
    assert_eq!(resumed().lines().last(), Some("-"));
}

#[tokio::test]
async fn an_agent_that_failed_can_say_why() {
    let l = Lab::with(HELP, json!({}), echo).await;
    let id = l.start("fail now");
    for _ in 0..500 {
        if l.run(id)["status"] == "failed" {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await
    }
    // Its request makes the stand-in fail again, which has to be said and not hidden.
    let a = l.answer(l.say(id, "look", "What went wrong?", None).unwrap()).await;
    assert_eq!((a["status"].as_str(), a["body"].as_str()), (Some("failed"), Some("it broke")));
    let v = l.core.call("talk.get", json!({"run": id, "step": "look", "agent": "helper@1"})).await.unwrap();
    assert_eq!((v["work"]["status"].as_str(), v["work"]["error"].as_str()), (Some("failed"), Some("it broke")));
    assert!(v["silent"].is_null());
}

#[tokio::test]
async fn the_history_of_a_pipeline_can_be_read_on_its_own() {
    let mut s = script();
    s["dev:chat"] = json!([reply("Yes.", "Do it again")]);
    let l = Lab::new(WORK, s).await;
    let first = finished(&l).await;
    let m = l.answer(l.say(first, "dev", "Again?", None).unwrap()).await;
    let again = json!({"id": first, "step": "dev", "note": "x", "message": m["id"]});
    l.core.call("runs.restart", again).await.unwrap();
    l.until(first, "done").await;
    let second = l.start("100% off_season");
    l.asked(second, "approval").await;
    l.core
        .db
        .exec(
            "INSERT INTO runs(pipeline, number, title, status, source, inputs, state, snapshot, created_at) \
        SELECT 'other', 1, 'Other', 'failed', 'manual', inputs, state, snapshot, created_at FROM runs WHERE id = 1",
            [],
        )
        .unwrap();
    let list = async |p: Value| -> Vec<i64> {
        let v = l.core.call("runs.list", p).await.unwrap();
        v.as_array().unwrap().iter().map(|r| r["id"].as_i64().unwrap()).collect()
    };
    assert_eq!(list(json!({})).await, [3, 2, 1]);
    assert_eq!(list(json!({"pipeline": "p"})).await, [2, 1]);
    assert_eq!(list(json!({"pipeline": "p", "status": ["done", "failed"]})).await, [1]);
    assert_eq!(list(json!({"find": "0% off_"})).await, [2]);
    assert_eq!(list(json!({"find": "0%off"})).await, Vec::<i64>::new());
    assert_eq!(list(json!({"limit": 1})).await, [3]);
    let rows = l.core.call("runs.list", json!({"pipeline": "p"})).await.unwrap();
    assert_eq!((rows[1]["name"].as_str(), rows[1]["changes"].as_i64()), (Some("Work"), Some(1)));
    assert_eq!(
        (rows[1]["steps"][3]["name"].as_str(), rows[1]["steps"][3]["status"].as_str()),
        (Some("Build"), Some("done"))
    );
    let v = l.core.call("runs.stats", json!({"pipeline": "p"})).await.unwrap();
    let all = &v["all"];
    assert_eq!((all["runs"].as_i64(), all["done"].as_i64(), all["back"].as_i64()), (Some(2), Some(1), Some(1)));
    assert_eq!((v["versions"][0]["id"].as_i64(), v["pipelines"].as_array().unwrap().len()), (Some(1), 2));
    assert_eq!((&v["exists"], &rows[0]["at"], &rows[1]["at"]), (&json!(true), &json!("plan"), &Value::Null));
}

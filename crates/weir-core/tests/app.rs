//! The whole app through the same door the window uses.
mod common;
use std::sync::Arc;
use std::time::Duration;

use serde_json::{Value, json};
use weir_core::engine::{Core, Options};
use weir_core::secrets::Memory;

use crate::common::Lab;

fn open() -> (tempfile::TempDir, Arc<Core>) {
    let d = tempfile::tempdir().unwrap();
    let c = Core::open(Options {
        home: d.path().join("home"),
        data: d.path().join("data"),
        secrets: Arc::new(Memory::default()),
        demo: Value::Null,
        tick: Duration::from_millis(30),
    })
    .unwrap();
    (d, c)
}
async fn until(c: &Arc<Core>, id: i64, f: impl Fn(&Value) -> bool) -> Value {
    for _ in 0..900 {
        let v = c.call("runs.get", json!({"id": id})).await.unwrap();
        if f(&v) {
            return v;
        }
        tokio::time::sleep(Duration::from_millis(50)).await
    }
    panic!("{:#}", c.call("runs.get", json!({"id": id})).await.unwrap()["run"])
}

#[tokio::test]
async fn the_demo_runs_to_the_end() {
    unsafe { std::env::set_var("WEIR_DEMO_FAST", "1") };
    let (_d, c) = open();
    let id = c.call("demo", json!({})).await.unwrap()["run"].as_i64().unwrap();
    let v = until(&c, id, |v| v["wait"]["kind"] == "approval").await;
    assert_eq!(
        (v["wait"]["step"].as_str(), v["wait"]["payload"]["decisions"].as_array().unwrap().len()),
        (Some("plan-approval"), 2)
    );
    assert!(v["skipped"].as_array().unwrap().is_empty(), "saving the plan made the change look small");
    let w = v["wait"]["id"].clone();
    let to = json!({"run": id, "step": "design", "agent": "demo-architect@1", "text": "통계는 이번에 빼 주세요"});
    c.call("talk.send", to).await.unwrap();
    let v = until(&c, id, |v| v["messages"].as_array().unwrap().last().is_some_and(|m| m["status"] == "ready")).await;
    c.call("talk.apply", json!({"id": v["messages"][1]["id"]})).await.unwrap();
    let v = until(&c, id, |v| v["wait"]["kind"] == "approval" && v["wait"]["id"] != w).await;
    let choices = json!({"design/0": "history", "design/1": "none"});
    c.call("waits.decide", json!({"id": v["wait"]["id"], "decision": {"action": "approve", "choices": choices}}))
        .await
        .unwrap();
    let v = until(&c, id, |v| v["wait"]["step"] == "final-approval").await;
    // The migration and the changed test have to be looked at.
    let look: Vec<&str> =
        v["wait"]["payload"]["must_view"].as_array().unwrap().iter().map(|m| m["path"].as_str().unwrap()).collect();
    assert_eq!(look, ["migrations/001_cancel_history.sql", "test/order.test.js"]);
    let dev = v["agent_runs"].as_array().unwrap().iter().find(|a| a["step"] == "build").unwrap();
    assert_eq!(dev["rounds"].as_array().unwrap().len(), 2, "the harness should send it back once");
    assert!(
        c.call("runs.diff", json!({"id": id, "path": "src/order.js"})).await.unwrap()["diff"]
            .as_str()
            .unwrap()
            .contains("+  if (!REASONS.includes(reason))")
    );
    c.call("waits.decide", json!({"id": v["wait"]["id"], "decision": {"action": "approve", "viewed": look}}))
        .await
        .unwrap();
    let v = until(&c, id, |v| v["run"]["status"] == "done").await;
    assert!(v["run"]["cost_usd"].as_f64().unwrap() > 1.0);
    assert_eq!(c.call("runs.diff", json!({"id": id})).await.unwrap().as_array().unwrap().len(), 5);
    let plan = c.call("runs.diff", json!({"id": id, "path": "docs/plans/1.md"})).await.unwrap()["diff"]
        .as_str()
        .unwrap()
        .to_string();
    assert!(plan.contains("다음 작업으로 남깁니다"), "{plan}");
    assert!(plan.contains("취소 이력 테이블 만들기"), "{plan}");
    let l = c.call("runs.list", json!({})).await.unwrap();
    assert!(l[0]["steps"].as_array().unwrap().iter().all(|s| s["status"] == "done"));
}

#[tokio::test]
async fn pipelines_are_there_and_work_from_the_first_day() {
    let (d, c) = open();
    c.call("setup", json!({"name": "Team", "provider": "both"})).await.unwrap();
    let list = c.call("pipelines.list", json!({})).await.unwrap();
    let list = list.as_array().unwrap();
    assert_eq!(list.len(), 4);
    for p in list {
        assert_eq!((&p["number"], &p["active"], &p["errors"]), (&json!(1), &json!(true), &json!(0)), "{p:#}");
        assert_eq!(p["repository"], "any");
    }
    // The work says which repository it is for, and that one has to have what the pipeline calls.
    let start = |more: Value| {
        let mut p = json!({"pipeline": "anthropic-process", "request": "Do it"});
        p.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        c.call("runs.start", p)
    };
    assert!(start(json!({})).await.unwrap_err().to_string().contains("which repository"));
    let dir = d.path().join("shop");
    std::fs::create_dir_all(&dir).unwrap();
    weir_core::git::git(&dir, &["init", "-q", "-b", "main"]).unwrap();
    std::fs::write(dir.join("a.txt"), "a").unwrap();
    weir_core::git::commit_all(&dir, "init").unwrap();
    let mut r = json!({"name": "Shop", "path": dir, "base": "main", "commands": {}});
    c.call("repositories.save", json!({"id": "shop", "repository": r})).await.unwrap();
    assert!(start(json!({"repository": "shop"})).await.unwrap_err().to_string().contains("no `test` command"));
    assert!(c.call("repositories.save", json!({"id": "any", "repository": r})).await.is_err());
    r["commands"] = json!({"test": "true"});
    c.call("repositories.save", json!({"id": "shop", "repository": r})).await.unwrap();
    let id = start(json!({"repository": "shop"})).await.unwrap()["run"].as_i64().unwrap();
    let v = c.call("runs.get", json!({"id": id})).await.unwrap();
    assert_eq!((v["run"]["repository"].as_str(), v["repository"]["name"].as_str()), (Some("shop"), Some("Shop")));
    c.call("runs.stop", json!({"id": id})).await.unwrap();
    // By itself it cannot start, because nobody would say where.
    let text =
        c.call("pipelines.get", json!({"id": "development"})).await.unwrap()["text"].as_str().unwrap().to_string();
    let text = text.replace("- use: core/manual", "- use: core/schedule\n    with: { cron: \"0 9 * * *\" }");
    let v = c.call("pipelines.check", json!({"text": text})).await.unwrap();
    assert!(v["issues"].to_string().contains("starts work by itself"), "{v:#}");
}

#[tokio::test]
async fn the_example_of_the_anthropic_process_runs_to_the_end() {
    unsafe { std::env::set_var("WEIR_DEMO_FAST", "1") };
    let (_d, c) = open();
    let id = c.call("demo", json!({"example": "anthropic"})).await.unwrap()["run"].as_i64().unwrap();
    let v = until(&c, id, |v| v["wait"]["kind"] == "approval").await;
    assert_eq!(v["wait"]["step"], "plan-approval");
    let choices = json!({"plan/0": "no"});
    c.call("waits.decide", json!({"id": v["wait"]["id"], "decision": {"action": "approve", "choices": choices}}))
        .await
        .unwrap();
    // A finding goes back to the developer only once it was shown to be true, and a protected path needs a person.
    let v = until(&c, id, |v| v["wait"]["step"] == "approval").await;
    let of = |step: &str| -> Vec<&str> {
        let all = v["steps"].as_array().unwrap().iter().filter(|s| s["step"] == step);
        all.map(|s| s["status"].as_str().unwrap()).collect()
    };
    assert_eq!((of("implement"), of("review")), (vec!["done", "done"], vec!["done", "done"]));
    assert_eq!(
        (of("confirm"), of("security"), of("pr")),
        (vec!["failed", "done"], vec!["done"], vec!["skipped", "skipped"])
    );
    let told = v["agent_runs"].as_array().unwrap().iter().rev().find(|a| a["step"] == "implement").unwrap();
    let told = c.call("agent_runs.get", json!({"id": told["id"]})).await.unwrap();
    assert!(told["prompt"].as_str().unwrap().contains("4") && told["prompt"].as_str().unwrap().contains("confirm"));
    let look: Vec<&str> =
        v["wait"]["payload"]["must_view"].as_array().unwrap().iter().map(|m| m["path"].as_str().unwrap()).collect();
    assert_eq!(look, ["migrations/001_order_refunds.sql", "test/order.test.js"]);
    c.call("waits.decide", json!({"id": v["wait"]["id"], "decision": {"action": "approve", "viewed": look}}))
        .await
        .unwrap();
    until(&c, id, |v| v["run"]["status"] == "done").await;
    // Both examples can be there at the same time.
    let other = c.call("demo", json!({})).await.unwrap()["run"].as_i64().unwrap();
    until(&c, other, |v| v["wait"]["kind"] == "approval").await;
}

#[tokio::test]
async fn every_template_is_valid_and_can_be_deployed() {
    let (d, c) = open();
    c.call("setup", json!({"name": "Team", "provider": "both"})).await.unwrap();
    let repo = d.path().join("shop");
    std::fs::create_dir_all(&repo).unwrap();
    weir_core::git::git(&repo, &["init", "-q", "-b", "main"]).unwrap();
    std::fs::write(repo.join("package.json"), r#"{"scripts":{"test":"node --test","lint":"eslint ."}}"#).unwrap();
    weir_core::git::commit_all(&repo, "init").unwrap();
    let found = c.call("repositories.inspect", json!({"path": repo})).await.unwrap();
    assert_eq!(
        (found["id"].as_str(), found["repository"]["commands"]["test"].as_str()),
        (Some("shop"), Some("npm test"))
    );
    c.call("repositories.save", json!({"id": "shop", "repository": found["repository"]})).await.unwrap();
    for t in c.call("templates.list", json!({})).await.unwrap().as_array().unwrap() {
        let id = t["id"].as_str().unwrap();
        // The names of the ready ones are taken.
        let own = format!("my-{id}");
        assert!(!t["steps"].as_array().unwrap().is_empty(), "{id}");
        let p = c
            .call("pipelines.create", json!({"id": own, "template": id, "repository": "shop", "name": "시험: 이름"}))
            .await
            .unwrap();
        assert_eq!((p["issues"].clone(), p["pipeline"]["name"].as_str()), (json!([]), Some("시험: 이름")), "{id}");
        assert_eq!(c.call("pipelines.deploy", json!({"id": own})).await.unwrap()["number"], 1);
        assert_eq!(c.call("pipelines.deploy", json!({"id": own})).await.unwrap()["number"], 1, "nothing changed");
    }
    // A repository without a test command must not look like one whose tests pass.
    let mut r = found["repository"].clone();
    r["commands"] = json!({});
    c.call("repositories.save", json!({"id": "shop", "repository": r})).await.unwrap();
    assert!(
        c.call("pipelines.deploy", json!({"id": "my-development"}))
            .await
            .unwrap_err()
            .to_string()
            .contains("has no `test` command")
    );
    // A new version of an agent does not reach a pipeline until someone says so.
    let a = c.call("agents.get", json!({"id": "developer", "version": 1})).await.unwrap();
    let text = a["text"].as_str().unwrap().replace("max_rounds: 3", "max_rounds: 4");
    assert_eq!(c.call("agents.save", json!({"id": "developer", "text": text})).await.unwrap()["version"], 2);
    assert!(c.ws.pipeline_text("openai-harness").unwrap().contains("developer@1"));
    c.call("agents.upgrade", json!({"id": "developer", "version": 2, "pipelines": ["openai-harness"]})).await.unwrap();
    let t = c.ws.pipeline_text("openai-harness").unwrap();
    assert!(t.contains("use: developer@2") && !t.contains("# 세 번") && !t.contains("인지"));
}

#[tokio::test]
async fn only_one_tool_is_enough() {
    for (provider, runner) in [("claude", "claude-code"), ("openai", "codex")] {
        let (_d, c) = open();
        c.call("setup", json!({"provider": provider})).await.unwrap();
        for a in c.call("agents.list", json!({})).await.unwrap().as_array().unwrap() {
            assert_eq!(a["agent"]["runner"], runner, "{a}");
            assert!(a["error"].is_null());
        }
    }
}

#[tokio::test]
async fn a_new_extension_can_be_tried_installed_and_used() {
    let (d, c) = open();
    c.call("setup", json!({})).await.unwrap();
    let dir = c
        .call(
            "extensions.new",
            json!({"name": "tickets", "kind": "trigger", "language": "js", "dir": d.path().join("ext")}),
        )
        .await
        .unwrap()["dir"]
        .clone();
    let checks = c.call("extensions.check", json!({"dir": dir})).await.unwrap();
    assert!(checks.as_array().unwrap().iter().all(|f| f["ok"] == true), "{checks:#}");
    let r = c.call("extensions.try", json!({"use": "tickets/item@0", "config": {"list": "inbox"}})).await.unwrap();
    assert_eq!((r["ok"].as_bool(), r["count"].as_i64()), (Some(true), Some(1)), "{r:#}");
    let y = r#"version: 1
name: T
triggers:
  - use: tickets/item@0
    inputs: { request: "${{ event.text }}" }
steps:
  - { id: a, use: core/approval }
"#;
    c.call("pipelines.create", json!({"id": "t", "text": y})).await.unwrap();
    assert!(
        c.call("pipelines.deploy", json!({"id": "t"})).await.unwrap_err().to_string().contains("still being developed")
    );
    c.call("extensions.install", json!({"dir": dir})).await.unwrap();
    assert_eq!(c.call("pipelines.deploy", json!({"id": "t"})).await.unwrap()["number"], 1);
}

/// The guide for AI tools follows the program, until somebody makes it their own.
#[tokio::test]
async fn a_guide_that_was_changed_is_kept() {
    let l =
        Lab::new("version: 1\nname: P\nsteps:\n  - { id: a, use: core/wait, with: { for: 1s } }\n", json!({})).await;
    l.core.call("setup", json!({"name": "T", "language": "en"})).await.unwrap();
    let at = l.core.ws.home.join("AGENTS.md");
    let first = std::fs::read_to_string(&at).unwrap();
    assert!(first.contains("check") && first.contains("## Agents") && !first.contains("{weir}"));
    // Another language is another text, and nobody has touched the old one.
    l.core.call("setup", json!({"name": "T", "language": "ko"})).await.unwrap();
    let second = std::fs::read_to_string(&at).unwrap();
    assert_ne!(first, second);
    let mine = second.clone() + "\nOur own rule.\n";
    std::fs::write(&at, &mine).unwrap();
    l.core.call("setup", json!({"name": "T", "language": "en"})).await.unwrap();
    assert_eq!(std::fs::read_to_string(&at).unwrap(), mine);
}

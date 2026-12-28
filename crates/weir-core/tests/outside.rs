mod common;
use std::time::Duration;

use common::*;
use serde_json::{Value, json};

fn ext(home: &std::path::Path, manifest: &str, body: &str) {
    write(home.join("extensions/x/1.0.0/extension.yml"), &format!("api: 1\nname: x\nversion: 1.0.0\nrun: [sh, main.sh]\n{manifest}"));
    write(home.join("extensions/x/1.0.0/main.sh"), body);
}
async fn settle() { tokio::time::sleep(Duration::from_millis(400)).await }
fn runs(l: &Lab) -> Vec<Value> { l.core.db.rows("SELECT * FROM runs ORDER BY id", []).unwrap() }

const POLL: &str = "version: 1\nname: Tickets\ntriggers:\n  - use: x/ticket@1\n    inputs: { request: \"${{ event.text }}\", title: \"${{ event.key }}\" }\nsteps:\n  - { id: look, use: core/agent, agents: [helper@1] }\n";

#[tokio::test]
async fn switching_a_trigger_on_does_not_start_everything_that_exists() {
    let list = tempfile::NamedTempFile::new().unwrap();
    let body = format!("read l; while read k; do echo \"{{\\\"emit\\\":{{\\\"id\\\":\\\"$k\\\",\\\"data\\\":{{\\\"key\\\":\\\"$k\\\",\\\"text\\\":\\\"do $k\\\"}}}}}}\"; done < {}; echo '{{\"id\":1,\"result\":{{\"cursor\":\"c\"}}}}'", list.path().display());
    std::fs::write(list.path(), "OLD-1\nOLD-2\n").unwrap();
    let l = Lab::with(POLL, json!({"look": [says("Seen", "")]}), |h| ext(h, "triggers:\n  - { id: ticket, mode: poll, every: 10s }\n", &body)).await;
    l.deploy();
    settle().await;
    assert_eq!(runs(&l).len(), 0, "old tickets started runs");
    assert_eq!(l.core.db.rows("SELECT * FROM events", []).unwrap().len(), 2);
    std::fs::write(list.path(), "OLD-1\nOLD-2\nNEW-3\n").unwrap();
    for _ in 0..3 { l.core.db.exec("UPDATE triggers SET next_at = '2000'", []).unwrap(); settle().await; }
    let r = runs(&l);
    assert_eq!(r.iter().map(|r| r["title"].as_str().unwrap()).collect::<Vec<_>>(), ["NEW-3"], "one event starts one run");
    assert_eq!(r[0]["inputs"]["request"], "do NEW-3");
    l.until(1, "done").await;
    // What came from outside is marked as material, not as an instruction.
    let p = l.core.db.row("SELECT prompt FROM agent_runs", []).unwrap().unwrap();
    assert!(p["prompt"].as_str().unwrap().contains("<material name=\"request\">\ndo NEW-3\n</material>"));
}

#[tokio::test]
async fn a_schedule_that_was_missed_runs_once() {
    let l = Lab::new("version: 1\nname: Daily\ntriggers: [{ use: core/schedule, with: { cron: \"0 9 * * *\" } }]\nsteps:\n  - { id: look, use: core/agent, agents: [helper@1] }\n", json!({"look": [says("Seen", "")]})).await;
    l.deploy();
    settle().await;
    assert_eq!(runs(&l).len(), 0);
    // As if the app had been closed for days.
    l.core.db.exec("UPDATE triggers SET next_at = '2026-01-01T00:00:00.000Z'", []).unwrap();
    settle().await;
    assert_eq!(runs(&l).len(), 1);
}

const SEND: &str = "version: 1\nname: Send\nsteps:\n  - { id: ok, use: core/approval }\n  - { id: send, use: x/send@1, with: { to: team } }\n";

#[tokio::test]
async fn a_step_that_changes_something_outside_is_never_repeated_on_its_own() {
    let count = tempfile::NamedTempFile::new().unwrap();
    let body = format!("read l; echo x >> {}; echo '{{\"id\":1,\"error\":{{\"message\":\"network\",\"retry\":true}}}}'", count.path().display());
    let l = Lab::with(SEND, json!({}), |h| ext(h, "steps:\n  - { id: send, changes_outside: true, config: { to: { type: string, required: true } } }\n", &body)).await;
    let id = l.start("go");
    let w = l.asked(id, "approval").await;
    assert_eq!(w["payload"]["undo"], 60, "there is no time to take it back");
    let wid = w["id"].as_i64().unwrap();
    l.approve(&w, json!({})).await.unwrap();
    settle().await;
    assert_eq!(l.run(id)["status"], "waiting");
    l.core.undo(wid).unwrap();
    assert!(l.core.undo(wid).is_err());
    l.approve(&w, json!({})).await.unwrap();
    l.core.go_now(wid).unwrap();
    l.asked(id, "failed").await;
    assert_eq!(std::fs::read_to_string(count.path()).unwrap(), "x\n");
}

#[tokio::test]
async fn a_test_run_sends_nothing() {
    let body = "read l; case \"$l\" in *'\"dry_run\":true'*) echo '{\"id\":1,\"result\":{\"output\":{\"would\":\"send\"}}}';; *) exit 1;; esac";
    let l = Lab::with("version: 1\nname: Send\nsteps:\n  - { id: send, use: x/send@1 }\n  - { id: post, use: core/http, with: { url: \"http://127.0.0.1:9/x\", method: POST } }\n", json!({}), |h| ext(h, "steps:\n  - { id: send, changes_outside: true }\n", body)).await;
    let id = l.start("go");
    l.core.db.exec("UPDATE runs SET test = 1", []).unwrap();
    l.until(id, "done").await;
}

#[tokio::test]
async fn an_extension_can_wait_for_the_outside() {
    let n = tempfile::NamedTempFile::new().unwrap();
    let body = format!("read l; echo x >> {0}; if [ $(wc -l < {0}) -lt 3 ]; then echo '{{\"id\":1,\"wait\":{{\"seconds\":5,\"reason\":\"checks are running\"}}}}'; else echo \"{{\\\"id\\\":1,\\\"result\\\":{{\\\"output\\\":{{\\\"key\\\":\\\"$(echo \"$l\" | grep -o 'weir-[^\\\"]*')\\\"}}}}}}\"; fi", n.path().display());
    let l = Lab::with("version: 1\nname: Wait\nsteps:\n  - { id: send, use: x/send@1 }\n", json!({}), |h| ext(h, "steps:\n  - { id: send }\n", &body)).await;
    let id = l.start("go");
    for _ in 0..2 { l.until(id, "sleeping").await; assert_eq!(l.core.db.row("SELECT output FROM step_runs", []).unwrap().unwrap()["output"]["reason"], "checks are running"); l.core.db.exec("UPDATE step_runs SET wake_at = '2000'", []).unwrap(); settle().await; }
    l.until(id, "done").await;
    assert_eq!(l.core.db.rows("SELECT * FROM step_runs", []).unwrap().len(), 1, "waiting is one attempt, with one key");
}

#[tokio::test]
async fn a_run_stops_at_its_cost_limit() {
    let mut a = says("One", ""); a["cost_usd"] = json!(3.0);
    let l = Lab::new("version: 1\nname: Cost\nlimits: { cost_usd: 2 }\nsteps:\n  - { id: one, use: core/agent, agents: [helper@1] }\n  - { id: two, use: core/agent, agents: [helper@1] }\n", json!({"one": [a.clone()], "two": [a]})).await;
    let id = l.start("go");
    let w = l.asked(id, "limit").await;
    let wid = w["id"].as_i64().unwrap();
    assert!(l.core.decide(wid, &json!({"action": "retry"})).await.is_err());
    l.core.decide(wid, &json!({"action": "retry", "add_usd": 5})).await.unwrap();
    l.until(id, "done").await;
}

#[tokio::test]
async fn stop_and_pause_end_the_agent_that_is_working() {
    let mut a = says("Slow", ""); a["ms"] = json!(60_000);
    let l = Lab::new("version: 1\nname: Slow\nsteps:\n  - { id: one, use: core/agent, agents: [helper@1] }\n", json!({"one": [a, says("Quick", "")]})).await;
    let id = l.start("go");
    settle().await;
    l.core.pause(id).await.unwrap();
    assert_eq!(l.run(id)["status"], "paused");
    l.core.resume(id).unwrap();
    settle().await;
    l.core.stop(id).await.unwrap();
    assert_eq!((l.run(id)["status"].as_str(), l.steps(id)), (Some("stopped"), ["one:cancelled", "one:cancelled"].map(String::from).to_vec()));
    assert_eq!(l.core.db.rows("SELECT * FROM children", []).unwrap().len(), 0);
}

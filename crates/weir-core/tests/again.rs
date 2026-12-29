//! A step says no and an earlier one does its work again: who is told what, how often, and what a person can do.
mod common;
use common::*;
use serde_json::{Value, json};
use weir_core::git;
use weir_core::people::Redo;

const PIPE: &str = r#"
version: 1
name: Pipe
repository: shop
steps:
  - { id: design, name: Design, use: core/agent, agents: [architect@1] }
  - { id: plan, name: Plan, use: core/approval, show: [design] }
  - { id: dev, name: Build, use: core/agent, writes: code, agents: [developer@1] }
  - id: review
    name: Review
    use: core/agent
    run: parallel
    agents: [reviewer@1, security@1]
    on_fail: { back_to: dev, max: 2 }
  - { id: test, name: Test, use: core/command, with: { run: "sh check.sh" }, on_fail: { back_to: dev, max: 2 } }
"#;

fn adds(n: u32) -> Value {
    writes(json!({"src/order.txt": format!("reason {n}\n")}))
}
impl Lab {
    /// What the agent of a step was told in each of its tries.
    fn told(&self, id: i64, step: &str, agent: &str) -> Vec<String> {
        let all = self
            .core
            .db
            .rows(
                "SELECT prompt FROM agent_runs WHERE run_id = ?1 AND step = ?2 AND agent = ?3 ORDER BY id",
                rusqlite::params![id, step, agent],
            )
            .unwrap();
        all.iter().map(|r| r["prompt"].as_str().unwrap().to_string()).collect()
    }
    async fn planned(&self) -> i64 {
        let id = self.start("Ask why");
        let w = self.asked(id, "approval").await;
        self.approve(&w, json!({})).await.unwrap();
        id
    }
}

#[tokio::test]
async fn what_a_review_finds_goes_back_until_it_is_dealt_with() {
    let l = Lab::new(
        PIPE,
        json!({
            "design": [says("Plan", "Ask for a reason.")],
            "dev": [adds(1), adds(2)],
            "review/reviewer": [votes("fail", "The list is empty"), votes("pass", "ok")],
            "review/security": [votes("pass", "Nothing found"), votes("pass", "Nothing found")],
        }),
    )
    .await;
    let id = l.planned().await;
    l.until(id, "done").await;
    assert_eq!(
        l.steps(id),
        ["design:done", "plan:done", "dev:done~", "review:failed~", "dev:done", "review:done", "test:done"]
    );
    let dev = l.told(id, "dev", "developer@1");
    assert!(!dev[0].contains("The list is empty"));
    assert!(dev[1].contains("# This has to change") && dev[1].contains("The list is empty"), "{}", dev[1]);
    assert!(dev[1].contains("# What you handed in before"), "it does not know what it did");
    // Who said no looks first at whether that has been dealt with. The others have nothing to look back at.
    let (reviewer, security) = (l.told(id, "review", "reviewer@1"), l.told(id, "review", "security@1"));
    assert!(!reviewer[0].contains("sent the work back"));
    assert!(reviewer[1].contains("sent the work back") && reviewer[1].contains("The list is empty"), "{}", reviewer[1]);
    assert!(!security[1].contains("The list is empty"));
}

#[tokio::test]
async fn a_person_who_sends_it_back_does_not_have_to_repeat_the_findings() {
    let l = Lab::new(
        PIPE,
        json!({
            "design": [says("Plan", "Ask for a reason.")],
            "dev": [adds(1), adds(2), adds(3), adds(4)],
            "review/reviewer": [votes("fail", "First"), votes("fail", "Second"), votes("fail", "The third thing"), votes("pass", "ok")],
            "review/security": [votes("pass", "ok")],
        }),
    )
    .await;
    let id = l.planned().await;
    let w = l.asked(id, "failed").await;
    assert_eq!((w["payload"]["tries"].as_i64(), w["step"].as_str()), (Some(3), Some("review")));
    let back = json!({"action": "restart", "step": "dev", "note": "Look at the list again"});
    l.core.decide(w["id"].as_i64().unwrap(), &back).await.unwrap();
    l.until(id, "done").await;
    let dev = l.told(id, "dev", "developer@1");
    let last = dev.last().unwrap();
    assert!(last.contains("The third thing"), "the findings were lost: {last}");
    assert!(last.contains("Look at the list again"));
}

#[tokio::test]
async fn a_reviewer_that_breaks_down_does_not_blame_the_code() {
    let broken = json!({"error": "the connection was reset"});
    let l = Lab::new(
        PIPE,
        json!({
            "design": [says("Plan", "Ask for a reason.")],
            "dev": [adds(1)],
            "review/reviewer": [broken],
            "review/security": [votes("pass", "ok")],
        }),
    )
    .await;
    let id = l.planned().await;
    let w = l.asked(id, "failed").await;
    assert_eq!(l.told(id, "dev", "developer@1").len(), 1, "the developer was sent back for nothing");
    assert_eq!(l.told(id, "review", "reviewer@1").len(), 3, "it was not tried again");
    assert!(w["payload"]["message"].as_str().unwrap().contains("the connection was reset"));
}

/// Two steps send work back on their own account, and an approval in between is asked for again.
#[tokio::test]
async fn going_back_past_an_approval_asks_for_it_again() {
    let pipe = PIPE.replace("back_to: dev, max: 2 }\n  - { id: test", "back_to: design, max: 1 }\n  - { id: test");
    let l = Lab::new(
        &pipe,
        json!({
            "design": [says("Plan", "Ask for a reason."), says("Plan", "Ask, and show it.")],
            "dev": [writes(json!({"src/order.txt": "nothing\n"})), writes(json!({"src/order.txt": "still nothing\n"})), adds(3)],
            "review/reviewer": [votes("fail", "The plan misses the page"), votes("pass", "ok")],
            "review/security": [votes("pass", "ok")],
        }),
    )
    .await;
    let id = l.planned().await;
    let w = l.asked(id, "approval").await;
    assert!(l.told(id, "design", "architect@1")[1].contains("The plan misses the page"));
    l.approve(&w, json!({})).await.unwrap();
    // Then the test says no as well, for a reason of its own.
    l.until(id, "done").await;
    let dev = l.told(id, "dev", "developer@1");
    assert_eq!(dev.len(), 3);
    assert!(dev[2].contains("ended with code 1") && !dev[2].contains("The plan misses the page"));
}

/// Code that has been thrown away is no reason to look for what was wrong with it.
#[tokio::test]
async fn a_review_of_new_code_begins_anew() {
    for (how, reminded) in [(Redo::OnTop, true), (Redo::Before, false), (Redo::Start, false)] {
        let no = votes("fail", "The list is empty");
        let l = Lab::new(
            &PIPE.replace("max: 2", "max: 0"),
            json!({
                "design": [says("Plan", "Ask for a reason.")],
                "dev": [adds(1), adds(2)],
                "review/reviewer": [no, votes("pass", "ok")],
                "review/security": [votes("pass", "ok")],
            }),
        )
        .await;
        let id = l.planned().await;
        l.asked(id, "failed").await;
        l.core.restart(id, "dev", "", how).await.unwrap();
        if how == Redo::Start {
            let w = l.asked(id, "approval").await;
            l.approve(&w, json!({})).await.unwrap();
        }
        l.until(id, "done").await;
        let last = l.told(id, "review", "reviewer@1").pop().unwrap();
        assert_eq!(last.contains("sent the work back"), reminded, "{how:?}");
    }
}

/// Some projects only take what is based on their newest state, and checks are only worth something on top of it.
#[tokio::test]
async fn code_that_is_written_again_is_written_on_top_of_what_others_did() {
    let l = Lab::new(
        PIPE,
        json!({
            "design": [says("Plan", "Ask for a reason.")],
            "dev": [adds(1), adds(2)],
            "review": [votes("fail", "The list is empty"), votes("pass", "ok")],
        }),
    )
    .await;
    let id = l.start("Ask why");
    let w = l.asked(id, "approval").await;
    write(l.repo().join("news.txt"), "of somebody else\n");
    let newest = git::commit_all(&l.repo(), "news").unwrap();
    l.approve(&w, json!({})).await.unwrap();
    let run = l.until(id, "done").await;
    assert_eq!(run["base_sha"], newest.as_str());
    let branch = l.branch(id);
    git::git(&l.repo(), &["merge-base", "--is-ancestor", &newest, &branch]).expect("it can be merged without a rebase");
    let changed = git::git(&l.repo(), &["diff", "--name-only", &newest, &branch]).unwrap();
    assert_eq!(changed, "src/order.txt", "what somebody else did is not a change of this run");
    // Nothing is in the way, so nobody is told to look at anything.
    assert!(!l.told(id, "dev", "developer@1")[1].contains("moved on"));
}

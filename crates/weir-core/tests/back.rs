//! Going back to a step: which code is there afterwards.
mod common;
use common::*;
use serde_json::{Value, json};
use weir_core::git::git;
use weir_core::people::Redo;

impl Lab {
    /// Approves whatever is asked until the run has ended.
    async fn through(&self, id: i64) {
        for _ in 0..500 {
            if self.run(id)["status"] == "done" {
                return;
            }
            if let Some(w) = self.core.current_wait(id).unwrap().filter(|w| w["kind"] == "approval") {
                let _ = self.approve(&w, json!({})).await;
            }
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        }
        panic!("it did not end: {:?}", self.steps(id))
    }
    fn on_branch(&self, id: i64) -> String {
        let branch = self.run(id)["branch"].as_str().unwrap().to_string();
        git(&self.repo(), &["ls-tree", "-r", "--name-only", &branch, "src/"]).unwrap().replace('\n', " ")
    }
}
fn adds(file: &str) -> Value {
    writes(json!({file: "x\n"}))
}

/// A pull request was merged and its branch deleted, which is how most finished runs look after a while.
#[tokio::test]
async fn a_deleted_branch_does_not_take_the_work_with_it() {
    let one = "version: 1\nname: One\nrepository: shop\nsteps:\n  - { id: dev, use: core/agent, writes: code, agents: [developer@1] }\n";
    let l = Lab::new(one, json!({"dev": [adds("src/a.txt"), adds("src/b.txt"), adds("src/c.txt")]})).await;
    let id = l.start("Add a");
    l.through(id).await;
    let branch = l.run(id)["branch"].as_str().unwrap().to_string();
    git(&l.repo(), &["branch", "-D", &branch]).unwrap();
    l.core.restart(id, "dev", "Add b", Redo::OnTop).await.unwrap();
    l.through(id).await;
    assert_eq!(l.on_branch(id), "src/a.txt src/b.txt src/order.txt");

    // Not even the commits are left. Saying so is better than changing something that is not there.
    git(&l.repo(), &["worktree", "prune"]).unwrap();
    git(&l.repo(), &["branch", "-D", &branch]).unwrap();
    git(&l.repo(), &["reflog", "expire", "--expire=now", "--all"]).unwrap();
    git(&l.repo(), &["gc", "--quiet", "--prune=now"]).unwrap();
    let e = l.core.restart(id, "dev", "Add c", Redo::OnTop).await.unwrap_err().to_string();
    assert!(e.contains("is gone") && l.run(id)["status"] == "done", "{e}");
    l.core.restart(id, "dev", "Add c", Redo::Start).await.unwrap();
    l.through(id).await;
    assert_eq!(l.on_branch(id), "src/c.txt src/order.txt");
}

/// Steps that a small change left out are caught up when it grows. They looked at the change of the step that is taken
/// back, so they go with it, and come again when the new change is large as well.
#[tokio::test]
async fn a_step_is_taken_back_with_those_that_caught_up_after_it() {
    let short = r#"
version: 1
name: Short
repository: shop
steps:
  - { id: impact, use: core/agent, agents: [architect@1] }
  - { id: review, use: core/agent, agents: [reviewer@1], save_as: src/review.md, when: "${{ !change.small }}" }
  - { id: plan, use: core/approval, show: [impact], when: "${{ !change.small }}" }
  - { id: dev, use: core/agent, writes: code, agents: [developer@1] }
  - { id: tests, use: core/command, with: { run: "true" } }
  - { id: final, use: core/approval, show: [dev], seats: risk }
"#;
    let small = json!([{"path": "src/order.txt", "change": "modify", "why": ""}]);
    let script = json!({
        "impact": [{"result": {"title": "Impact", "conclusion": "Small.", "body": "", "files": small}}],
        "review": [votes("pass", "ok")],
        "dev": [adds("src/pay/card.txt"), adds("src/other.txt"), adds("src/pay/bank.txt")],
    });
    let l = Lab::new(short, script).await;
    let id = l.start("Typo");
    l.through(id).await;
    let order = l.steps(id);
    let at = |s: &str| order.iter().position(|x| x == s).unwrap_or_else(|| panic!("{s} is not in {order:?}"));
    assert!(at("dev:done") < at("review:done") && at("review:done") < at("tests:done"), "{order:?}");
    assert_eq!(l.on_branch(id), "src/order.txt src/pay/card.txt src/review.md");

    // Small this time, so nobody has to look at the plan. Nothing of the first try is left.
    let r = l.core.restart(id, "dev", "Another way", Redo::Before).await.unwrap();
    assert_eq!(r["stays"], false);
    l.through(id).await;
    assert_eq!(l.on_branch(id), "src/order.txt src/other.txt");
    let now: Vec<String> = l.steps(id).into_iter().filter(|s| !s.ends_with('~')).collect();
    assert_eq!(now, ["impact:done", "review:skipped", "plan:skipped", "dev:done", "tests:done", "final:done"]);

    // Large again: the review and the approval of the plan come again.
    l.core.restart(id, "dev", "The bank too", Redo::Before).await.unwrap();
    l.through(id).await;
    assert_eq!(l.on_branch(id), "src/order.txt src/pay/bank.txt src/review.md");
    let now: Vec<String> = l.steps(id).into_iter().filter(|s| !s.ends_with('~')).collect();
    assert!(now.contains(&"review:done".into()) && now.contains(&"plan:done".into()), "{now:?}");
}

/// The approval of a plan that turned out larger than expected is not lost by going back while it is asked for.
#[tokio::test]
async fn an_approval_that_caught_up_is_asked_for_again() {
    let short = r#"
version: 1
name: Short
repository: shop
steps:
  - { id: impact, use: core/agent, agents: [architect@1] }
  - { id: plan, use: core/approval, show: [impact], when: "${{ !change.small }}" }
  - { id: dev, use: core/agent, writes: code, agents: [developer@1] }
  - { id: final, use: core/approval, show: [dev] }
"#;
    for how in [Redo::OnTop, Redo::Before] {
        let small = json!([{"path": "src/order.txt", "change": "modify", "why": ""}]);
        let script = json!({
            "impact": [{"result": {"title": "Impact", "conclusion": "Small.", "body": "", "files": small}}],
            "dev": [adds("src/pay/card.txt"), adds("src/pay/more.txt")],
        });
        let l = Lab::new(short, script).await;
        let id = l.start("Typo");
        assert_eq!(l.asked(id, "approval").await["step"], "plan");
        l.core.restart(id, "dev", "Another way", how).await.unwrap();
        let w = l.asked(id, "approval").await;
        assert_eq!(w["step"], "plan", "{:?}", l.steps(id));
        l.approve(&w, json!({})).await.unwrap();
        l.through(id).await;
    }
}

/// An agent that goes on in its conversation remembers changes that were set back when its try failed.
#[tokio::test]
async fn an_agent_is_told_that_an_unfinished_try_is_gone() {
    let one = "version: 1\nname: One\nrepository: shop\nsteps:\n  - { id: dev, use: core/agent, writes: code, agents: [developer@1] }\n";
    let mut lost = adds("src/half.txt");
    lost["error"] = "the model is overloaded".into();
    let l = Lab::new(one, json!({"dev": [adds("src/a.txt"), lost]})).await;
    let id = l.start("Add a");
    l.through(id).await;
    let told = |n: usize| {
        let all = l.core.db.rows("SELECT prompt FROM agent_runs WHERE run_id = ?1 ORDER BY id", [id]).unwrap();
        all[n]["prompt"].as_str().unwrap().contains("What you changed in it is not there")
    };
    l.core.restart(id, "dev", "More", Redo::OnTop).await.unwrap();
    l.asked(id, "failed").await;
    assert!(!told(1));
    l.core.restart(id, "dev", "", Redo::OnTop).await.unwrap();
    l.asked(id, "failed").await;
    assert!(told(2));
    assert_eq!(l.on_branch(id), "src/a.txt src/order.txt");
}

/// What a step in front of it has changed in the meantime is not thrown away.
#[tokio::test]
async fn a_step_is_taken_back_without_the_work_in_front_of_it() {
    let two = r#"
version: 1
name: Two
repository: shop
steps:
  - { id: api, use: core/agent, writes: code, agents: [architect@1] }
  - { id: page, use: core/agent, writes: code, agents: [developer@1] }
"#;
    let script = json!({
        "api": [adds("src/api1.txt"), adds("src/api2.txt")],
        "page": [adds("src/page1.txt"), adds("src/page2.txt"), adds("src/page3.txt"), adds("src/page4.txt")],
    });
    let l = Lab::new(two, script).await;
    let id = l.start("Both");
    l.through(id).await;
    let r = l.core.restart(id, "page", "Another page", Redo::Before).await.unwrap();
    assert_eq!(r["stays"], false);
    l.through(id).await;
    assert_eq!(l.on_branch(id), "src/api1.txt src/order.txt src/page2.txt");
    l.core.restart(id, "api", "More", Redo::OnTop).await.unwrap();
    l.through(id).await;
    // The second version of the interface was written on top of the page, which cannot be taken out from under it.
    let r = l.core.restart(id, "page", "Yet another", Redo::Before).await.unwrap();
    assert_eq!(r["stays"], true, "nobody was told");
    l.through(id).await;
    assert_eq!(l.on_branch(id), "src/api1.txt src/api2.txt src/order.txt src/page2.txt src/page4.txt");
}

const DEV: &str = r#"
version: 1
name: Dev
repository: shop
steps:
  - { id: dev, name: Build, use: core/agent, writes: code, agents: [developer@1] }
  - { id: test, use: core/command, with: { run: "true" } }
"#;
fn order(text: &str) -> Value {
    writes(json!({"src/order.txt": text}))
}
impl Lab {
    /// What other people do on the base branch meanwhile.
    fn others(&self, file: &str, text: &str) {
        write(self.repo().join(file), text);
        weir_core::git::commit_all(&self.repo(), "Others").unwrap();
    }
    fn last_told(&self, id: i64) -> String {
        let all = self.core.db.rows("SELECT prompt FROM agent_runs WHERE run_id = ?1 ORDER BY id", [id]).unwrap();
        all.last().unwrap()["prompt"].as_str().unwrap().into()
    }
}

/// "Squash and merge" puts the change into the base branch as a commit that the run does not know.
#[tokio::test]
async fn work_that_was_merged_goes_on_from_the_newest_base() {
    for how in [Redo::OnTop, Redo::Before, Redo::Start] {
        let l = Lab::new(DEV, json!({"dev": [order("cancel(reason)\n"), order("cancel(reason, who)\n")]})).await;
        let id = l.start("Reason");
        l.until(id, "done").await;
        let branch = l.run(id)["branch"].as_str().unwrap().to_string();
        git(&l.repo(), &["merge", "--squash", "--quiet", &branch]).unwrap();
        weir_core::git::commit_all(&l.repo(), "Squashed").unwrap();
        l.others("src/new.txt", "from others\n");

        let r = l.core.restart(id, "dev", "And who", how).await.unwrap();
        assert_eq!(r["merged"], true);
        l.until(id, "done").await;
        // Only the new change is on it, on top of everything that is there now.
        git(&l.repo(), &["merge-base", "--is-ancestor", "main", &branch]).unwrap();
        assert_eq!(git(&l.repo(), &["diff", "--name-only", "main", &branch]).unwrap(), "src/order.txt");
        git(&l.repo(), &["merge", "--quiet", &branch]).unwrap();
        assert_eq!(git(&l.repo(), &["show", "main:src/order.txt"]).unwrap(), "cancel(reason, who)");
    }
}

/// Somebody else changed the same line. The agent cannot merge by itself, so it gets both sides to put together.
#[tokio::test]
async fn a_conflict_with_the_base_is_brought_in_for_the_agent() {
    let script = json!({"dev": [order("cancel(reason)\n"), order("cancel(reason, later)\n")]});
    let l = Lab::new(DEV, script).await;
    let id = l.start("Reason");
    l.until(id, "done").await;
    // What does not touch the same place is left to GitHub.
    l.others("src/new.txt", "from others\n");
    l.others("src/order.txt", "cancel(later)\n");
    let r = l.core.restart(id, "dev", "Theirs too", Redo::OnTop).await.unwrap();
    assert_eq!(r["merged"], false);
    l.until(id, "done").await;
    let told = l.last_told(id);
    assert!(told.contains("it conflicts with this change") && told.contains("- src/order.txt"), "{told}");
    assert!(told.contains("Theirs too"));
    let branch = l.run(id)["branch"].as_str().unwrap().to_string();
    assert_eq!(git(&l.repo(), &["diff", "--name-only", "main", &branch]).unwrap(), "src/order.txt");
    git(&l.repo(), &["merge", "--quiet", &branch]).unwrap();
    assert_eq!(git(&l.repo(), &["show", "main:src/order.txt"]).unwrap(), "cancel(reason, later)");
}

#[tokio::test]
async fn an_agent_is_not_done_while_a_conflict_is_left() {
    let script = json!({"dev": [order("cancel(reason)\n"), adds("src/else.txt")]});
    let l = Lab::new(DEV, script).await;
    let id = l.start("Reason");
    l.until(id, "done").await;
    l.others("src/order.txt", "cancel(later)\n");
    l.core.restart(id, "dev", "", Redo::OnTop).await.unwrap();
    let w = l.asked(id, "failed").await;
    let why = w["payload"]["message"].as_str().unwrap();
    assert!(why.contains("Resolve the marks of the conflict in: src/order.txt"), "{why}");
    // Nor can a person wave a broken file through.
    let skip = json!({"action": "skip", "note": "never mind"});
    let e = l.core.decide(w["id"].as_i64().unwrap(), &skip).await.unwrap_err().to_string();
    assert!(e.contains("src/order.txt") && l.run(id)["status"] == "waiting", "{e}");
}

/// Such marks can be what a file is about. Only those that Weir brought in are looked for.
#[tokio::test]
async fn a_file_about_conflicts_is_no_conflict() {
    let text = "How it looks:\n<<<<<<< HEAD\nmine\n=======\ntheirs\n>>>>>>> other\n";
    let l = Lab::new(DEV, json!({"dev": [writes(json!({"src/git.md": text}))]})).await;
    let id = l.start("Explain");
    l.until(id, "done").await;
    assert_eq!(l.on_branch(id), "src/git.md src/order.txt");
}

/// Merged and then taken out again by somebody. The agent remembers work that is not there, so it is told to look.
#[tokio::test]
async fn an_agent_is_told_that_it_goes_on_from_the_base() {
    let l = Lab::new(DEV, json!({"dev": [order("cancel(reason)\n"), order("cancel(who)\n")]})).await;
    let id = l.start("Reason");
    l.until(id, "done").await;
    let branch = l.run(id)["branch"].as_str().unwrap().to_string();
    let who = ["-c", "user.name=t", "-c", "user.email=t@example.com"];
    let git_as = |args: &[&str]| git(&l.repo(), &[&who[..], args].concat()).unwrap();
    git_as(&["merge", "--no-ff", "-m", "Merge", "--quiet", &branch]);
    git_as(&["revert", "-m", "1", "--no-edit", "HEAD"]);
    l.core.restart(id, "dev", "", Redo::OnTop).await.unwrap();
    l.until(id, "done").await;
    assert!(l.last_told(id).contains("others may have changed or reverted parts of it"), "{}", l.last_told(id));
}

/// Taking a step back to before the base was brought in leaves nothing of either behind.
#[tokio::test]
async fn a_step_is_taken_back_to_before_the_base_was_brought_in() {
    let script = json!({"dev": [order("cancel(reason)\n"), order("cancel(reason, later)\n"), adds("src/fresh.txt")]});
    let l = Lab::new(DEV, script).await;
    let id = l.start("Reason");
    l.until(id, "done").await;
    l.others("src/order.txt", "cancel(later)\n");
    l.core.restart(id, "dev", "", Redo::OnTop).await.unwrap();
    l.until(id, "done").await;
    l.core.restart(id, "dev", "", Redo::Before).await.unwrap();
    l.until(id, "done").await;
    let r = l.run(id);
    let (branch, base) = (r["branch"].as_str().unwrap(), r["base_sha"].as_str().unwrap());
    assert_eq!(git(&l.repo(), &["diff", "--name-only", base, branch]).unwrap(), "src/fresh.txt");
}

/// A command that writes code has no harness. That it went through says nothing about a conflict.
#[tokio::test]
async fn a_command_does_not_settle_a_conflict() {
    let pipe =
        DEV.replace("steps:\n", "steps:\n  - { id: fmt, use: core/command, writes: code, with: { run: \"true\" } }\n");
    let l = Lab::new(&pipe, json!({"dev": [order("cancel(reason)\n"), writes(json!({"other.txt": "x"}))]})).await;
    let id = l.start("Reason");
    l.until(id, "done").await;
    l.others("src/order.txt", "cancel(later)\n");
    l.core.restart(id, "dev", "", Redo::OnTop).await.unwrap();
    l.asked(id, "failed").await;
    l.core.restart(id, "fmt", "", Redo::OnTop).await.unwrap();
    let w = l.asked(id, "failed").await;
    assert!(w["payload"]["message"].as_str().unwrap().contains("src/order.txt"), "{w}");
}

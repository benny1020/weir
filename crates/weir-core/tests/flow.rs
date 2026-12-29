mod common;
use common::*;
use serde_json::{Value, json};
use weir_core::git;
use weir_core::people::Redo;

const DEV: &str = r#"
version: 1
name: Development
repository: shop
steps:
  - { id: design, name: Design, use: core/agent, agents: [architect@1] }
  - id: review
    use: core/agent
    agents: [reviewer@1, security@1]
    run: parallel
    on_fail: { back_to: design, max: 1 }
  - { id: plan, name: Plan approval, use: core/approval, show: [design, review], chat_with: design }
  - { id: dev, name: Build, use: core/agent, writes: code, agents: [developer@1] }
  - id: test
    use: core/command
    with: { run: "${{ repository.commands.test }}" }
    on_fail: { back_to: dev, max: 2 }
  - { id: final, name: Final approval, use: core/approval, show: [dev], chat_with: dev }
"#;

fn design() -> Value {
    let options = json!([
        {"id": "a", "label": "New column", "detail": "", "recommended": false},
        {"id": "b", "label": "History table", "detail": "", "recommended": true},
    ]);
    json!({"result": {
        "title": "Ask for a reason",
        "conclusion": "Cancelling asks why.",
        "body": "Store the reason. Show it in statistics.",
        "verdict": "none",
        "decisions": [{"id": "where", "question": "Where is it stored?", "why": "", "options": options}],
    }})
}
fn script() -> Value {
    json!({"design": [design()], "review": [votes("pass", "Fine")],
    "dev": [
        writes(json!({"src/order.txt": "cancel(why)\n"})),
        writes(json!({"src/order.txt": "cancel(reason)\n"}))
    ]})
}

#[tokio::test]
async fn a_request_goes_all_the_way() {
    let l = Lab::new(DEV, script()).await;
    let head = git::head(&l.repo()).unwrap();
    let id = l.start("Ask why an order is cancelled");
    let w = l.asked(id, "approval").await;
    assert_eq!(l.steps(id), ["design:done", "review:done"]);

    // Nobody can approve while a choice is open, or by naming one that is not offered.
    assert!(l.approve(&w, json!({})).await.unwrap_err().to_string().contains("choose an answer"));
    assert!(l.approve(&w, json!({"design/0": "z"})).await.is_err());
    l.approve(&w, json!({"design/0": "b"})).await.unwrap();
    assert!(l.approve(&w, json!({"design/0": "b"})).await.is_err(), "approved twice");

    // The first change fails its test, goes back once and then passes.
    let w = l.asked(id, "approval").await;
    assert_eq!(
        l.steps(id),
        ["design:done", "review:done", "plan:done", "dev:done~", "test:failed~", "dev:done", "test:done"]
    );
    let prompt =
        l.core.db.row("SELECT prompt FROM agent_runs WHERE step = 'dev' ORDER BY id DESC", []).unwrap().unwrap();
    let prompt = prompt["prompt"].as_str().unwrap();
    assert!(prompt.contains("History table") && prompt.contains("ended with code 1"), "{prompt}");
    let r = l.run(id);
    let tree = std::path::PathBuf::from(r["worktree"].as_str().unwrap());
    assert_eq!(w["payload"]["sha"], git::head(&tree).unwrap());
    l.approve(&w, json!({})).await.unwrap();
    l.until(id, "done").await;

    assert_eq!(
        git::git(&l.repo(), &["show", "weir/1-ask-why-an-order-is-cancelled:src/order.txt"]).unwrap(),
        "cancel(reason)"
    );
    assert_eq!(git::head(&l.repo()).unwrap(), head, "the user's own branch moved");
    assert_eq!(git::git(&l.repo(), &["status", "--porcelain"]).unwrap(), "");
    assert!(!tree.exists());
    let audit = l.core.db.rows("SELECT what FROM audit WHERE run_id = ?1", [id]).unwrap();
    assert_eq!(audit.iter().filter(|a| a["what"] == "approve").count(), 2);
}

#[tokio::test]
async fn a_document_is_changed_by_talking_and_checked_again() {
    let mut s = script();
    s["design:chat"] = json!([
        {"result": {
            "reply": "I would leave statistics out.",
            "edits": [{"find": " Show it in statistics.", "replace": " Statistics come later."}],
            "task": "",
        }},
        {"result": {"reply": "Because support asked for it.", "edits": [], "task": ""}}
    ]);
    let l = Lab::new(DEV, s).await;
    let id = l.start("Ask why");
    let old = l.asked(id, "approval").await;
    let m = l.answer(l.say(id, "design", "No statistics please", Some("Show it in statistics.")).unwrap()).await;
    // Talking alone changes nothing.
    assert_eq!(l.core.artifacts(id).unwrap()[0]["version"], 1);
    l.core.apply(m["id"].as_i64().unwrap()).await.unwrap();
    assert!(l.approve(&old, json!({"design/0": "b"})).await.is_err(), "an approval for the old version went through");
    let w = l.asked(id, "approval").await;
    assert_ne!(w["id"], old["id"]);
    assert_eq!(l.steps(id), ["design:done", "review:done~", "review:done"]);
    let a = &l.core.artifacts(id).unwrap()[0];
    assert_eq!(
        (a["version"].as_i64(), a["data"]["body"].as_str()),
        (Some(2), Some("Store the reason. Statistics come later."))
    );
    assert!(l.core.apply(m["id"].as_i64().unwrap()).await.is_err(), "applied twice");

    let m = l.answer(l.say(id, "design", "Why at all?", None).unwrap()).await;
    assert!(m["proposal"].is_null() && l.core.apply(m["id"].as_i64().unwrap()).await.is_err());
}

#[tokio::test]
async fn an_approval_is_refused_when_the_code_moved() {
    let l = Lab::new(DEV, script()).await;
    let id = l.start("Ask why");
    let w = l.asked(id, "approval").await;
    l.approve(&w, json!({"design/0": "a"})).await.unwrap();
    let w = l.asked(id, "approval").await;
    let tree = std::path::PathBuf::from(l.run(id)["worktree"].as_str().unwrap());
    write(tree.join("src/extra.txt"), "sneaked in\n");
    git::commit_all(&tree, "sneak").unwrap();
    assert!(l.approve(&w, json!({})).await.unwrap_err().to_string().contains("code changed"));
}

#[tokio::test]
async fn a_failed_review_goes_back_and_then_asks_a_person() {
    let mut s = script();
    s["review/security"] = json!([votes("fail", "Stores personal data")]);
    let l = Lab::new(DEV, s).await;
    let id = l.start("Ask why");
    let w = l.asked(id, "failed").await;
    assert_eq!(l.steps(id), ["design:done~", "review:failed~", "design:done", "review:failed"]);
    assert!(w["payload"]["message"].as_str().unwrap().contains("personal data"));
    // A person can send it back with a remark.
    *l.core.demo.lock().unwrap() = script();
    l.core.decide(w["id"].as_i64().unwrap(), &json!({"action": "retry", "note": "Mask it"})).await.unwrap();
    l.asked(id, "approval").await;
}

#[tokio::test]
async fn running_again_from_a_step_undoes_what_came_after() {
    let l = Lab::new(DEV, script()).await;
    let id = l.start("Ask why");
    let w = l.asked(id, "approval").await;
    l.approve(&w, json!({"design/0": "a"})).await.unwrap();
    let w = l.asked(id, "approval").await;
    l.core
        .decide(
            w["id"].as_i64().unwrap(),
            &json!({"action": "restart", "step": "design", "how": "before", "note": "Start from the API"}),
        )
        .await
        .unwrap();
    let w = l.asked(id, "approval").await;
    assert_eq!(w["step"], "plan");
    let tree = std::path::PathBuf::from(l.run(id)["worktree"].as_str().unwrap());
    assert_eq!(std::fs::read_to_string(tree.join("src/order.txt")).unwrap(), "cancel()\n");
    assert_eq!(w["payload"]["decisions"].as_array().unwrap().len(), 1, "the earlier choice still counted");
}

#[tokio::test]
async fn nobody_is_asked_the_same_thing_by_two_agents() {
    let l = Lab::new(DEV, script()).await;
    let id = l.start("Ask why");
    l.asked(id, "approval").await;
    let p = l.core.db.row("SELECT prompt FROM agent_runs WHERE step = 'review' ORDER BY id DESC", []).unwrap().unwrap();
    let p = p["prompt"].as_str().unwrap();
    assert!(p.contains("do not ask it again:\n- Where is it stored? (New column / History table)"), "{p}");
}

#[tokio::test]
async fn an_agent_can_ask_first() {
    let mut s = script();
    let questions = json!([{"question": "Required?", "options": ["yes", "no"]}]);
    s["design"] = json!([{"result": {"title": "?", "conclusion": "Unclear", "questions": questions}}, design()]);
    let l = Lab::new(DEV, s).await;
    let id = l.start("Ask why");
    let w = l.asked(id, "question").await;
    assert!(l.core.decide(w["id"].as_i64().unwrap(), &json!({"action": "answer", "answers": [""]})).await.is_err());
    l.core.decide(w["id"].as_i64().unwrap(), &json!({"action": "answer", "answers": ["yes"]})).await.unwrap();
    l.asked(id, "approval").await;
    let p = l.core.db.row("SELECT prompt FROM agent_runs WHERE step = 'design' ORDER BY id DESC", []).unwrap().unwrap();
    assert!(p["prompt"].as_str().unwrap().contains("Required? → **yes**"));
}

const SHORT: &str = r#"
version: 1
name: Short
repository: shop
steps:
  - { id: impact, use: core/agent, agents: [architect@1] }
  - { id: review, use: core/agent, agents: [reviewer@1], when: "${{ !change.small }}" }
  - { id: plan, use: core/approval, show: [impact], when: "${{ !change.small }}" }
  - { id: dev, use: core/agent, writes: code, agents: [developer@1] }
  - { id: final, use: core/approval, show: [dev], seats: risk }
"#;
fn plan_of(files: &[&str]) -> Value {
    let files: Vec<Value> = files.iter().map(|f| json!({"path": f, "change": "modify", "why": ""})).collect();
    json!({"result": {"title": "Impact", "conclusion": "Small.", "body": "", "files": files}})
}

#[tokio::test]
async fn a_small_change_takes_the_short_way() {
    let l = Lab::new(
        SHORT,
        json!({"impact": [plan_of(&["src/order.txt"])], "dev": [writes(json!({"src/order.txt": "x\n"}))]}),
    )
    .await;
    let id = l.start("Typo");
    l.until(id, "done").await;
    assert_eq!(l.steps(id), ["impact:done", "review:skipped", "plan:skipped", "dev:done", "final:done"]);
    assert_eq!(l.core.db.rows("SELECT * FROM audit WHERE what = 'no approval needed'", []).unwrap().len(), 1);
}

#[tokio::test]
async fn a_change_that_grows_has_to_catch_up() {
    let script = json!({
        "impact": [plan_of(&["src/order.txt"])],
        "review": [votes("pass", "ok")],
        "dev": [writes(json!({"src/order.txt": "x\n", "src/pay/card.txt": "y\n"}))],
    });
    let l = Lab::new(SHORT, script).await;
    let id = l.start("Typo");
    let w = l.asked(id, "approval").await;
    assert_eq!(
        (w["step"].as_str(), l.steps(id)),
        (
            Some("plan"),
            ["impact:done", "review:skipped", "plan:skipped", "dev:done", "review:done"].map(String::from).to_vec()
        )
    );
    assert_eq!(w["payload"]["must_view"][0], json!({"path": "src/pay/card.txt", "why": "protected"}));
    assert!(
        l.core
            .decide(w["id"].as_i64().unwrap(), &json!({"action": "approve", "viewed": []}))
            .await
            .unwrap_err()
            .to_string()
            .contains("card.txt")
    );
    l.approve(&w, json!({})).await.unwrap();
    let w = l.asked(id, "approval").await;
    assert_eq!(w["step"], "final", "a protected path is never low risk");
}

#[tokio::test]
async fn an_agent_cannot_talk_its_way_to_the_short_path() {
    // It says one file and names a protected one.
    let l = Lab::new(SHORT, json!({"impact": [plan_of(&["src/pay/card.txt"])], "review": [votes("pass", "ok")]})).await;
    let id = l.start("Typo");
    assert_eq!(l.asked(id, "approval").await["step"], "plan");
}

#[tokio::test]
async fn what_a_person_says_reaches_the_reviewers_too() {
    let mut s = script();
    s["design:chat"] = json!([{"result": {"reply": "Done.", "edits": [], "task": "Leave the statistics out"}}]);
    let l = Lab::new(DEV, s).await;
    let id = l.start("Add a reason");
    l.asked(id, "approval").await;
    let m = l.answer(l.say(id, "design", "Leave the statistics out", None).unwrap()).await;
    l.core.apply(m["id"].as_i64().unwrap()).await.unwrap();
    let told = |step: &str| {
        let q = "SELECT prompt FROM agent_runs WHERE run_id = ?1 AND step = ?2 ORDER BY id DESC LIMIT 1";
        l.core.db.row(q, rusqlite::params![id, step]).unwrap().unwrap()["prompt"].as_str().unwrap().to_string()
    };
    l.asked(id, "approval").await;
    assert!(told("review").contains("**Leave the statistics out**"), "{}", told("review"));
    // It still holds after going back once more with something else to say.
    l.core.restart(id, "design", "Round down to whole won", Redo::Before).await.unwrap();
    l.asked(id, "approval").await;
    let r = told("review");
    assert!(r.contains("**Leave the statistics out**") && r.contains("**Round down to whole won**"), "{r}");
}

#[tokio::test]
async fn an_approval_waits_for_the_answer_in_the_chat() {
    let mut s = script();
    s["design:chat"] = json!([{"ms": 1200, "result": {"reply": "Yes.", "edits": [], "task": ""}}]);
    let l = Lab::new(DEV, s).await;
    let id = l.start("Add a reason");
    let w = l.asked(id, "approval").await;
    l.say(id, "design", "Is it safe?", None).unwrap();
    assert!(l.approve(&w, json!({})).await.unwrap_err().to_string().contains("still answering"));
    // Going back ends the chat first, so its late answer cannot throw away what the next step writes.
    assert!(l.core.restart(id, "dev", "", Redo::OnTop).await.is_err(), "it jumped over the approval");
    l.core.restart(id, "design", "", Redo::Before).await.unwrap();
    let m = l.core.messages(id).unwrap();
    assert_eq!(m.last().unwrap()["status"], "stopped", "{m:#?}");
    l.asked(id, "approval").await;
    tokio::time::sleep(std::time::Duration::from_millis(1300)).await;
    assert!(!l.steps(id).iter().any(|s| s.contains("failed")), "{:?}", l.steps(id));
}

#[tokio::test]
async fn stopping_while_a_step_fails_leaves_nothing_to_decide() {
    for wait in [0, 5, 15, 30] {
        let l = Lab::new(
            "version: 1\nname: Work\nsteps:\n  - { id: look, use: core/command, with: { run: \"exit 1\" } }\n",
            json!({}),
        )
        .await;
        let id = l.start("go");
        while l.run(id)["status"] == "queued" {
            tokio::time::sleep(std::time::Duration::from_millis(1)).await
        }
        tokio::time::sleep(std::time::Duration::from_millis(wait)).await;
        l.core.stop(id).await.unwrap();
        tokio::time::sleep(std::time::Duration::from_millis(150)).await;
        assert_eq!(l.run(id)["status"], "stopped", "after {wait} ms");
        assert!(l.core.open_waits().unwrap().is_empty(), "after {wait} ms");
    }
}

#[tokio::test]
async fn a_person_can_overrule_a_reviewer_but_not_a_test() {
    let mut s = script();
    s["review"] = json!([votes("fail", "I do not like it")]);
    let locked =
        DEV.replace("on_fail: { back_to: design, max: 1 }", "on_fail: { back_to: design, max: 1 }\n    lock: true");
    let l = Lab::new(&locked, s).await;
    let id = l.start("Add a reason");
    let w = l.asked(id, "failed").await;
    let skip = async |note: &str| {
        let w = l.core.current_wait(id).unwrap().unwrap();
        l.core.decide(w["id"].as_i64().unwrap(), &json!({"action": "skip", "note": note})).await
    };
    assert_eq!(w["payload"]["overrule"], 1);
    assert!(skip(" ").await.unwrap_err().to_string().contains("say why"));
    skip("The rule is settled with finance").await.unwrap();
    let w = l.asked(id, "approval").await;
    let o = &w["payload"]["overruled"][0];
    assert_eq!(o["reason"], "The rule is settled with finance");
    assert!(o["said"].as_str().unwrap().contains("I do not like it"));
    let (run, snap, st) = l.core.run(id).unwrap();
    assert!(l.core.report(&run, &snap, &st).unwrap().contains("The rule is settled with finance"));
    let who = l.core.db.rows("SELECT what FROM audit WHERE run_id = ?1", [id]).unwrap();
    assert!(who.iter().any(|a| a["what"] == "overruled the review"));

    // A command that fails has no opinion to overrule.
    let l = Lab::new(
        "version: 1\nname: Work\nsteps:\n  - { id: look, use: core/command, with: { run: \"exit 1\" }, on_fail: { max: 2 }, lock: true }\n",
        json!({}),
    )
    .await;
    let id = l.start("go");
    let w = l.asked(id, "failed").await;
    assert!(w["payload"]["overrule"].is_null());
    let r = l.core.decide(w["id"].as_i64().unwrap(), &json!({"action": "skip", "note": "never mind"})).await;
    assert!(r.unwrap_err().to_string().contains("team standard"));
}

#[tokio::test]
async fn nobody_has_to_wait_for_an_answer_that_does_not_come() {
    let mut s = script();
    s["design:chat"] = json!([{"ms": 60000, "result": {"reply": "Yes.", "edits": [], "task": ""}}]);
    let l = Lab::new(DEV, s).await;
    let id = l.start("Add a reason");
    let w = l.asked(id, "approval").await;
    let m = l.say(id, "design", "Is it safe?", None).unwrap();
    l.core.call("talk.stop", json!({"id": m})).await.unwrap();
    assert_eq!(l.answer(m).await["status"], "stopped");
    let choices = json!({"design/0": "b"});
    l.approve(&w, choices).await.expect("the approval is still held up");
}

#[tokio::test]
async fn a_pull_request_says_each_thing_once() {
    let mut s = script();
    let mut dev = writes(json!({"src/order.txt": "cancel(reason)\n"}));
    let risk = |t: &str| json!([{"text": t, "level": "low"}]);
    dev["result"]["risks"] = risk("Old apps send no reason");
    s["dev"] = json!([dev]);
    s["design"][0]["result"]["risks"] = risk("Worry from the plan");
    let l = Lab::new(
        &DEV.replace(
            "writes: code, agents: [developer@1]",
            "writes: code, agents: [{ use: developer@1, add: { harness: { require: [body], max_files: 5 } } }]",
        ),
        s,
    )
    .await;
    let id = l.start("Add a reason");
    let w = l.asked(id, "approval").await;
    l.approve(&w, json!({"design/0": "b"})).await.unwrap();
    for _ in 0..500 {
        if l.core.current_wait(id).unwrap().is_some_and(|n| n["id"] != w["id"]) {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(20)).await
    }
    let (run, snap, st) = l.core.run(id).unwrap();
    let r = l.core.report(&run, &snap, &st).unwrap();
    assert_eq!(r.matches("Old apps send no reason").count(), 1, "{r}");
    assert!(!r.contains("Worry from the plan") && r.contains("파일 5개 이하") && !r.contains("항목을 채움"), "{r}");
}

/// The engine looks for approvals to carry out all the time, also in the moment when a person presses the button.
#[tokio::test(flavor = "multi_thread")]
async fn an_approval_is_carried_out_once() {
    let one = r#"
version: 1
name: One
repository: shop
steps:
  - { id: design, use: core/agent, agents: [architect@1], save_as: docs/plan.md }
  - { id: ok, use: core/approval, show: [design] }
"#;
    let l = Lab::new(one, json!({"design": [design()]})).await;
    let mut waits = vec![];
    for i in 0..12 {
        let id = l.start(&format!("Work {i}"));
        waits.push((id, l.asked(id, "approval").await));
    }
    let core = l.core.clone();
    // The engine always runs inside of this, and starts new work in it.
    let runtime = tokio::runtime::Handle::current();
    let busy = std::thread::spawn(move || {
        let until = std::time::Instant::now() + std::time::Duration::from_secs(3);
        std::thread::scope(|t| {
            for _ in 0..3 {
                t.spawn(|| {
                    let _inside = runtime.enter();
                    while std::time::Instant::now() < until {
                        let _ = core.tick();
                    }
                });
            }
        })
    });
    for (id, w) in &waits {
        l.approve(w, json!({"design/0": "b"})).await.unwrap_or_else(|e| panic!("run {id}: {e:#}"));
    }
    tokio::task::spawn_blocking(move || busy.join().unwrap()).await.unwrap();
    for (id, _) in waits {
        l.until(id, "done").await;
        assert_eq!(l.steps(id), ["design:done", "ok:done"]);
        let branch = l.run(id)["branch"].as_str().unwrap().to_string();
        let plan = git::git(&l.repo(), &["show", &format!("{branch}:docs/plan.md")]).unwrap();
        assert_eq!(plan.matches("Where is it stored?").count(), 1, "{plan}");
    }
}

/// Going on although a test failed is allowed where nothing locks it, but never without a word.
#[tokio::test]
async fn what_did_not_pass_is_left_behind_with_a_reason() {
    let l = Lab::new(
        "version: 1\nname: Work\nsteps:\n  - { id: test, use: core/command, with: { run: \"exit 1\" }, on_fail: { max: 0 } }\n  \
         - { id: ok, use: core/approval }\n",
        json!({}),
    )
    .await;
    let id = l.start("go");
    let w = l.asked(id, "failed").await["id"].as_i64().unwrap();
    let no = l.core.decide(w, &json!({"action": "skip"})).await.unwrap_err().to_string();
    assert!(no.contains("say why"), "{no}");
    l.core.decide(w, &json!({"action": "skip", "note": "The server of that test is down"})).await.unwrap();
    let last = l.asked(id, "approval").await;
    assert_eq!(last["payload"]["overruled"][0]["reason"], "The server of that test is down");
}

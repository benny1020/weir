//! What must not go by without a word: a review that says nothing, a slip in a condition, a small change with a large
//! effect.

mod common;
use common::*;
use serde_json::{Value, json};

const REVIEW: &str = r#"
version: 1
name: Review
repository: shop
steps:
  - { id: dev, use: core/agent, writes: code, agents: [developer@1] }
  - id: review
    use: core/agent
    agents: [reviewer@1, security@1]
    on_fail: { back_to: dev, max: 1 }
"#;

#[tokio::test]
async fn a_review_without_a_verdict_does_not_pass() {
    let script = json!({
        "dev": [writes(json!({"src/order.txt": "x\n"}))],
        "review/reviewer": [votes("pass", "Fine")],
        // Asked again it says so.
        "review/security": [says("Looked", "I looked at it."), votes("pass", "No way in")],
    });
    let l = Lab::new(REVIEW, script).await;
    let id = l.start("x");
    l.until(id, "done").await;
    let r = l.core.db.rows("SELECT rounds, prompt FROM agent_runs WHERE agent = 'security@1'", []).unwrap();
    assert_eq!(r.len(), 1);
    let rounds = r[0]["rounds"].as_array().unwrap();
    assert_eq!(rounds.len(), 2, "{rounds:#?}");
    assert!(rounds[0].to_string().contains("Say `pass` or `fail`"), "{rounds:#?}");

    // One that never says it holds the work up, also when the other one is content.
    let script = json!({
        "dev": [writes(json!({"src/order.txt": "x\n"}))],
        "review/reviewer": [votes("pass", "Fine")],
        "review/security": [says("Looked", "I looked at it.")],
    });
    let l = Lab::new(REVIEW, script).await;
    let id = l.start("x");
    let w = l.asked(id, "failed").await;
    assert!(w["payload"]["message"].as_str().unwrap().contains("Say `pass` or `fail`"), "{w:#}");
}

#[tokio::test]
async fn a_step_that_only_collects_needs_no_verdict() {
    for free in [
        REVIEW.replace("on_fail: { back_to: dev, max: 1 }", "mode: observe"),
        REVIEW.replace("    on_fail: { back_to: dev, max: 1 }\n", ""),
    ] {
        let script =
            json!({"dev": [writes(json!({"src/order.txt": "x\n"}))], "review": [says("Looked", "Some notes.")]});
        let l = Lab::new(&free, script).await;
        let id = l.start("x");
        l.until(id, "done").await;
    }
}

const WHEN: &str = r#"
version: 1
name: When
repository: shop
steps:
  - { id: look, use: core/agent, agents: [reviewer@1] }
  - { id: next, use: core/command, with: { run: "true" }, when: "${{ WHEN }}" }
"#;

#[tokio::test]
async fn a_slip_in_a_condition_is_found_before_it_leaves_a_step_out() {
    let l = Lab::new(WHEN, json!({})).await;
    let issues = async |when: &str| -> Vec<(bool, String)> {
        let r = l.core.call("pipelines.check", json!({"text": WHEN.replace("WHEN }}", &format!("{when} }}}}"))})).await;
        let issues = r.unwrap()["issues"].as_array().unwrap().clone();
        issues.iter().map(|i| (i["error"] == true, i["message"].as_str().unwrap().to_string())).collect()
    };
    for (slip, says) in [
        ("repository.hots", "`repository.hots` does not exist. There is name, base, commands, host, github"),
        ("!change.smal", "`change.smal` does not exist"),
        ("run.trigered", "`run.trigered` does not exist"),
        ("steps.look.outptu.verdict == 'fail'", "`steps.look.outptu` does not exist"),
        ("steps.look.output.verdct == 'fail'", "`steps.look.output.verdct` does not exist"),
        ("steps.loko.output", "is not an earlier step"),
    ] {
        let found = issues(slip).await;
        assert!(found.iter().any(|(error, m)| *error && m.contains(says)), "{slip}: {found:?}");
    }
    // These can be right: a trigger outside may give more than it says, and some repositories have no such command.
    for (odd, says) in [
        ("event.labl", "nothing says that it gives `event.labl`"),
        ("inputs.urgnt", "nothing says that it gives `inputs.urgnt`"),
        ("repository.commands.e2e", "has no `e2e` command, so this step is left out"),
    ] {
        let found = issues(odd).await;
        assert!(found.iter().any(|(error, m)| !error && m.contains(says)), "{odd}: {found:?}");
        assert!(found.iter().all(|(error, _)| !error), "{odd}: {found:?}");
    }
    for right in ["repository.host", "change.risk == 'high'", "steps.look.output.findings", "inputs.link", "run.test"] {
        assert_eq!(issues(right).await, [], "{right}");
    }
}

/// The list that names are checked against and what a run is really given are two places. They have to stay the same.
#[tokio::test]
async fn names_that_may_be_read_are_the_ones_that_there_are() {
    let l = Lab::new(&WHEN.replace("WHEN }}", "run.id }}"), json!({"look": [votes("pass", "Fine")]})).await;
    let id = l.start("x");
    l.until(id, "done").await;
    let (run, snap, st) = l.core.run(id).unwrap();
    let v = l.core.values(&run, &snap, &st).unwrap();
    let names = |v: &Value| {
        let mut n: Vec<String> = v.as_object().unwrap().keys().cloned().collect();
        n.sort();
        n
    };
    let sorted = |all: &[&str]| {
        let mut n: Vec<String> = all.iter().map(|s| s.to_string()).collect();
        n.sort();
        n
    };
    assert_eq!(names(&v["change"]), sorted(&weir_core::check::CHANGE));
    assert_eq!(names(&v["run"]), sorted(&weir_core::check::RUN));
    assert_eq!(names(&v["repository"]), sorted(&weir_core::check::REPOSITORY));
    for part in names(&v["steps"]["look"]["output"]) {
        assert!(weir_core::agents::RESULT.contains(&part.as_str()), "{part}");
    }
}

const RISK: &str = r#"
version: 1
name: Risk
repository: shop
steps:
  - { id: dev, use: core/agent, writes: code, agents: [developer@1] }
  - { id: final, use: core/approval, show: [dev], seats: risk }
"#;

#[tokio::test]
async fn a_small_change_with_a_large_effect_is_looked_at() {
    for (file, now, asks) in [
        ("src/order.txt", "x\n", false),
        // A new test, and one more line in a test that is there.
        ("tests/new.test.js", "x\n", false),
        ("tests/order.test.js", "one\ntwo\nthree\n", false),
        // It expects less than before.
        ("tests/order.test.js", "one\n", true),
        ("package.json", "{}\n", true),
        ("package-lock.json", "{}\n", true),
        ("app/build.gradle.kts", "x\n", true),
        ("gradle/libs.versions.toml", "x\n", true),
        ("requirements-dev.txt", "x\n", true),
        ("Dockerfile", "x\n", true),
        ("GNUmakefile", "x\n", true),
        ("web/vite.config.ts", "x\n", true),
        (".cargo/config.toml", "x\n", true),
        // A script that some other script calls, and one that only a command of the repository gives away.
        ("scripts/more.sh", "x\n", true),
        ("tools/verify", "x\n", true),
    ] {
        let l = Lab::with(RISK, json!({"dev": [writes(json!({file: now}))]}), |h| {
            let repo = h.parent().unwrap().join("repo");
            std::fs::create_dir_all(repo.join("tests")).unwrap();
            std::fs::write(repo.join("tests/order.test.js"), "one\ntwo\n").unwrap();
            weir_core::git::commit_all(&repo, "a test").unwrap();
            let shop = h.join("repositories/shop.yml");
            let text = std::fs::read_to_string(&shop).unwrap();
            std::fs::write(shop, text.replace("test: sh check.sh", "test: \"CI=1 ./tools/verify --all\"")).unwrap();
        })
        .await;
        let id = l.start("x");
        if asks {
            let w = l.asked(id, "approval").await;
            assert_eq!(w["payload"]["change"]["risk"], "medium", "{file}");
        } else {
            l.until(id, "done").await;
        }
    }
}

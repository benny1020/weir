mod common;
use common::*;
use serde_json::{Value, json};
use weir_core::git;

fn pipe(add: &str) -> String {
    format!(
        "\
version: 1
name: H
repository: shop
steps:
  - id: dev
    use: core/agent
    writes: code
    agents: [{{ use: developer@2{add} }}]
"
    )
}
async fn lab(harness: &str, add: &str, demo: Value) -> Lab {
    let agent = format!("name: developer\nrunner: demo\nharness:\n{harness}");
    Lab::with(&pipe(add), demo, |h| write(h.join("agents/developer/2.yml"), &agent)).await
}
fn rounds(l: &Lab) -> Vec<Vec<(String, bool)>> {
    l.core.db.row("SELECT rounds FROM agent_runs ORDER BY id DESC", []).unwrap().unwrap()["rounds"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| {
            r["checks"]
                .as_array()
                .unwrap()
                .iter()
                .map(|c| (c["name"].as_str().unwrap().to_string(), c["ok"] == true))
                .collect()
        })
        .collect()
}
fn files(l: &Lab, id: i64) -> String {
    git::git(&l.repo(), &["ls-tree", "-r", "--name-only", &l.branch(id)]).unwrap()
}

#[tokio::test]
async fn an_agent_is_not_done_until_its_checks_pass() {
    let l = lab(
        "  checks: [{ name: unit, run: sh check.sh }]\n",
        "",
        json!({"dev": [writes(json!({"src/order.txt": "why\n"})), writes(json!({"src/order.txt": "reason\n"}))]}),
    )
    .await;
    let id = l.start("go");
    l.until(id, "done").await;
    let r = rounds(&l);
    assert_eq!(r.len(), 2);
    assert!(r[0].contains(&("unit".into(), false)) && r[1].iter().all(|c| c.1));
}

#[tokio::test]
async fn it_gives_up_after_its_rounds_and_leaves_nothing_behind() {
    let l = lab(
        "  checks: [sh check.sh]\n  max_rounds: 1\n",
        "",
        json!({"dev": [writes(json!({"src/order.txt": "why\n"}))]}),
    )
    .await;
    let id = l.start("go");
    let w = l.asked(id, "failed").await;
    assert!(w["payload"]["message"].as_str().unwrap().contains("in 2 tries"));
    let tree = std::path::PathBuf::from(l.run(id)["worktree"].as_str().unwrap());
    assert_eq!(std::fs::read_to_string(tree.join("src/order.txt")).unwrap(), "cancel()\n");
}

#[tokio::test]
async fn changes_outside_the_allowed_paths_are_undone() {
    let bad = json!({
        "src/order.txt": "x\n",
        ".github/workflows/ci.yml": "evil\n",
        "docs/a.md": "x\n",
        "src/secret/k": "x\n",
    });
    let l = lab(
        "  allow_paths: [src/**]\n  deny_paths: [src/secret/**]\n",
        "",
        json!({"dev": [writes(bad), writes(json!({}))]}),
    )
    .await;
    let id = l.start("go");
    l.until(id, "done").await;
    assert!(!rounds(&l)[0][0].1);
    assert_eq!(files(&l, id), "check.sh\nsrc/order.txt\ntest/order.test.txt");
}

#[tokio::test]
async fn a_step_can_only_make_it_stricter() {
    let l = lab(
        "  allow_paths: [src/**, docs/**]\n",
        ", add: { harness: { allow_paths: [src/**, other/**] } }",
        json!({"dev": [writes(json!({"src/a": "x\n", "docs/a": "x\n", "other/a": "x\n"})), writes(json!({}))]}),
    )
    .await;
    let id = l.start("go");
    l.until(id, "done").await;
    assert_eq!(files(&l, id), "check.sh\nsrc/a\nsrc/order.txt\ntest/order.test.txt");
}

#[tokio::test]
async fn tests_cannot_be_deleted_and_keys_cannot_be_added() {
    let key = format!("t = \"ghp_{}\"\n", "a1B2".repeat(9));
    let script = json!({"dev": [
        writes(json!({"test/order.test.txt": null})),
        writes(json!({"test/order.test.txt": "expects a reason\n", "src/a": key}))
    ]});
    let l = lab("  max_rounds: 1\n", "", script).await;
    let w = {
        let id = l.start("go");
        l.asked(id, "failed").await
    };
    let r = rounds(&l);
    assert!(
        r[0].contains(&("테스트를 지우지 않음".into(), false))
            && r[1].contains(&("키나 토큰이 섞이지 않음".into(), false)),
        "{r:?}"
    );
    assert!(!w.to_string().contains("ghp_a1"), "the key itself was repeated");
}

#[tokio::test]
async fn size_and_required_parts_are_counted_by_the_core() {
    let mut fine = writes(json!({"src/b": null, "src/order.txt": "x\n"}));
    fine["result"]["risks"] = json!([{"text": "none known", "level": "low"}]);
    let l = lab(
        "  max_files: 1\n  max_lines: 5\n  require: [risks]\n",
        "",
        json!({"dev": [writes(json!({"src/order.txt": "1\n2\n3\n4\n5\n6\n", "src/b": "x\n"})), fine]}),
    )
    .await;
    let id = l.start("go");
    l.until(id, "done").await;
    assert_eq!(rounds(&l)[0].iter().filter(|c| !c.1).count(), 3);
}

#[tokio::test]
async fn a_reader_cannot_change_code() {
    let p = "version: 1\nname: R\nrepository: shop\nsteps:\n  - { id: look, use: core/agent, agents: [reviewer@1] }\n";
    let l = Lab::new(p, json!({"look": [writes(json!({"src/order.txt": "changed\n"}))]})).await;
    let id = l.start("go");
    l.until(id, "done").await;
    assert_eq!(git::git(&l.repo(), &["show", &format!("{}:src/order.txt", l.branch(id))]).unwrap(), "cancel()");
}

#[tokio::test]
async fn a_planted_git_hook_never_runs() {
    let l = lab("  checks: [\"true\"]\n", "", json!({"dev": [writes(json!({"src/order.txt": "x\n"}))]})).await;
    let mark = l.dir.path().join("hooked");
    for h in ["pre-commit", "post-commit", "post-checkout", "commit-msg"] {
        let f = l.repo().join(".git/hooks").join(h);
        write(f.clone(), &format!("#!/bin/sh\ntouch {}\n", mark.display()));
        std::fs::set_permissions(&f, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    }
    let id = l.start("go");
    l.until(id, "done").await;
    assert!(!mark.exists());
}

#[tokio::test]
async fn a_check_runs_behind_the_walls() {
    if weir_core::sandbox::within_another() {
        return eprintln!("left out: there is no sandbox in a sandbox");
    }
    // The change itself is a check script that tries to approve its own work.
    let l = lab(
        "  checks: [sh src/check.sh]\n  max_rounds: 0\n",
        "",
        json!({"dev": [writes(json!({"src/check.sh": "\
echo x > ../../weir.db || true
cat ../../weir.db && exit 0
exit 3
"}))]}),
    )
    .await;
    let id = l.start("go");
    let w = l.asked(id, "failed").await;
    assert!(w["payload"]["message"].as_str().unwrap().contains("not permitted"), "{w:#}");
}

/// The way to the internet is said for both tools, each with what it opens there.
#[tokio::test]
async fn the_internet_for_an_agent_comes_with_a_warning() {
    let l = Lab::new("version: 1\nname: P\nsteps: []\n", json!({})).await;
    for (runner, model, what) in
        [("claude-code", "claude-opus-5-6", "sign-ins"), ("codex", "gpt-6.3-astra", "every file")]
    {
        let text = format!("name: A\nrunner: {runner}\nmodel: {model}\nharness: {{ network: true }}\n");
        let r = l.core.call("agents.check", json!({"text": text})).await.unwrap();
        assert_eq!(r["issues"][0]["error"], false, "{r}");
        assert!(r["issues"][0]["message"].as_str().unwrap().contains(what), "{r}");
    }
}

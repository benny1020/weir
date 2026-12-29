//! Many runs at the same time, of several pipelines and in one repository: each has its own, and none waits for long.

mod common;
use common::*;
use serde_json::{Value, json};
use weir_core::git;

/// Writes its number where every run writes, and looks some time later whether it is still there.
const WORK: &str = r#"
set -e
echo "$WEIR_RUN" > "$TMPDIR/shared"; echo "$WEIR_RUN" > out.txt
sleep 0.2
test "$(cat "$TMPDIR/shared")" = "$WEIR_RUN"; test "$(cat out.txt)" = "$WEIR_RUN"
"#;
/// The folders of the others are closed. That takes the sandbox, and there is none inside a run of Weir.
const CLOSED: &str = r#"
for other in "${TMPDIR%-*}"-*; do
  test "$other" = "$TMPDIR" || ! cat "$other/shared" 2>/dev/null || exit 9
done
"#;

fn pipeline(name: &str) -> String {
    let closed = if weir_core::sandbox::within_another() { "" } else { CLOSED };
    let run = json!(format!("{WORK}{closed}"));
    format!(
        "version: 1\nname: {name}\nrepository: shop\ntriggers: [{{ use: core/manual }}]\nsteps:\n  \
         - {{ id: work, use: core/command, with: {{ run: {run} }} }}\n"
    )
}
async fn lab(settings: &str) -> Lab {
    let lab = Lab::with(&pipeline("p"), json!({}), |home| {
        for name in ["q", "r"] {
            write(home.join(format!("pipelines/{name}.yml")), &pipeline(name))
        }
        write(home.join("weir.yml"), settings);
    })
    .await;
    for p in ["p", "q", "r"] {
        lab.core.call("pipelines.deploy", json!({"id": p})).await.unwrap();
    }
    lab
}
async fn go(lab: &Lab, pipeline: &str, title: &str) -> i64 {
    let r = lab.core.call("runs.start", json!({"pipeline": pipeline, "request": "x", "title": title})).await.unwrap();
    r["run"].as_i64().unwrap()
}

#[tokio::test(flavor = "multi_thread")]
async fn runs_side_by_side_have_nothing_of_each_other() {
    let lab = lab("name: T\nmax_runs: 12\n").await;
    // The remote is ahead of what this computer knows, and every run has to notice.
    let far = lab.dir.path().join("far.git");
    let at = |p: &std::path::Path| p.to_string_lossy().into_owned();
    git::git(lab.dir.path(), &["clone", "-q", "--bare", &at(&lab.repo()), &at(&far)]).unwrap();
    git::git(&lab.repo(), &["remote", "add", "origin", &at(&far)]).unwrap();
    let other = lab.dir.path().join("other");
    git::git(lab.dir.path(), &["clone", "-q", &at(&far), &at(&other)]).unwrap();
    write(other.join("news.txt"), "news\n");
    let newest = git::commit_all(&other, "news").map(|_| git::head(&other).unwrap()).unwrap();
    git::git(&other, &["push", "-q", "origin", "main"]).unwrap();
    let before = (git::head(&lab.repo()).unwrap(), git::git(&lab.repo(), &["status", "--porcelain"]).unwrap());

    let mut runs = vec![];
    for i in 0..12 {
        runs.push(go(&lab, ["p", "q", "r"][i % 3], "같은 제목").await)
    }
    let mut branches = std::collections::HashSet::new();
    for id in runs {
        let r = lab.until(id, "done").await;
        assert_eq!(r["base_sha"], newest.as_str(), "run {id} began with an old state");
        let branch = r["branch"].as_str().unwrap().to_string();
        assert!(branch.starts_with(&format!("weir/{id}-")), "{branch}");
        branches.insert(branch);
        // It is said to be done a moment before everything of it is put away.
        let tree = std::path::PathBuf::from(r["worktree"].as_str().unwrap());
        for _ in 0..500 {
            if !tree.exists() {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(20)).await
        }
        assert!(!tree.exists(), "its checkout is still there");
    }
    assert_eq!(branches.len(), 12);
    // The folder of the person is as it was.
    let after = (git::head(&lab.repo()).unwrap(), git::git(&lab.repo(), &["status", "--porcelain"]).unwrap());
    assert_eq!(before, after);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_pipeline_with_a_lot_to_do_does_not_hold_up_another() {
    let lab = lab("name: T\nmax_runs: 2\n").await;
    let mut many = vec![];
    for _ in 0..6 {
        many.push(go(&lab, "p", "many").await)
    }
    let one = go(&lab, "q", "one").await;
    let ended = |r: &Value| r["ended_at"].as_str().unwrap().to_string();
    let one = ended(&lab.until(one, "done").await);
    let mut later = 0;
    for id in many {
        later += usize::from(ended(&lab.until(id, "done").await) > one)
    }
    assert!(later >= 3, "it was the last although nothing of its pipeline was going on: {later} came after it");
}

#[tokio::test(flavor = "multi_thread")]
async fn how_much_goes_on_at_the_same_time_can_be_changed_while_it_does() {
    let lab = lab("name: T\nmax_runs: 1\n").await;
    let mut runs = vec![];
    for _ in 0..6 {
        runs.push(go(&lab, "p", "x").await)
    }
    let more = json!({"settings": {"name": "T", "max_runs": 8}});
    lab.core.call("settings.save", more).await.unwrap();
    let mut most = 0;
    for _ in 0..100 {
        let n = lab.core.db.row("SELECT count(*) AS n FROM runs WHERE status = 'running'", []).unwrap().unwrap();
        most = most.max(n["n"].as_i64().unwrap());
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }
    assert!(most >= 4, "only {most} at the same time");
    for id in runs {
        lab.until(id, "done").await;
    }
}

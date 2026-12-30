//! One run that changes several repositories: an app, and the library that it uses.

mod common;
use common::*;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use weir_core::git::{self, git};
use weir_core::people::Redo;

const PIPELINE: &str = "\
version: 1
name: p
repository: any
triggers: [{ use: core/manual }]
steps:
  - { id: dev, name: Build, use: core/agent, writes: code, agents: [{ use: developer@1 }] }
  - { id: test, use: core/command, with: { run: \"${{ repository.commands.test }}\" }, on_fail: { back_to: dev, max: 1 } }
  - { id: pr, use: host/pr@1, when: \"${{ repository.host }}\" }
  - { id: checks, use: host/checks@1, with: { none_ok: false }, when: \"${{ repository.host }}\", on_fail: { back_to: dev, max: 1 } }
  - { id: ok, use: core/approval, undo_window: 0, seats: risk }
  - { id: merge, use: host/merge@1, when: \"${{ repository.host }}\" }
";

/// A host that writes down what it is asked for. The checks of the app pass once the library is `published`, and what is
/// in the file `broken` fails once.
fn host(home: &Path) {
    let steps = include_str!("../src/host.yml").split_once("\nsteps:").unwrap().1;
    let dir = home.join("extensions/github/2.0.0");
    write(
        dir.join("extension.yml"),
        &format!("api: 1\nname: github\nversion: 2.0.0\nrun: [sh, main.sh]\nprovides: [host]\n\nsteps:{steps}\n"),
    );
    let at = home.parent().unwrap().display();
    write(
        dir.join("main.sh"),
        &format!(
            r#"read -r call
get() {{ printf '%s' "$call" | sed -n "s/.*\"$1\":\"\([^\"]*\)\".*/\1/p"; }}
what=run:$(printf '%s' "$call" | sed -n 's/.*"method":"run:\([^"]*\)".*/\1/p'); dir=$(get dir); name=${{dir##*/}}
printf '%s\n' "$call" >> '{at}/calls'
fail() {{ printf '{{"id":1,"error":{{"message":"%s"}}}}\n' "$1"; exit; }}
if grep -qx "$what $name" '{at}/broken' 2>/dev/null; then rm '{at}/broken'; fail "no answer"; fi
if [ "$what" = run:checks ] && [ "$name" = repo ] && [ ! -e '{at}/published' ]; then fail "the library is too old"; fi
merged=false; if [ "$what" = run:merge ]; then merged=true; fi
printf '{{"id":1,"result":{{"output":{{"number":7,"url":"https://github/%s/7","merged":%s}}}}}}\n' "$name" "$merged"
"#
        ),
    );
}

struct Two(Lab);
impl std::ops::Deref for Two {
    type Target = Lab;
    fn deref(&self) -> &Lab {
        &self.0
    }
}
impl Two {
    async fn new(demo: Value) -> Two {
        Self::with(PIPELINE, demo, "").await
    }
    async fn with(pipeline: &str, demo: Value, more: &str) -> Two {
        let lab = Lab::with(pipeline, demo, |home| {
            host(home);
            let library = home.parent().unwrap().join("common");
            write(library.join("src/lib.txt"), "old\n");
            write(library.join("AGENTS.md"), "Rules of the library\n");
            write(library.join("check.sh"), "test -s src/lib.txt && echo \"library ok\"\n");
            git(&library, &["init", "-q", "-b", "main"]).unwrap();
            git::commit_all(&library, "init").unwrap();
            for (id, folder, test) in [
                ("shop", "repo", "grep -q new ../common/src/lib.txt && echo \\\"app ok\\\""),
                ("common", "common", "sh check.sh"),
            ] {
                let at = home.parent().unwrap().join(folder);
                git(&at, &["remote", "add", "origin", &format!("https://github.com/acme/{id}.git")]).unwrap();
                write(
                    home.join(format!("repositories/{id}.yml")),
                    &format!(
                        "name: {id}\npath: {}\nprotected: [\"src/pay/**\"]\ncommands: {{ test: \"{test}\" }}\n{}",
                        at.display(),
                        if id == "common" { more } else { "" }
                    ),
                )
            }
        })
        .await;
        lab.deploy();
        Two(lab)
    }
    fn library(&self) -> PathBuf {
        self.dir.path().join("common")
    }
    fn file(&self, name: &str, text: &str) {
        std::fs::write(self.dir.path().join(name), text).unwrap()
    }
    async fn begin(&self, more: Value) -> anyhow::Result<i64> {
        let mut p = json!({"pipeline": "p", "repository": "shop", "along": ["common"], "request": "A secret plan"});
        more.as_object().unwrap().iter().for_each(|(k, v)| p[k] = v.clone());
        Ok(self.core.call("runs.start", p).await?["run"].as_i64().unwrap())
    }
    /// What the host was asked for so far, such as `pr common`.
    fn calls(&self) -> Vec<(String, Value)> {
        let all = std::fs::read_to_string(self.dir.path().join("calls")).unwrap_or_default();
        let one = |l: &str| {
            let c: Value = serde_json::from_str(l).unwrap();
            let dir = c["params"]["run"]["dir"].as_str().unwrap().rsplit('/').next().unwrap().to_string();
            (format!("{} {dir}", c["method"].as_str().unwrap().trim_start_matches("run:")), c["params"].clone())
        };
        all.lines().map(one).collect()
    }
    fn asked(&self) -> Vec<String> {
        self.calls().into_iter().map(|c| c.0).collect()
    }
    fn wake(&self, run: i64) {
        let sql = "UPDATE step_runs SET wake_at = '2000-01-01' WHERE run_id = ?1 AND status = 'sleeping'";
        assert_eq!(self.core.db.exec(sql, [run]).unwrap(), 1);
    }
}

/// A run is over a moment before its checkouts are.
async fn gone(dir: &Path) {
    for _ in 0..1000 {
        if !dir.exists() {
            return;
        }
        tokio::time::sleep(std::time::Duration::from_millis(20)).await
    }
    panic!("{} is still there", dir.display())
}

/// The app takes what is new in the library, and both change in one step.
fn both() -> Value {
    writes(json!({"src/order.txt": "uses the new one, for a reason\n", "../common/src/lib.txt": "new\n"}))
}

#[tokio::test(flavor = "multi_thread")]
async fn an_app_and_its_library_are_changed_and_merged_in_order() {
    let l = Two::new(json!({"dev": [both()]})).await;
    let id = l.begin(json!({})).await.unwrap();
    let w = l.0.asked(id, "approval").await;

    // Two checkouts side by side, under the names that they have on this computer.
    let run = l.run(id);
    let at = PathBuf::from(run["worktree"].as_str().unwrap());
    assert!(at.ends_with(format!("{id}-repos/repo")) && at.join("../common/src/lib.txt").exists(), "{at:?}");
    // The library is tested first, and the app against what has changed in it.
    let test = l.core.db.row("SELECT output FROM step_runs WHERE step = 'test'", []).unwrap().unwrap();
    assert_eq!(test["output"]["text"], "# common\nlibrary ok\n\n# shop\napp ok");
    // The agent knows both, with the rules of each.
    let told = l.core.db.row("SELECT system FROM agent_runs WHERE run_id = ?1", [id]).unwrap().unwrap();
    let told = told["system"].as_str().unwrap();
    for part in ["../common/AGENTS.md", "Rules of the library", "merged in this order: `common`, `shop`"] {
        assert!(told.contains(part), "{part} is not in\n{told}");
    }

    // A pull request for each. What the whole work is about stays in the one of the app.
    assert_eq!(l.asked(), ["pr common", "pr repo", "checks common", "checks repo"]);
    let calls = l.calls();
    let (library, app) = (calls[0].1["report"].as_str().unwrap(), calls[1].1["report"].as_str().unwrap());
    assert!(!library.contains("secret plan") && !library.contains("shop"), "{library}");
    assert!(library.contains("`src/lib.txt` (+1 -1)") && !library.contains("order.txt"), "{library}");
    assert!(app.contains("A secret plan") && app.contains("- common: https://github/common/7"), "{app}");
    assert_ne!(calls[0].1["run"]["sha"], calls[1].1["run"]["sha"]);
    assert_ne!(calls[0].1["context"]["idempotency_key"], calls[1].1["context"]["idempotency_key"]);

    // The app cannot pass before the library is merged. Nobody is sent back for that, and it is said at the approval.
    assert_eq!(w["payload"]["later"][0]["name"], "shop");
    assert!(w["payload"]["later"][0]["said"].as_str().unwrap().contains("too old"));
    assert_eq!(l.steps(id), ["dev:done", "test:done", "pr:done", "checks:done"]);
    // Two small changes that need each other are no small change.
    assert_eq!(w["payload"]["change"]["risk"], "medium");
    assert_eq!(w["payload"]["change"]["small"], false);

    l.approve(&w, json!({})).await.unwrap();
    l.until(id, "sleeping").await;
    assert_eq!(l.asked()[4..], ["merge common", "checks repo"]);
    let why = l.core.db.row("SELECT output FROM step_runs WHERE status = 'sleeping'", []).unwrap().unwrap();
    assert!(why["output"]["reason"].as_str().unwrap().contains("What shop needs is merged"), "{why:#}");

    l.file("published", "");
    l.wake(id);
    let run = l.until(id, "done").await;
    // Nothing is merged twice, and each with the commit that was approved for it.
    assert_eq!(l.asked()[6..], ["checks repo", "merge repo"]);
    // The last look at the checks is as strict as the pipeline wants it.
    assert_eq!(l.calls()[6].1["config"]["none_ok"], false);
    for (call, repo) in [(4, l.library()), (7, l.repo())] {
        let tip = git(&repo, &["rev-parse", run["branch"].as_str().unwrap()]).unwrap();
        assert_eq!(l.calls()[call].1["run"]["approved"], tip);
    }
    let done = l.core.db.row("SELECT output FROM step_runs WHERE step = 'merge'", []).unwrap().unwrap();
    assert_eq!(done["output"]["all"].as_array().unwrap().len(), 2, "{done:#}");
    assert_eq!(done["output"]["url"], "https://github/repo/7");

    // Nothing is left of the checkouts, and nobody has touched the folders of the person.
    gone(at.parent().unwrap()).await;
    assert_eq!(std::fs::read_to_string(l.library().join("src/lib.txt")).unwrap(), "old\n");
    // What changed can still be read, file by file.
    let files = l.core.call("runs.diff", json!({"id": id})).await.unwrap();
    let files: Vec<&str> = files.as_array().unwrap().iter().map(|f| f["path"].as_str().unwrap()).collect();
    assert_eq!(files, ["src/order.txt", "../common/src/lib.txt"]);
    let one = l.core.call("runs.diff", json!({"id": id, "path": "../common/src/lib.txt"})).await.unwrap();
    assert!(one["diff"].as_str().unwrap().contains("+new"), "{one:#}");
    // It is found under both.
    for repository in ["shop", "common"] {
        let list = l.core.call("runs.list", json!({"repository": repository})).await.unwrap();
        assert_eq!(list[0]["along"], json!(["common"]), "{repository}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_repository_where_nothing_has_changed_gets_no_pull_request() {
    let l = Two::new(json!({"dev": [writes(json!({"../common/src/lib.txt": "new\n"}))]})).await;
    let id = l.begin(json!({})).await.unwrap();
    // One changed repository is a small change like any other, so nobody is asked.
    l.until(id, "done").await;
    assert_eq!(l.asked(), ["pr common", "checks common", "merge common"]);
}

#[tokio::test(flavor = "multi_thread")]
async fn what_is_done_already_is_not_done_again() {
    let l = Two::new(json!({"dev": [both()]})).await;
    l.file("broken", "run:pr repo\n");
    let id = l.begin(json!({})).await.unwrap();
    let w = l.0.asked(id, "failed").await;
    assert!(w["payload"]["message"].as_str().unwrap().contains("shop: no answer"), "{w:#}");
    l.core.decide(w["id"].as_i64().unwrap(), &json!({"action": "retry"})).await.unwrap();
    let w = l.0.asked(id, "approval").await;
    assert_eq!(l.asked()[..3], ["pr common", "pr repo", "pr repo"]);

    // One is merged and the other is not. Going back on its own would be wrong now, so a person is asked.
    l.file("published", "");
    l.file("broken", "run:merge repo\n");
    l.approve(&w, json!({})).await.unwrap();
    let w = l.0.asked(id, "failed").await;
    assert_eq!(l.asked().last().unwrap(), "merge repo");
    l.core.decide(w["id"].as_i64().unwrap(), &json!({"action": "retry"})).await.unwrap();
    l.until(id, "done").await;
    assert_eq!(l.asked().iter().filter(|c| *c == "merge common").count(), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn work_that_is_half_merged_goes_on_in_the_other_repository() {
    let again = writes(json!({"src/order.txt": "another reason\n"}));
    for how in [Redo::OnTop, Redo::Before, Redo::Start] {
        let l = Two::new(json!({"dev": [both(), again]})).await;
        let id = l.begin(json!({})).await.unwrap();
        l.0.asked(id, "approval").await;
        let (branch, began) = (l.branch(id), l.run(id)["base_sha"].as_str().unwrap().to_string());
        git(&l.library(), &["remote", "remove", "origin"]).unwrap();
        git(&l.repo(), &["remote", "remove", "origin"]).unwrap();
        git(&l.library(), &["merge", "--squash", "--quiet", &branch]).unwrap();
        git::commit_all(&l.library(), "Squashed").unwrap();
        l.core.restart(id, "dev", "", how).await.unwrap();
        l.0.asked(id, "approval").await;
        let run = l.run(id);
        // The library goes on from where its base is now, and the app from where it was.
        let now: Vec<&str> = run["base_sha"].as_str().unwrap().lines().collect();
        assert_eq!(now[0], began.lines().next().unwrap(), "{how:?}");
        assert_eq!(now[1], format!("{} ../common", git::head(&l.library()).unwrap()), "{how:?}");
        let files = l.core.call("runs.diff", json!({"id": id})).await.unwrap();
        assert_eq!(files.as_array().unwrap().len(), 1, "{how:?}: {files:#}");
        let told = l.core.db.rows("SELECT prompt FROM agent_runs ORDER BY id", []).unwrap();
        assert!(told[1]["prompt"].as_str().unwrap().contains("in `common` was merged into `main`"), "{how:?}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_base_that_moved_on_is_brought_into_its_own_repository() {
    let theirs = writes(json!({"../common/src/lib.txt": "new, and theirs\n"}));
    let l = Two::new(json!({"dev": [both(), theirs]})).await;
    let id = l.begin(json!({})).await.unwrap();
    l.0.asked(id, "approval").await;
    for repo in [l.library(), l.repo()] {
        git(&repo, &["remote", "remove", "origin"]).unwrap();
    }
    write(l.library().join("src/lib.txt"), "theirs\n");
    git::commit_all(&l.library(), "Others").unwrap();
    l.core.restart(id, "dev", "", Redo::OnTop).await.unwrap();
    l.0.asked(id, "approval").await;
    let told = l.core.db.rows("SELECT prompt FROM agent_runs ORDER BY id", []).unwrap();
    assert!(told[1]["prompt"].as_str().unwrap().contains("- ../common/src/lib.txt"), "{}", told[1]["prompt"]);
    assert!(git::holds(&l.library(), &git::head(&l.library()).unwrap()));
    let tip = git(&l.library(), &["merge-base", "main", &l.branch(id)]).unwrap();
    assert_eq!(tip, git::head(&l.library()).unwrap());
}

/// Rules about paths hold inside each repository, whichever of them it is.
#[tokio::test(flavor = "multi_thread")]
async fn rules_about_paths_hold_in_every_repository() {
    let pipeline = PIPELINE
        .replace("{ use: developer@1 }", "{ use: developer@1, add: { harness: { deny_paths: [\"docs/**\"] } } }");
    let more = json!({"../common/src/pay/card.txt": "4\n", "../common/src/lib.txt": "new\n"});
    let mut first = writes(more.clone());
    first["write"]["../common/docs/a.md"] = "no\n".into();
    let second = writes(more);
    let l = Two::with(&pipeline, json!({"dev": [first, second]}), "").await;
    let id = l.begin(json!({})).await.unwrap();
    let w = l.0.asked(id, "approval").await;
    assert_eq!(w["payload"]["must_view"], json!([{"path": "../common/src/pay/card.txt", "why": "protected"}]));
    assert_eq!(w["payload"]["change"]["risk"], "high");
    let rounds = l.core.db.row("SELECT rounds FROM agent_runs", []).unwrap().unwrap();
    let said = rounds["rounds"][0].to_string();
    assert!(said.contains("../common/docs/a.md"), "{said}");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_finished_run_can_be_talked_about_with_both_repositories() {
    let l = Two::new(
        json!({"dev": [writes(json!({"../common/src/lib.txt": "new\n"}))], "talk": [{"result": {"reply": "Yes"}}]}),
    )
    .await;
    let id = l.begin(json!({})).await.unwrap();
    let at = PathBuf::from(l.until(id, "done").await["worktree"].as_str().unwrap());
    gone(at.parent().unwrap()).await;
    let m = l.say(id, "dev", "Why?", None).unwrap();
    assert_eq!(l.answer(m).await["body"], "Yes");
    assert_eq!(std::fs::read_to_string(at.join("../common/src/lib.txt")).unwrap(), "new\n");
    l.core.call("runs.delete", json!({"id": id})).await.unwrap();
    assert!(!at.parent().unwrap().exists());
}

#[tokio::test(flavor = "multi_thread")]
async fn repositories_that_cannot_go_together_are_refused_before_the_start() {
    let l = Two::new(json!({})).await;
    let home = l.core.ws.home.clone();
    let add = |id: &str, path: PathBuf, rest: &str| {
        write(home.join(format!("repositories/{id}.yml")), &format!("name: {id}\npath: {}\n{rest}", path.display()))
    };
    let test = "commands: { test: \"true\" }\n";
    add("twin", l.library(), test);
    add("same", l.dir.path().join("other/COMMON"), test);
    add("untested", l.dir.path().join("untested"), "");
    add("nowhere", l.dir.path().join("nowhere"), test);
    for name in ["other/COMMON", "untested", "nowhere"] {
        let at = l.dir.path().join(name);
        write(at.join("a.txt"), "a\n");
        git(&at, &["init", "-q", "-b", "main"]).unwrap();
        git::commit_all(&at, "init").unwrap();
    }
    for (along, why) in [
        (json!(["shop"]), "`shop` and `shop` are the same repository"),
        (json!(["common", "twin"]), "`twin` and `common` are the same repository"),
        (json!(["common", "same"]), "have the same name, so they cannot lie side by side"),
        (json!(["untested"]), "repository `untested` has no `test` command"),
        (json!(["nowhere"]), "`shop` is at a code host and `nowhere` is at none"),
        (json!(["gone"]), "gone"),
    ] {
        let said = format!("{:#}", l.begin(json!({"along": along})).await.unwrap_err());
        assert!(said.contains(why), "{along}: {said}");
        let ahead = json!({"pipeline": "p", "repository": "shop", "along": along});
        let ahead = l.core.call("runs.ahead", ahead).await.unwrap();
        assert_eq!(ahead["problem"], said, "what is said before the start is what would be said at it");
    }
}

/// Nobody has agreed to that when the pipeline was deployed.
#[tokio::test(flavor = "multi_thread")]
async fn what_only_comes_with_another_repository_is_looked_at_first() {
    let pipeline = PIPELINE.replace(
        "run: \"${{ repository.commands.test }}\" }",
        "run: \"${{ repository.commands.test }}\", secrets: { KEY: registry } }",
    );
    let l = Two::with(&pipeline, json!({"dev": [both()]}), "readable: [\"~/.of-the-library\"]\n").await;
    l.core.call("secrets.set", json!({"name": "registry", "value": "of-the-registry"})).await.unwrap();
    let said = l.begin(json!({})).await.unwrap_err().to_string();
    assert!(said.contains("Look at it before you start"), "{said}");
    let ahead = json!({"pipeline": "p", "repository": "shop", "along": ["common"]});
    let ahead = l.core.call("runs.ahead", ahead).await.unwrap()["brought"].clone();
    let ways: Vec<String> = ahead.as_array().unwrap().iter().map(|w| format!("{} {}", w["text"], w["to"])).collect();
    assert_eq!(ways, ["\"registry\" \"common: sh check.sh\"", "\"~/.of-the-library\" \"common\""]);
    // Half of a yes is none.
    assert!(l.begin(json!({"agreed": [ahead[0]]})).await.is_err());
    l.begin(json!({"agreed": ahead})).await.unwrap();
    // On its own the app needs no such yes.
    l.core.call("runs.start", json!({"pipeline": "p", "repository": "shop", "request": "x"})).await.unwrap();
}

/// What a person has opened for the library is not for the tests of the app. Its secret goes where they have said yes.
#[tokio::test(flavor = "multi_thread")]
async fn a_command_sees_what_is_open_for_its_own_repository() {
    if weir_core::sandbox::within_another() {
        return;
    }
    let private = tempfile::tempdir_in(std::env::var("HOME").unwrap()).unwrap();
    let file = private.path().join("npmrc");
    std::fs::write(&file, "password\n").unwrap();
    let see = format!("cat {} 2>/dev/null || echo closed", file.display());
    let pipeline = PIPELINE.replace("${{ repository.commands.test }}", "${{ repository.commands.see }}");
    let l = Two::with(&pipeline, json!({"dev": [both()]}), &format!("readable: [\"{}\"]\n", file.display())).await;
    for id in ["shop", "common"] {
        let at = l.core.ws.home.join(format!("repositories/{id}.yml"));
        let text =
            std::fs::read_to_string(&at).unwrap().replace("commands: {", &format!("commands: {{ see: \"{see}\","));
        write(at, &text)
    }
    let ahead = json!({"pipeline": "p", "repository": "shop", "along": ["common"]});
    let seen = l.core.call("runs.ahead", ahead).await.unwrap()["brought"].clone();
    let id = l.begin(json!({"agreed": seen})).await.unwrap();
    l.0.asked(id, "approval").await;
    let test = l.core.db.row("SELECT output FROM step_runs WHERE step = 'test'", []).unwrap().unwrap();
    assert_eq!(test["output"]["text"], "# common\npassword\n\n# shop\nclosed");
}

/// The app was closed after it had made one of the two checkouts, and before it wrote that down.
#[tokio::test(flavor = "multi_thread")]
async fn half_of_the_checkouts_is_made_whole() {
    let l = Two::new(json!({"dev": [both(), both()]})).await;
    let id = l.begin(json!({})).await.unwrap();
    l.0.asked(id, "approval").await;
    let at = PathBuf::from(l.run(id)["worktree"].as_str().unwrap());
    git::remove_worktree(&l.library(), &at.parent().unwrap().join("common"));
    l.core.db.exec("UPDATE runs SET worktree = NULL, base_sha = NULL WHERE id = ?1", [id]).unwrap();
    l.core.restart(id, "dev", "", Redo::Start).await.unwrap();
    l.0.asked(id, "approval").await;
    assert!(at.join("../common/src/lib.txt").exists());
    assert_eq!(l.run(id)["base_sha"].as_str().unwrap().lines().count(), 2);
}

/// Nobody can say that a step went through in all of them, so it is tried again. That does nothing twice.
#[tokio::test(flavor = "multi_thread")]
async fn a_step_that_was_cut_off_is_only_tried_again() {
    let l = Two::new(json!({"dev": [both()]})).await;
    l.file("broken", "run:pr repo\n");
    let id = l.begin(json!({})).await.unwrap();
    let w = l.0.asked(id, "failed").await["id"].as_i64().unwrap();
    l.core.db.exec("UPDATE waits SET kind = 'unclear' WHERE id = ?1", [w]).unwrap();
    let why = l.core.decide(w, &json!({"action": "skip"})).await.unwrap_err().to_string();
    assert!(why.contains("try it again"), "{why}");
    l.core.decide(w, &json!({"action": "retry"})).await.unwrap();
    l.0.asked(id, "approval").await;
    assert_eq!(l.asked().iter().filter(|c| *c == "pr common").count(), 1);
}

/// Somebody has chosen another folder for the checkouts, because the old one is gone.
#[tokio::test(flavor = "multi_thread")]
async fn checkouts_that_are_gone_are_made_where_new_ones_are() {
    let l = Two::new(json!({"dev": [both(), both()]})).await;
    let id = l.begin(json!({})).await.unwrap();
    l.0.asked(id, "approval").await;
    let old = PathBuf::from(l.run(id)["worktree"].as_str().unwrap());
    let place = l.dir.path().join("work");
    let settings = json!({"settings": {"name": "T", "trees": place}});
    l.core.call("settings.save", settings).await.unwrap();
    // Where one is left, the other one is made beside it.
    git::remove_worktree(&l.library(), &old.parent().unwrap().join("common"));
    l.core.restart(id, "dev", "", Redo::OnTop).await.unwrap();
    l.0.asked(id, "approval").await;
    assert_eq!(l.run(id)["worktree"], json!(old));
    for (repo, name) in [(l.library(), "common"), (l.repo(), "repo")] {
        git::remove_worktree(&repo, &old.parent().unwrap().join(name));
    }
    l.core.restart(id, "dev", "", Redo::OnTop).await.unwrap();
    l.0.asked(id, "approval").await;
    assert_eq!(l.run(id)["worktree"], json!(place.join(format!("{id}-repos/repo"))));
    assert!(place.join(format!("{id}-repos/common/src/lib.txt")).exists());
}

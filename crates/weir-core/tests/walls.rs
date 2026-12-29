//! What somebody decides about a run and its surroundings: where it works, and which secret a command gets.

mod common;
use common::*;
use serde_json::json;

const PIPELINE: &str = "\
version: 1
name: p
repository: shop
triggers: [{ use: core/manual }]
steps:
  - id: test
    use: core/command
    with:
      run: \"echo \\\"password $REGISTRY_PASSWORD\\\"; test ${#REGISTRY_PASSWORD} = 15\"
      env: { STAGE: test }
      secrets: { REGISTRY_PASSWORD: registry }
";

#[tokio::test(flavor = "multi_thread")]
async fn a_command_gets_its_secret_and_nobody_sees_it() {
    let lab = Lab::new(PIPELINE, json!({})).await;
    let core = &lab.core;
    // Where it goes is shown, and has to be agreed to.
    let seen = core.call("pipelines.get", json!({"id": "p"})).await.unwrap()["reach"].clone();
    let way = seen.as_array().unwrap().iter().find(|w| w["kind"] == "secret").unwrap();
    assert!(way["text"] == "registry" && way["to"].as_str().unwrap().contains("REGISTRY_PASSWORD"), "{way:#}");
    assert!(core.call("pipelines.deploy", json!({"id": "p"})).await.is_err());
    core.call("pipelines.deploy", json!({"id": "p", "agreed": seen})).await.unwrap();

    let lacks = || core.call("secrets.missing", json!({"id": "p"}));
    assert_eq!(lacks().await.unwrap(), json!(["registry"]));
    let go = || core.call("runs.start", json!({"pipeline": "p", "request": "x"}));
    let id = go().await.unwrap()["run"].as_i64().unwrap();
    let asked = lab.asked(id, "failed").await;
    assert!(asked["payload"]["message"].as_str().unwrap().contains("`registry` is not saved"), "{asked:#}");

    core.call("secrets.set", json!({"name": "registry", "value": "of-the-registry"})).await.unwrap();
    assert_eq!(lacks().await.unwrap(), json!([]));
    let id = go().await.unwrap()["run"].as_i64().unwrap();
    lab.until(id, "done").await;
    let step = core.db.row("SELECT output FROM step_runs WHERE run_id = ?1", [id]).unwrap().unwrap();
    assert_eq!(step["output"]["text"], "password •••");
    // The lines of the log are written a moment after the step.
    let lines = || core.db.rows("SELECT line FROM logs WHERE run_id = ?1", [id]).unwrap();
    for _ in 0..1500 {
        if lines().iter().any(|l| l["line"].as_str().unwrap().starts_with("password")) {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(20)).await
    }
    let log = lines();
    assert!(!json!(log).to_string().contains("of-the-registry") && !log.is_empty(), "{log:#?}");
}

#[tokio::test]
async fn a_command_cannot_ask_for_any_secret_or_variable() {
    let lab = Lab::new(PIPELINE, json!({})).await;
    for (with, why) in [
        ("secrets: { PATH: registry }", "set by Weir itself"),
        ("secrets: { DYLD_INSERT_LIBRARIES: registry }", "set by Weir itself"),
        ("secrets: { \"A B\": registry }", "no name for a variable"),
        ("secrets: { STAGE: registry }", "in `with.env` and in `with.secrets`"),
        ("secrets: { K: connection/main }", "key of a model connection"),
        ("secrets: { K: gitlab/GITLAB_TOKEN }", "belongs to the extension"),
        ("secrets: [registry]", "on each line"),
    ] {
        let text = PIPELINE.replace("secrets: { REGISTRY_PASSWORD: registry }", with);
        let found = lab.core.call("pipelines.check", json!({"text": text})).await.unwrap();
        assert!(found["issues"].to_string().contains(why), "{with}: {found:#}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn runs_work_in_the_folder_that_somebody_has_chosen() {
    let text = PIPELINE
        .replace("echo \\\"password $REGISTRY_PASSWORD\\\"; test ${#REGISTRY_PASSWORD} = 15", "pwd")
        .replace("      secrets: { REGISTRY_PASSWORD: registry }\n", "");
    let lab = Lab::new(&text, json!({})).await;
    let core = &lab.core;
    let work = lab.dir.path().join("work");
    let save = |trees: String| core.call("settings.save", json!({"settings": {"name": "T", "trees": trees}}));
    let own = |p: &std::path::Path| p.to_string_lossy().into_owned();
    for (bad, why) in [
        ("work".to_string(), "the whole path"),
        (own(&lab.repo()), "is in a Git repository"),
        (own(&core.ws.home), "for the checkouts alone"),
        ("~/".into(), "for the checkouts alone"),
        ("/".into(), "for the checkouts alone"),
        ("/usr".into(), "for the checkouts alone"),
    ] {
        let said = save(bad.clone()).await.unwrap_err().to_string();
        assert!(said.contains(why), "{bad}: {said}");
    }
    save(own(&work)).await.unwrap();
    core.call("pipelines.deploy", json!({"id": "p"})).await.unwrap();
    let r = core.call("runs.start", json!({"pipeline": "p", "request": "x"})).await.unwrap();
    let run = lab.until(r["run"].as_i64().unwrap(), "done").await;
    let at = run["worktree"].as_str().unwrap();
    assert_eq!(at, own(&work.join("1")));
    let step = core.db.row("SELECT output FROM step_runs WHERE run_id = 1", []).unwrap().unwrap();
    assert!(step["output"]["text"].as_str().unwrap().ends_with("work/1"), "{step:#}");

    // A line in the file that nobody has checked. Around the settings of Weir there can be no checkouts.
    let file = core.ws.home.join("weir.yml");
    let mut own_words = std::fs::read_to_string(&file).unwrap();
    own_words = own_words.lines().filter(|l| !l.starts_with("trees:")).map(|l| format!("{l}\n")).collect();
    std::fs::write(&file, format!("{own_words}trees: {}\n", core.ws.home.parent().unwrap().display())).unwrap();
    let r = core.call("runs.start", json!({"pipeline": "p", "request": "x"})).await.unwrap();
    let run = lab.until(r["run"].as_i64().unwrap(), "done").await;
    assert_eq!(run["worktree"], own(&core.data.join("trees/2")));
}

#[tokio::test]
async fn a_repository_cannot_open_sign_ins() {
    let lab = Lab::new(PIPELINE, json!({})).await;
    let core = &lab.core;
    let mut r = core.call("repositories.get", json!({"id": "shop"})).await.unwrap()["repository"].clone();
    for (list, path, may) in [
        ("readable", "~/.ssh", false),
        ("readable", "~/.config/gh/hosts.yml", false),
        ("writable", "~/.aws", false),
        ("readable", "~/.npmrc", true),
    ] {
        r[list] = json!([path]);
        let said = core.call("repositories.save", json!({"id": "shop", "repository": r})).await;
        assert_eq!(said.is_ok(), may, "{path}");
        if let Err(e) = said {
            assert!(e.to_string().contains("stays closed"), "{e}");
        }
        r[list] = json!([]);
    }
}

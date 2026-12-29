//! Pipelines that say `host/pr@1`: the repository decides which extension does the work.

mod common;
use common::*;
use serde_json::{Value, json};
use weir_core::git;

/// An extension for a host that says who it is instead of opening anything.
fn host(home: &std::path::Path, name: &str, more: &str) {
    let steps = include_str!("../src/host.yml").split_once("\nsteps:").unwrap().1;
    let dir = home.join(format!("extensions/{name}/2.0.0"));
    write(
        dir.join("extension.yml"),
        &format!(
            "api: 1\nname: {name}\nversion: 2.0.0\nrun: [sh, main.sh]\nprovides: [host]\n{more}\nsteps:{steps}\n\
             permissions:\n  secrets: [TOKEN]\n"
        ),
    );
    let answer = r#"{"id":1,"result":{"output":{"number":7,"url":"https://NAME/7","asked":%s}}}"#;
    let answer = answer.replace("NAME", name);
    write(dir.join("main.sh"), &format!("read -r call\nprintf '{answer}\\n' \"$call\"\n"));
}
const PIPELINE: &str = "\
version: 1
name: p
repository: any
triggers: [{ use: core/manual }]
steps:
  - { id: pr, use: host/pr@1, when: \"${{ repository.host }}\" }
";
const URL: &str = "settings: { url: { type: string, default: \"https://gitlab.com\" }, team: { type: string } }";

async fn lab() -> Lab {
    Lab::with(PIPELINE, json!({}), |home| {
        host(home, "github", "");
        host(home, "gitlab", URL);
    })
    .await
}
async fn begin(lab: &Lab) -> Value {
    let r = lab.core.call("runs.start", json!({"pipeline": "p", "repository": "shop", "request": "go"})).await;
    lab.until(r.unwrap()["run"].as_i64().unwrap(), "done").await
}
/// The one step of a run.
fn step(lab: &Lab, run: &Value) -> Value {
    lab.core.db.row("SELECT * FROM step_runs WHERE run_id = ?1", [run["id"].as_i64()]).unwrap().unwrap()
}
fn origin(lab: &Lab, url: &str) {
    let _ = git::git(&lab.repo(), &["remote", "remove", "origin"]);
    git::git(&lab.repo(), &["remote", "add", "origin", url]).unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn one_pipeline_works_with_every_host() {
    let lab = lab().await;
    let core = &lab.core;
    let agreed = core.call("pipelines.get", json!({"id": "p"})).await.unwrap();
    let ways: Vec<String> =
        agreed["reach"].as_array().unwrap().iter().map(|w| format!("{} {}", w["text"], w["to"])).collect();
    // It can be any of them, so each is shown with where its token goes.
    for way in ["\"github/TOKEN\" \"github\"", "\"gitlab/TOKEN\" \"gitlab, gitlab.com\""] {
        assert!(ways.iter().any(|w| w == way), "{way} is not in {ways:#?}");
    }
    core.call("pipelines.deploy", json!({"id": "p"})).await.unwrap();

    // Without a host the step is left out.
    let run = begin(&lab).await;
    assert_eq!(step(&lab, &run)["status"], "skipped");

    core.call("secrets.set", json!({"name": "gitlab/TOKEN", "value": "of-gitlab"})).await.unwrap();
    core.call("secrets.set", json!({"name": "github/TOKEN", "value": "of-github"})).await.unwrap();
    let own = json!({"name": "gitlab", "values": {"url": "https://code.example.com", "team": "shop"}});
    core.call("extensions.settings", own).await.unwrap();
    for (at, want) in [
        ("git@github.com:acme/shop.git", "https://github/7"),
        ("git@code.example.com:acme/shop.git", "https://gitlab/7"),
    ] {
        origin(&lab, at);
        let run = begin(&lab).await;
        assert_eq!(run["snapshot"]["pipeline"]["steps"][0]["use"], format!("{}/pr@2", &want[8..14]));
        let step = step(&lab, &run);
        assert_eq!(step["output"]["url"], want, "{step:#}");
        let asked = &step["output"]["asked"]["params"];
        assert_eq!(asked["secrets"]["TOKEN"], "•••", "it gets its own token, and nobody sees it");
        if want.contains("gitlab") {
            assert_eq!(asked["settings"], json!({"url": "https://code.example.com", "team": "shop"}));
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_repository_can_name_its_host_or_say_that_it_has_none() {
    let lab = lab().await;
    lab.core.call("pipelines.deploy", json!({"id": "p"})).await.unwrap();
    origin(&lab, "git@github.com:acme/shop.git");
    let mut shop = lab.core.call("repositories.get", json!({"id": "shop"})).await.unwrap();
    assert_eq!(shop["hosts"]["found"], "github");
    assert_eq!(shop["hosts"]["project"], "acme/shop");
    for (choice, want) in [("gitlab", json!("done")), ("none", json!("skipped"))] {
        shop["repository"]["host"] = choice.into();
        let save = json!({"id": "shop", "repository": shop["repository"]});
        lab.core.call("repositories.save", save).await.unwrap();
        let run = begin(&lab).await;
        let step = step(&lab, &run);
        assert_eq!(step["status"], want, "{step:#}");
    }
    // Without a `when` nobody would leave it out, so it is said before anything runs.
    let alone = PIPELINE.replace("any", "shop").replace(", when: \"${{ repository.host }}\"", "");
    let found = lab.core.call("pipelines.check", json!({"text": alone})).await.unwrap();
    assert!(found.to_string().contains("no code host"), "{found:#}");
    // One that names a host still works, and is told that it need not.
    let named = PIPELINE.replace("any", "shop").replace("host/pr@1", "github/pr@2");
    let found = lab.core.call("pipelines.check", json!({"text": named})).await.unwrap();
    let said = found["issues"].as_array().unwrap();
    assert_eq!(said.len(), 1, "{found:#}");
    assert!(said[0]["error"] == false && said[0]["message"].as_str().unwrap().contains("`host/pr@1`"), "{found:#}");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_host_that_came_after_the_deployment_asks_for_a_new_one() {
    let lab = lab().await;
    lab.core.call("pipelines.deploy", json!({"id": "p"})).await.unwrap();
    host(&lab.core.ws.home, "codeberg", "");
    origin(&lab, "https://codeberg.org/acme/shop");
    let go = json!({"pipeline": "p", "repository": "shop", "request": "go"});
    let why = lab.core.call("runs.start", go.clone()).await.unwrap_err().to_string();
    assert!(why.contains("Deploy it again"), "{why}");
    // Its token goes to one more place now, and that is something to look at.
    assert!(lab.core.call("pipelines.deploy", json!({"id": "p"})).await.is_err());
    let agreed = json!([{"text": "codeberg/TOKEN", "to": "codeberg"}]);
    lab.core.call("pipelines.deploy", json!({"id": "p", "agreed": agreed})).await.unwrap();
    lab.core.call("runs.start", go).await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn an_address_that_can_be_read_along_needs_a_yes() {
    let lab = lab().await;
    let set = |url: &str, plain: bool| {
        lab.core.call("extensions.settings", json!({"name": "gitlab", "values": {"url": url}, "plain": plain}))
    };
    let why = set("http://git.example.com", false).await.unwrap_err().to_string();
    assert!(why.contains("can be read on the way"), "{why}");
    assert!(set("git.example.com", true).await.is_err());
    set("http://git.example.com", true).await.unwrap();
    // The file can come from somebody else, and then nobody here has said yes.
    lab.core.call("secrets.set", json!({"name": "gitlab/TOKEN", "value": "of-gitlab"})).await.unwrap();
    lab.core.call("pipelines.deploy", json!({"id": "p"})).await.unwrap();
    origin(&lab, "git@git.example.com:acme/shop.git");
    assert_eq!(step(&lab, &begin(&lab).await)["status"], "done");
    let file = lab.core.ws.home.join("weir.yml");
    let text = std::fs::read_to_string(&file).unwrap();
    write(file, &text.lines().filter(|l| !l.contains("plain")).collect::<Vec<_>>().join("\n"));
    let go = json!({"pipeline": "p", "repository": "shop", "request": "go"});
    let id = lab.core.call("runs.start", go).await.unwrap()["run"].as_i64().unwrap();
    let asked = lab.asked(id, "failed").await;
    assert!(asked["payload"]["message"].as_str().unwrap().contains("can be read on the way"), "{asked:#}");
    set("", false).await.unwrap();
    assert!(lab.core.ws.settings().unwrap().extensions.is_empty(), "what is as it was from the beginning is not kept");
}

#[tokio::test(flavor = "multi_thread")]
async fn the_page_of_an_extension_shows_where_it_goes_and_never_a_secret() {
    let more =
        "settings: { url: { type: string, default: \"https://gitlab.com\" }, TOKEN: { type: secret, title: Key } }";
    let lab = Lab::with(PIPELINE, json!({}), |home| {
        host(home, "gitlab", more);
        let file = home.join("extensions/gitlab/2.0.0/extension.yml");
        let text = std::fs::read_to_string(&file).unwrap();
        write(file, &text.replace("permissions:\n", "permissions:\n  network: [\"${{ settings.url }}\"]\n"));
    })
    .await;
    let values = json!({"url": "https://code.example.com", "TOKEN": "a-secret"});
    lab.core.call("extensions.settings", json!({"name": "gitlab", "values": values})).await.unwrap();
    let list = lab.core.call("extensions.list", json!({})).await.unwrap();
    let x = &list["extensions"][0];
    assert_eq!(x["permissions"]["network"], json!(["code.example.com"]));
    assert_eq!(x["values"], json!({"url": "https://code.example.com"}));
    assert_eq!(list["host"]["entries"][0]["use"], "host/pr@1");
    let file = std::fs::read_to_string(lab.core.ws.home.join("weir.yml")).unwrap();
    assert!(!file.contains("a-secret"), "{file}");
}

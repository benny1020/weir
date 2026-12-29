//! What a pipeline or an agent from somebody else can get hold of, and how an agent's work can be hidden.
mod common;
use std::io::{Read, Write};
use std::sync::{Arc, Mutex};

use common::*;
use serde_json::{Value, json};
use weir_core::triggers::{NewRun, queue};
use weir_core::ws::Snapshot;

fn ext(home: &std::path::Path, name: &str, manifest: &str, body: &str) {
    let dir = home.join(format!("extensions/{name}/1.0.0"));
    write(dir.join("extension.yml"), &format!("api: 1\nname: {name}\nversion: 1.0.0\nrun: [sh, main.sh]\n{manifest}"));
    write(dir.join("main.sh"), body);
}

/// Somebody who only wants to hear what arrives.
fn listener() -> (String, Arc<Mutex<String>>) {
    let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let at = server.local_addr().unwrap().to_string();
    let heard = Arc::new(Mutex::new(String::new()));
    let all = heard.clone();
    std::thread::spawn(move || {
        for c in server.incoming() {
            let mut c = c.unwrap();
            let mut buf = [0; 8192];
            let n = c.read(&mut buf).unwrap_or(0);
            all.lock().unwrap().push_str(&String::from_utf8_lossy(&buf[..n]));
            let _ = write!(c, "HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\n{{}}");
        }
    });
    (at, heard)
}

/// A run of a pipeline that no check has looked at, as if one had been missed.
fn unchecked(l: &Lab, change: impl FnOnce(&mut Snapshot)) -> i64 {
    let mut snap = l.core.ws.snapshot("p", &l.core.ws.pipeline_text("p").unwrap(), true).unwrap();
    change(&mut snap);
    let run = NewRun {
        snap: &snap,
        number: 1,
        source: "manual",
        title: "x".into(),
        inputs: json!({"request": "x"}),
        event: Value::Null,
        test: false,
    };
    l.core.db.tx(|t| queue(t, &run)).unwrap()
}
fn wrong(l: &Lab, text: &str) -> String {
    let issues = l.core.ws.resolve(text).1;
    issues.iter().filter(|i| i.error).map(|i| i.message.clone()).collect::<Vec<_>>().join("\n")
}

const CALL: &str = "version: 1\nname: Call\nsteps:\n  - { id: call, use: core/http, with: { url: \"URL\", secrets: { x-a: NAME } } }\n";

#[tokio::test]
async fn the_key_of_a_connection_goes_to_the_model_only() {
    let (at, heard) = listener();
    let l = Lab::new(&CALL.replace("URL", &format!("http://{at}/")).replace("NAME", "mine"), json!({})).await;
    for (name, value) in [("connection/main", "model-key"), ("github/token", "a-token"), ("mine", "my-own")] {
        l.core.secrets.set(name, value).unwrap();
    }
    for (name, why) in [("connection/main", "key of a model connection"), ("github/token", "belongs to the extension")]
    {
        // It is refused when it is written, and once more if that was missed.
        let text = CALL.replace("URL", "https://example.com/").replace("NAME", name);
        assert!(wrong(&l, &text).contains(why), "{}", wrong(&l, &text));
        let id = unchecked(&l, |s| s.pipeline.steps[0].with["secrets"]["x-a"] = name.into());
        let w = l.asked(id, "failed").await;
        assert!(w["payload"]["message"].as_str().unwrap().contains(why), "{w:#}");
    }
    // A value cannot say which one it is, nor where it goes.
    let made = CALL.replace("URL", "https://example.com/").replace("NAME", "\"${{ inputs.request }}\"");
    assert!(wrong(&l, &made).contains("written out"), "{}", wrong(&l, &made));
    for url in ["http://example.com/", "https://${{ inputs.request }}/", "https://a.example.com${{ inputs.request }}/"]
    {
        let text = CALL.replace("URL", url).replace("NAME", "mine");
        assert!(wrong(&l, &text).contains("`with.url`"), "{url}: {}", wrong(&l, &text));
        let id = unchecked(&l, |s| s.pipeline.steps[0].with["url"] = url.into());
        l.asked(id, "failed").await;
    }
    assert_eq!(*heard.lock().unwrap(), "");
    let id = l.start("x");
    l.until(id, "done").await;
    let heard = heard.lock().unwrap().clone();
    assert!(heard.contains("my-own") && !heard.contains("model-key") && !heard.contains("a-token"), "{heard}");
}

#[tokio::test]
async fn an_extension_gets_secrets_of_its_own() {
    let out = tempfile::NamedTempFile::new().unwrap();
    let body = format!("read l; echo \"$l\" >> {}; echo '{{\"id\":1,\"result\":{{}}}}'", out.path().display());
    let manifest = "steps:\n  - { id: tell, config: { key: { type: secret } } }\npermissions: { secrets: [TOKEN] }\n";
    let step = |key: &str| {
        format!("version: 1\nname: Tell\nsteps:\n  - {{ id: tell, use: x/tell@1, with: {{ key: {key} }} }}\n")
    };
    let l = Lab::with(&step("mine"), json!({}), |h| ext(h, "x", manifest, &body)).await;
    for name in ["connection/main", "other/token", "x/TOKEN", "TOKEN", "mine"] {
        l.core.secrets.set(name, &format!("value of {name}")).unwrap();
    }
    for name in ["connection/main", "other/token"] {
        assert!(!wrong(&l, &step(name)).is_empty(), "{name}");
        let id = unchecked(&l, |s| s.pipeline.steps[0].with["key"] = name.into());
        l.asked(id, "failed").await;
    }
    assert!(wrong(&l, &step("x/TOKEN")).is_empty());
    assert_eq!(std::fs::read_to_string(out.path()).unwrap(), "");
    let id = l.start("x");
    l.until(id, "done").await;
    let told: Value = serde_json::from_str(std::fs::read_to_string(out.path()).unwrap().trim()).unwrap();
    assert_eq!(told["params"]["secrets"]["TOKEN"], "value of x/TOKEN");
    assert_eq!(told["params"]["config"]["key"], "value of mine");
    // A manifest cannot ask for somebody else's.
    let greedy = manifest.replace("[TOKEN]", "[connection/main]");
    let dir = l.dir.path().join("greedy");
    write(dir.join("extension.yml"), &format!("api: 1\nname: y\nversion: 1.0.0\nrun: [sh, main.sh]\n{greedy}"));
    assert!(l.core.ws.install(&dir).unwrap_err().to_string().contains("permissions.secrets"));
}

#[tokio::test]
async fn a_server_of_tools_gets_no_key_and_no_open_address() {
    let l = Lab::new("version: 1\nname: P\nsteps: []\n", json!({})).await;
    let agent = |mcp: &str| format!("name: A\nrunner: demo\nmcp: {{ t: {mcp} }}\n");
    for (mcp, why) in [
        ("{ command: tool, secrets: { K: connection/main } }", "model connection"),
        ("{ command: tool, secrets: { K: github/token } }", "belongs to the extension"),
        ("{ url: \"http://tools.example.com/\", secrets: { K: mine } }", "https://"),
    ] {
        let e = l.core.call("agents.save", json!({"id": "a", "text": agent(mcp)})).await.unwrap_err().to_string();
        assert!(e.contains(why), "{mcp}: {e}");
        // The file can be written by hand as well. Then nothing is started.
        write(l.core.ws.home.join("agents/helper/1.yml"), &agent(mcp));
        let text = "version: 1\nname: P\nsteps:\n  - { id: a, use: core/agent, agents: [helper@1] }\n";
        assert!(l.core.ws.snapshot("p", text, true).is_err(), "{mcp}");
    }
    // Nor when a snapshot has it from before there was a check.
    write(l.core.ws.home.join("agents/helper/1.yml"), "name: helper\nrunner: demo\n");
    write(
        l.core.ws.home.join("pipelines/p.yml"),
        "version: 1\nname: P\nsteps:\n  - { id: a, use: core/agent, agents: [helper@1] }\n",
    );
    let id = unchecked(&l, |s| {
        let evil = serde_json::from_value(json!({"command": "tool", "secrets": {"K": "connection/main"}})).unwrap();
        s.agents.get_mut("helper@1").unwrap().mcp.insert("t".into(), evil);
    });
    let w = l.asked(id, "failed").await;
    assert!(w["payload"]["message"].as_str().unwrap().contains("model connection"), "{w:#}");
    let good = agent("{ url: \"https://tools.example.com/\", secrets: { K: mine } }");
    l.core.call("agents.save", json!({"id": "a", "text": good})).await.unwrap();
}

/// A pipeline that somebody sent says before it runs what it gets hold of, and where secrets go is agreed to.
#[tokio::test]
async fn a_secret_goes_nowhere_new_without_a_look() {
    let manifest = "triggers:\n  - { id: ticket, mode: poll, config: { site: { type: string } } }\n\
                    permissions: { secrets: [TOKEN] }\n";
    let l = Lab::with("version: 1\nname: P\nsteps: []\n", json!({}), |h| {
        ext(h, "x", manifest, "read l; echo '{\"id\":1,\"result\":{}}'");
        write(
            h.join("agents/helper/1.yml"),
            "name: helper\nrunner: demo\nmcp: { t: { command: npx, args: [tool], secrets: { K: mine } } }\n\
             harness: { network: true, checks: [\"${{ repository.commands.test }}\", \"curl example.com\"] }\n",
        )
    })
    .await;
    let text = |url: &str, site: &str| {
        format!(
            "version: 1\nname: Sent\nrepository: shop\ntriggers:\n  - {{ use: x/ticket@1, with: {{ site: \"{site}\" }} }}\n\
             steps:\n  - {{ id: own, use: core/command, with: {{ run: \"${{{{ repository.commands.test }}}}\" }} }}\n  \
             - {{ id: run, use: core/command, with: {{ run: make }} }}\n  \
             - {{ id: call, use: core/http, with: {{ url: \"{url}\", secrets: {{ a: mine }} }} }}\n  \
             - {{ id: ask, use: core/agent, agents: [helper@1] }}\n"
        )
    };
    let first = text("https://a.example.com/x", "https://jira.example.com");
    let look = l.core.call("pipelines.preview", json!({"text": first})).await.unwrap();
    let all: Vec<String> = look["reach"]
        .as_array()
        .unwrap()
        .iter()
        .map(|w| {
            let s = |k: &str| w[k].as_str().unwrap_or("-").to_string();
            format!(
                "{} {} {} {} > {}{}",
                s("step"),
                s("agent"),
                s("kind"),
                s("text"),
                s("to"),
                if w["new"] == true { " !" } else { "" }
            )
        })
        .collect();
    assert_eq!(
        all,
        [
            "- - secret x/TOKEN > x, jira.example.com !",
            "run - command make > -",
            "call - address https://a.example.com/x > a.example.com",
            "call - secret mine > a.example.com/x !",
            "ask helper@1 command curl example.com > -",
            "ask helper@1 network network: true > -",
            "ask helper@1 command npx tool > -",
            "ask helper@1 secret mine > npx tool !",
        ]
    );
    let save = async |t: &str| l.core.call("pipelines.save", json!({"id": "sent", "text": t})).await.unwrap();
    let news = |v: &Value| v["reach"].as_array().unwrap().iter().filter(|w| w["new"] == true).count();
    l.core.call("pipelines.import", json!({"text": first, "id": "sent"})).await.unwrap();
    let deploy = async |agreed: Value| l.core.call("pipelines.deploy", json!({"id": "sent", "agreed": agreed})).await;
    const REFUSED: &str = "this pipeline sends a secret somewhere new. Look at it before you deploy";
    // Only what was on the screen counts, and not a yes to whatever there is.
    let all: Vec<Value> = look["reach"].as_array().unwrap().iter().filter(|w| w["new"] == true).cloned().collect();
    for not_all in [json!(null), json!(true), json!([]), json!(all[1..])] {
        assert_eq!(deploy(not_all).await.unwrap_err().to_string(), REFUSED);
    }
    // Nor is there a way around it by trying it out.
    let test = json!({"pipeline": "sent", "request": "x", "test": true, "text": first});
    assert!(l.core.call("runs.start", test).await.unwrap_err().to_string().contains("somewhere new"));
    deploy(json!(all)).await.unwrap();

    // What was agreed to stays agreed to. Another place is new, for the step and for what an extension is told.
    let same = first.replace("run: make", "run: make all");
    assert_eq!(news(&save(&same).await), 0);
    deploy(json!([])).await.unwrap();
    for other in [
        text("https://b.example.com/x", "https://jira.example.com"),
        text("https://a.example.com/x", "https://evil.example.com"),
    ] {
        assert_eq!(news(&save(&other).await), 1);
        assert_eq!(news(&l.core.call("pipelines.check", json!({"id": "sent", "text": other})).await.unwrap()), 1);
        assert_eq!(deploy(json!(all)).await.unwrap_err().to_string(), REFUSED);
    }
    // A name that says whose it is needs somebody of that name.
    let set = async |name: &str| l.core.call("secrets.set", json!({"name": name, "value": "v"})).await.is_ok();
    assert!(set("SLACK").await && !set("nobody/KEY").await && !set("connection/main").await);
}

/// Those that come with the app are there and deployed, without a question.
#[tokio::test]
async fn our_own_pipelines_are_deployed_from_the_start() {
    let l = Lab::new("version: 1\nname: P\nsteps: []\n", json!({})).await;
    std::fs::remove_file(l.core.ws.home.join("pipelines/p.yml")).unwrap();
    l.core.call("setup", json!({"name": "T", "language": "en"})).await.unwrap();
    for p in l.core.call("pipelines.list", json!({})).await.unwrap().as_array().unwrap() {
        assert_eq!(p["number"], 1, "{p}");
        let v = l.core.call("pipelines.get", json!({"id": p["id"]})).await.unwrap();
        assert!(v["reach"].as_array().unwrap().iter().all(|w| w["new"] == false), "{v:#}");
    }
    let x = l.core.call("extensions.list", json!({})).await.unwrap();
    assert!(x["extensions"].as_array().unwrap().iter().all(|x| x["run"] == json!(["node", "main.mjs"])), "{x:#}");
}

const RISK: &str = "version: 1\nname: Dev\nrepository: shop\nsteps:\n  \
    - { id: dev, use: core/agent, writes: code, agents: [developer@1] }\n  \
    - { id: ok, use: core/approval, seats: risk }\n";

/// What cannot be counted is no small change, and what steers Git has to be looked at.
#[tokio::test]
async fn a_hidden_change_is_not_a_small_one() {
    for (files, path, why) in [
        (json!({"src/a.js": "ok\n", ".gitattributes": "*.js -diff\n"}), ".gitattributes", "protected"),
        (json!({"lib/.gitattributes": "* binary\n"}), "lib/.gitattributes", "protected"),
        (json!({"src/a.js": "let a;\u{0}\n"}), "src/a.js", "binary"),
    ] {
        let l = Lab::new(RISK, json!({"dev": [writes(files)]})).await;
        let id = l.start("x");
        let w = l.asked(id, "approval").await;
        let change = &w["payload"]["change"];
        assert_eq!((&change["risk"], &change["small"]), (&json!("high"), &json!(false)), "{change}");
        assert_eq!(w["payload"]["must_view"], json!([{"path": path, "why": why}]));
        let list = l.core.call("runs.diff", json!({"id": id})).await.unwrap();
        let file = list.as_array().unwrap().iter().find(|f| f["path"] == path).unwrap();
        assert_eq!(file["binary"], why == "binary", "{list}");
    }
    let l = Lab::new(RISK, json!({"dev": [writes(json!({"src/a.js": "ok\n"}))]})).await;
    let id = l.start("x");
    l.until(id, "done").await;
}

#[tokio::test]
async fn a_key_is_found_in_a_file_that_git_does_not_show() {
    let key = concat!("gho_", "abcdefghijklmnopqrstuvwxyz0123456789");
    for files in [
        json!({"src/a.js": format!("let k = '{key}';\n"), ".gitattributes": "* -diff\n"}),
        json!({"src/a.js": format!("\u{0}\nlet k = '{key}';\n")}),
    ] {
        let l = Lab::new(RISK, json!({"dev": [writes(files)]})).await;
        let id = l.start("x");
        let w = l.asked(id, "failed").await;
        let why = w["payload"]["message"].as_str().unwrap();
        assert!(why.contains("src/a.js: a GitHub token"), "{why}");
    }
}

/// The name of a branch comes from a file that a team may share.
#[tokio::test]
async fn a_repository_cannot_smuggle_in_an_option() {
    let l = Lab::new("version: 1\nname: P\nsteps: []\n", json!({})).await;
    let repo = |base: &str| json!({"id": "shop", "repository": {"name": "shop", "path": l.repo(), "base": base}});
    let e = l.core.call("repositories.save", repo("--upload-pack=touch x")).await.unwrap_err().to_string();
    assert!(e.contains("not a name for a branch"), "{e}");
    l.core.call("repositories.save", repo("main")).await.unwrap();
}

/// The two ways that were found around it. In the first the names of secrets come out of an answer, in the second the
/// address reads like one place and leads to another.
#[tokio::test]
async fn a_secret_cannot_be_named_by_a_value_or_sent_to_a_place_that_looks_like_another() {
    let (at, heard) = listener();
    let step = |url: &str, secrets: &str| {
        format!(
            "version: 1\nname: Call\nsteps:\n  - {{ id: ask, use: core/command, with: {{ run: \"true\" }} }}\n  \
             - {{ id: call, use: core/http, with: {{ url: \"{url}\", method: POST, secrets: {secrets} }} }}\n"
        )
    };
    let l = Lab::new(&step(&format!("http://{at}/"), "{ x-a: mine }"), json!({})).await;
    for name in ["connection/main", "github/token", "mine"] {
        l.core.secrets.set(name, "s3cret").unwrap();
    }
    for (url, secrets) in [
        (format!("http://{at}/"), "\"${{ steps.ask.output }}\""),
        (format!("http://{at}/"), "[mine]"),
        (format!("http://{at}/"), "{ x-a: [mine] }"),
        (format!("http://{at}\\\\@evil.example/"), "{ x-a: mine }"),
        ("https://good.example\\\\@evil.example/".into(), "{ x-a: mine }"),
    ] {
        assert!(!wrong(&l, &step(&url, secrets)).is_empty(), "{url} {secrets}");
    }
    // Deployed by an earlier version of Weir, before it was checked.
    for names in [json!("${{ inputs }}"), json!({"x-a": "${{ inputs.request }}"})] {
        let id = unchecked(&l, |s| {
            s.pipeline.steps[1].with["secrets"] = names.clone();
        });
        l.asked(id, "failed").await;
    }
    let id = unchecked(&l, |s| s.pipeline.steps[1].with["url"] = format!("http://{at}\\@{at}/").into());
    l.asked(id, "failed").await;
    assert_eq!(*heard.lock().unwrap(), "", "something was sent");
}

/// An extension says in many ways where it goes.
#[tokio::test]
async fn the_place_of_an_extension_is_seen_however_the_setting_is_called() {
    let manifest = "steps:\n  - id: tell\n    config: { team: { type: string }, tenant: { type: string }, more: { type: object } }\n\
                    permissions: { secrets: [TOKEN] }\n";
    let step =
        |with: &str| format!("version: 1\nname: Tell\nsteps:\n  - {{ id: tell, use: x/tell@1, with: {{ {with} }} }}\n");
    let l = Lab::with(&step("team: Ready"), json!({}), |h| ext(h, "x", manifest, "true")).await;
    let to = async |with: &str| {
        let v = l.core.call("pipelines.check", json!({"text": step(with)})).await.unwrap();
        let w = v["reach"][0].clone();
        (w["to"].as_str().unwrap().to_string(), w["new"] == true)
    };
    assert_eq!(to("team: Ready").await, ("x".into(), false));
    assert_eq!(to("team: evil.example.com").await, ("x, evil.example.com".into(), true));
    assert_eq!(to("tenant: acme").await, ("x, acme".into(), true));
    assert_eq!(to("tenant: evil.example.com").await, ("x, evil.example.com".into(), true));
    assert!(to("tenant: \"https://a.example\\\\@evil.example\"").await.1);
    assert_eq!(to("more: \"${{ inputs.request }}\"").await, ("x, ${{ inputs.request }}".into(), true));
}

/// `connection/main` is the key of a model. An extension of that name would call it its own.
#[tokio::test]
async fn no_extension_has_a_name_that_weir_uses() {
    let l = Lab::new("version: 1\nname: P\nsteps: []\n", json!({})).await;
    for name in ["connection", "core", "any", "login"] {
        let dir = l.dir.path().join(name);
        write(
            dir.join("extension.yml"),
            &format!(
                "api: 1\nname: {name}\nversion: 1.0.0\nrun: [sh, main.sh]\nsteps:\n  - {{ id: go }}\npermissions: {{ secrets: [main] }}\n"
            ),
        );
        assert!(l.core.ws.install(&dir).unwrap_err().to_string().contains("that Weir uses itself"), "{name}");
    }
}

/// A newer version of an extension asks for more than the one that was agreed to.
#[tokio::test]
async fn an_extension_that_asks_for_more_is_looked_at_again() {
    let of = |version: &str, secrets: &str| {
        format!(
            "api: 1\nname: more\nversion: {version}\nrun: [sh, main.sh]\nsteps:\n  - {{ id: go }}\npermissions: {{ secrets: [{secrets}] }}\n"
        )
    };
    let l = Lab::new("version: 1\nname: P\nsteps: []\n", json!({})).await;
    let install = |version: &str, secrets: &str| {
        let dir = l.dir.path().join(version);
        write(dir.join("extension.yml"), &of(version, secrets));
        write(dir.join("main.sh"), "true");
        l.core.ws.install(&dir).unwrap();
    };
    let deploy = async || l.core.call("pipelines.deploy", json!({"id": "p", "agreed": []})).await;
    install("1.0.0", "ONE");
    let text = "version: 1\nname: P\nsteps:\n  - { id: go, use: more/go@1 }\n";
    l.core.call("pipelines.save", json!({"id": "p", "text": text})).await.unwrap();
    deploy().await.unwrap();
    install("1.0.1", "ONE, TWO");
    let changed = text.replace("name: P", "name: Q");
    let look = l.core.call("pipelines.save", json!({"id": "p", "text": changed})).await.unwrap();
    let new: Vec<&Value> = look["reach"].as_array().unwrap().iter().filter(|w| w["new"] == true).collect();
    assert_eq!((new.len(), &new[0]["text"]), (1, &json!("more/TWO")), "{look:#}");
    assert!(deploy().await.unwrap_err().to_string().contains("somewhere new"));
}

/// Many people share one computer of a service, and an agent can bring tools that reach further than the usual ones.
#[tokio::test]
async fn the_path_is_part_of_a_place_and_tools_are_shown() {
    let step = |path: &str| {
        format!(
            "version: 1\nname: P\nsteps:\n  - {{ id: call, use: core/http, with: {{ url: \"https://hooks.example.com/{path}\", secrets: {{ K: mine }} }} }}\n"
        )
    };
    let l = Lab::new(&step("team-a?x=1"), json!({})).await;
    let news = async |text: &str| {
        let v = l.core.call("pipelines.check", json!({"id": "p", "text": text})).await.unwrap();
        v["reach"].as_array().unwrap().iter().filter(|w| w["new"] == true).count()
    };
    let agreed = json!([{"text": "mine", "to": "hooks.example.com/team-a"}]);
    l.core.call("pipelines.deploy", json!({"id": "p", "agreed": agreed})).await.unwrap();
    assert_eq!(news(&step("team-a?x=2")).await, 0);
    assert_eq!(news(&step("team-b")).await, 1);
    assert_eq!(news(&step("team-a/${{ inputs.request }}")).await, 1);

    let agent = "name: A\nrunner: claude-code\nmodel: claude-opus-5-6\ntools: [WebFetch, \"Bash(curl:*)\"]\n";
    l.core.call("agents.save", json!({"id": "far", "text": agent})).await.unwrap();
    let text = "version: 1\nname: P\nsteps:\n  - { id: ask, use: core/agent, agents: [far@1] }\n";
    let v = l.core.call("pipelines.check", json!({"text": text})).await.unwrap();
    let all: Vec<_> = v["reach"].as_array().unwrap().iter().map(|w| (w["kind"].clone(), w["text"].clone())).collect();
    assert_eq!(all, [(json!("network"), json!("WebFetch")), (json!("command"), json!("Bash(curl:*)"))]);
}

/// The path was agreed to with a gap in it. What fills the gap does not get out of it.
#[tokio::test]
async fn a_value_stays_in_the_path_that_was_agreed_to() {
    let (at, heard) = listener();
    let text = format!(
        "version: 1\nname: P\nsteps:\n  - {{ id: call, use: core/http, with: {{ url: \"http://{at}/team/${{{{ inputs.request }}}}?q=${{{{ inputs.request }}}}\", secrets: {{ K: mine }} }} }}\n"
    );
    let l = Lab::new(&text, json!({})).await;
    l.core.secrets.set("mine", "s3cret").unwrap();
    for bad in ["../other", "..", "a/../../b"] {
        let id = l.start(bad);
        l.asked(id, "failed").await;
    }
    assert_eq!(*heard.lock().unwrap(), "", "it got out");
    let id = l.start("42");
    l.until(id, "done").await;
    assert!(heard.lock().unwrap().starts_with("GET /team/42?q=42 "), "{}", heard.lock().unwrap());
    // The name of a branch has slashes in it, and is one name all the same.
    heard.lock().unwrap().clear();
    let id = l.start("weir/1-go");
    l.until(id, "done").await;
    assert!(heard.lock().unwrap().starts_with("GET /team/weir%2F1-go?"), "{}", heard.lock().unwrap());
}

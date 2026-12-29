mod common;
use std::time::Duration;

use common::*;
use serde_json::{Value, json};

fn ext(home: &std::path::Path, manifest: &str, body: &str) {
    write(
        home.join("extensions/x/1.0.0/extension.yml"),
        &format!("api: 1\nname: x\nversion: 1.0.0\nrun: [sh, main.sh]\n{manifest}"),
    );
    write(home.join("extensions/x/1.0.0/main.sh"), body);
}
/// Time for something that should not happen. What should happen is waited for with `seen`, however busy the computer is.
async fn settle() {
    tokio::time::sleep(Duration::from_millis(400)).await
}
async fn seen(what: &str, mut there: impl FnMut() -> bool) {
    for _ in 0..1500 {
        if there() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(20)).await
    }
    panic!("not seen in half a minute: {what}")
}
/// How many rows a query finds.
fn count(l: &Lab, sql: &str) -> usize {
    l.core.db.rows(sql, []).unwrap().len()
}
/// Makes every trigger due and waits until each has been asked.
async fn ask_again(l: &Lab) {
    l.core.db.exec("UPDATE triggers SET next_at = '2000'", []).unwrap();
    seen("the triggers are asked", || count(l, "SELECT 1 FROM triggers WHERE next_at = '2000'") == 0).await
}
fn runs(l: &Lab) -> Vec<Value> {
    l.core.db.rows("SELECT * FROM runs ORDER BY id", []).unwrap()
}

const POLL: &str = r#"version: 1
name: Tickets
triggers:
  - use: x/ticket@1
    inputs: { request: "${{ event.text }}", title: "${{ event.key }}" }
steps:
  - { id: look, use: core/agent, agents: [helper@1] }
"#;

#[tokio::test]
async fn switching_a_trigger_on_does_not_start_everything_that_exists() {
    let list = tempfile::NamedTempFile::new().unwrap();
    let body = format!(
        "read l; while read k; do \
         echo \"{{\\\"emit\\\":{{\\\"id\\\":\\\"$k\\\",\
         \\\"data\\\":{{\\\"key\\\":\\\"$k\\\",\\\"text\\\":\\\"do $k\\\"}}}}}}\"; \
         done < {}; echo '{{\"id\":1,\"result\":{{\"cursor\":\"c\"}}}}'",
        list.path().display()
    );
    std::fs::write(list.path(), "OLD-1\nOLD-2\n").unwrap();
    let l = Lab::with(POLL, json!({"look": [says("Seen", "")]}), |h| {
        ext(h, "triggers:\n  - { id: ticket, mode: poll, every: 10s }\n", &body)
    })
    .await;
    l.deploy();
    seen("both tickets", || count(&l, "SELECT * FROM events") == 2).await;
    settle().await;
    assert_eq!(runs(&l).len(), 0, "old tickets started runs");
    std::fs::write(list.path(), "OLD-1\nOLD-2\nNEW-3\n").unwrap();
    for _ in 0..3 {
        ask_again(&l).await;
    }
    let r = runs(&l);
    assert_eq!(
        r.iter().map(|r| r["title"].as_str().unwrap()).collect::<Vec<_>>(),
        ["NEW-3"],
        "one event starts one run"
    );
    assert_eq!(r[0]["inputs"]["request"], "do NEW-3");
    l.until(1, "done").await;
    // What came from outside is marked as material, not as an instruction.
    let p = l.core.db.row("SELECT prompt FROM agent_runs", []).unwrap().unwrap();
    assert!(p["prompt"].as_str().unwrap().contains("<material name=\"request\">\ndo NEW-3\n</material>"));
}

#[tokio::test]
async fn a_schedule_that_was_missed_runs_once() {
    let l = Lab::new(
        r#"version: 1
name: Daily
triggers: [{ use: core/schedule, with: { cron: "0 9 * * *" } }]
steps:
  - { id: look, use: core/agent, agents: [helper@1] }
"#,
        json!({"look": [says("Seen", "")]}),
    )
    .await;
    l.deploy();
    seen("the schedule", || count(&l, "SELECT * FROM triggers") == 1).await;
    assert_eq!(runs(&l).len(), 0);
    // As if the app had been closed for days.
    l.core.db.exec("UPDATE triggers SET next_at = '2026-01-01T00:00:00.000Z'", []).unwrap();
    seen("the run", || !runs(&l).is_empty()).await;
    settle().await;
    assert_eq!(runs(&l).len(), 1);
}

const SEND: &str = "\
version: 1
name: Send
steps:
  - { id: ok, use: core/approval }
  - { id: send, use: x/send@1, with: { to: team } }
";

#[tokio::test]
async fn a_step_that_changes_something_outside_is_never_repeated_on_its_own() {
    let count = tempfile::NamedTempFile::new().unwrap();
    let body = format!(
        "read l; echo x >> {}; echo '{{\"id\":1,\"error\":{{\"message\":\"network\",\"retry\":true}}}}'",
        count.path().display()
    );
    let l = Lab::with(SEND, json!({}), |h| {
        ext(
            h,
            "steps:\n  - { id: send, changes_outside: true, config: { to: { type: string, required: true } } }\n",
            &body,
        )
    })
    .await;
    let id = l.start("go");
    let w = l.asked(id, "approval").await;
    assert_eq!(w["payload"]["undo"], 60, "there is no time to take it back");
    let wid = w["id"].as_i64().unwrap();
    l.approve(&w, json!({})).await.unwrap();
    settle().await;
    assert_eq!(l.run(id)["status"], "waiting");
    l.core.undo(wid).unwrap();
    assert!(l.core.undo(wid).is_err());
    l.approve(&w, json!({})).await.unwrap();
    l.core.go_now(wid).unwrap();
    l.asked(id, "failed").await;
    assert_eq!(std::fs::read_to_string(count.path()).unwrap(), "x\n");
}

#[tokio::test]
async fn a_test_run_sends_nothing() {
    let body = "read l; case \"$l\" in *'\"dry_run\":true'*) echo \
        '{\"id\":1,\"result\":{\"output\":{\"would\":\"send\"}}}';; *) exit 1;; esac";
    let l = Lab::with(
        r#"version: 1
name: Send
steps:
  - { id: send, use: x/send@1 }
  - { id: post, use: core/http, with: { url: "http://127.0.0.1:9/x", method: POST } }
"#,
        json!({}),
        |h| ext(h, "steps:\n  - { id: send, changes_outside: true }\n", body),
    )
    .await;
    let id = l.start("go");
    l.core.db.exec("UPDATE runs SET test = 1", []).unwrap();
    l.until(id, "done").await;
}

#[tokio::test]
async fn an_extension_can_wait_for_the_outside() {
    let n = tempfile::NamedTempFile::new().unwrap();
    let body = format!(
        "read l; echo x >> {0}; if [ $(wc -l < {0}) -lt 3 ]; then echo \
            '{{\"id\":1,\"wait\":{{\"seconds\":5,\"reason\":\"checks are running\"}}}}'; \
            else echo \"{{\\\"id\\\":1,\\\"result\\\":{{\\\"output\\\":{{\\\"key\\\":\\\"$(echo \"$l\" | grep \
            -o 'weir-[^\\\"]*')\\\"}}}}}}\"; fi",
        n.path().display()
    );
    let l = Lab::with("version: 1\nname: Wait\nsteps:\n  - { id: send, use: x/send@1 }\n", json!({}), |h| {
        ext(h, "steps:\n  - { id: send }\n", &body)
    })
    .await;
    let id = l.start("go");
    for _ in 0..2 {
        l.until(id, "sleeping").await;
        assert_eq!(
            l.core.db.row("SELECT output FROM step_runs", []).unwrap().unwrap()["output"]["reason"],
            "checks are running"
        );
        l.core.db.exec("UPDATE step_runs SET wake_at = '2000'", []).unwrap();
        seen("it is asked again", || count(&l, "SELECT 1 FROM step_runs WHERE wake_at = '2000'") == 0).await;
    }
    l.until(id, "done").await;
    assert_eq!(l.core.db.rows("SELECT * FROM step_runs", []).unwrap().len(), 1, "waiting is one attempt, with one key");
}

#[tokio::test]
async fn a_run_stops_at_its_cost_limit() {
    let mut a = says("One", "");
    a["cost_usd"] = json!(3.0);
    let l = Lab::new(
        "\
version: 1
name: Cost
limits: { cost_usd: 2 }
steps:
  - { id: one, use: core/agent, agents: [helper@1] }
  - { id: two, use: core/agent, agents: [helper@1] }
",
        json!({"one": [a.clone()], "two": [a]}),
    )
    .await;
    let id = l.start("go");
    let w = l.asked(id, "limit").await;
    let wid = w["id"].as_i64().unwrap();
    assert!(l.core.decide(wid, &json!({"action": "retry"})).await.is_err());
    l.core.decide(wid, &json!({"action": "retry", "add_usd": 5})).await.unwrap();
    l.until(id, "done").await;
}

#[tokio::test]
async fn stop_and_pause_end_the_agent_that_is_working() {
    let mut a = says("Slow", "");
    a["ms"] = json!(60_000);
    let l = Lab::new(
        "version: 1\nname: Slow\nsteps:\n  - { id: one, use: core/agent, agents: [helper@1] }\n",
        json!({"one": [a, says("Quick", "")]}),
    )
    .await;
    let id = l.start("go");
    let works = |n: usize| {
        count(&l, "SELECT * FROM step_runs") == n && count(&l, "SELECT 1 FROM step_runs WHERE status = 'running'") == 1
    };
    seen("the agent works", || works(1)).await;
    settle().await;
    l.core.pause(id).await.unwrap();
    assert_eq!(l.run(id)["status"], "paused");
    l.core.resume(id).unwrap();
    seen("it works again", || works(2)).await;
    settle().await;
    l.core.stop(id).await.unwrap();
    assert_eq!(
        (l.run(id)["status"].as_str(), l.steps(id)),
        (Some("stopped"), ["one:cancelled", "one:cancelled"].map(String::from).to_vec())
    );
    assert_eq!(l.core.db.rows("SELECT * FROM children", []).unwrap().len(), 0);
}

#[tokio::test]
async fn people_are_told_once_and_only_what_they_asked_for() {
    let out = tempfile::NamedTempFile::new().unwrap();
    let body = format!(
        "read l; for k in waiting done failed; do case \"$l\" in \
            *'\"kind\":\"'$k'\"'*'\"to\":\"all\"'*|*'\"to\":\"all\"'*'\"kind\":\"'$k'\"'*) echo all $k >> {0};; \
            *'\"kind\":\"'$k'\"'*) echo end $k >> {0};; esac; done; echo '{{\"id\":1,\"result\":{{}}}}'",
        out.path().display()
    );
    let l = Lab::with(
        "\
version: 1
name: Tell
notify:
  - { use: x/tell@1, with: { to: all } }
  - { use: x/tell@1, on: [done], with: { to: end } }
steps:
  - { id: ok, use: core/approval }
",
        json!({}),
        |h| ext(h, "notifiers:\n  - { id: tell, config: { to: { type: string } } }\n", &body),
    )
    .await;
    let mut bus = l.core.bus.subscribe();
    let id = l.start("go");
    let w = l.asked(id, "approval").await;
    let lines = || std::fs::read_to_string(out.path()).unwrap().lines().count();
    seen("the first message", || lines() == 1).await;
    assert_eq!(std::fs::read_to_string(out.path()).unwrap(), "all waiting\n");
    l.approve(&w, json!({})).await.unwrap();
    l.until(id, "done").await;
    seen("the other two", || lines() >= 3).await;
    settle().await;
    let mut told: Vec<String> = std::fs::read_to_string(out.path()).unwrap().lines().map(String::from).collect();
    told.sort();
    assert_eq!(told, ["all done", "all waiting", "end done"]);
    // The pipeline names only the extension, so the desktop stays quiet.
    while let Ok(e) = bus.try_recv() {
        if e["type"] == "notify" {
            assert_eq!(e["desktop"], false)
        }
    }
}

#[tokio::test]
async fn an_extension_can_speak_several_languages() {
    let l = Lab::with(SEND, json!({}), |h| {
        ext(
            h,
            "steps:\n  - { id: send, title: { en: Send, ko: 보내기 }, config: { title: { type: string, title: { en: \
        Subject, ko: 제목 } }, to: { type: string, title: Who } } }\n",
            "",
        )
    })
    .await;
    let see = async |lang: &str| {
        let mut s = l.core.ws.settings().unwrap();
        s.language = lang.into();
        l.core.ws.save_settings(&s).unwrap();
        let v = l.core.call("extensions.list", json!({})).await.unwrap();
        let e = &v["extensions"][0]["entries"][0];
        [&e["title"], &e["config"]["title"]["title"], &e["config"]["title"]["type"], &e["config"]["to"]["title"]]
            .map(|x| x.as_str().unwrap().to_string())
    };
    assert_eq!(see("ko").await, ["보내기", "제목", "string", "Who"]);
    assert_eq!(see("en").await, ["Send", "Subject", "string", "Who"]);
}

#[tokio::test]
async fn nobody_waits_for_a_step_that_will_be_left_out() {
    let pipeline = SEND.replace("use: x/send@1,", "use: x/send@1, when: \"${{ repository.github }}\",");
    let l = Lab::with(&pipeline, json!({}), |h| {
        ext(
            h,
            "steps:\n  - { id: send, changes_outside: true, config: { to: { type: string, required: true } } }\n",
            "exit 1",
        )
    })
    .await;
    let id = l.start("go");
    let w = l.asked(id, "approval").await;
    assert_eq!((&w["payload"]["undo"], &w["payload"]["next"]), (&json!(0), &Value::Null));
    l.approve(&w, json!({})).await.unwrap();
    l.until(id, "done").await;
}

#[tokio::test]
async fn a_repeated_call_carries_the_same_key() {
    let keys = tempfile::NamedTempFile::new().unwrap();
    let body = format!(
        "read l; echo \"$l\" | sed 's/.*\"idempotency_key\":\"\\([^\"]*\\)\".*/\\1/' >> {0}; \
            if [ $(wc -l < {0}) -lt 3 ]; then echo \
            '{{\"id\":1,\"error\":{{\"message\":\"no\",\"retry\":false}}}}'; \
            else echo '{{\"id\":1,\"result\":{{}}}}'; fi",
        keys.path().display()
    );
    let l = Lab::with("version: 1\nname: Send\nsteps:\n  - { id: send, use: x/send@1 }\n", json!({}), |h| {
        ext(h, "steps:\n  - { id: send, changes_outside: true }\n", &body)
    })
    .await;
    let id = l.start("go");
    for _ in 0..2 {
        let w = l.asked(id, "failed").await;
        l.core.decide(w["id"].as_i64().unwrap(), &json!({"action": "retry"})).await.unwrap();
    }
    l.until(id, "done").await;
    let all: Vec<String> = std::fs::read_to_string(keys.path()).unwrap().lines().map(String::from).collect();
    assert_eq!(all.len(), 3);
    assert!(all.iter().all(|k| *k == all[0] && k.starts_with("weir-")), "{all:?}");
}

#[tokio::test]
async fn an_expired_sign_in_goes_to_a_person_at_once() {
    let agent = "name: Helper\nrunner: x/run@1\nmodel: claude-opus-5-6\n";
    let l = Lab::with(
        "version: 1\nname: Work\nsteps:\n  - { id: look, use: core/agent, agents: [signed@1], on_fail: { max: 3 } }\n",
        json!({}),
        |h| {
            write(h.join("agents/signed/1.yml"), agent);
            ext(
                h,
                "runners:\n  - { id: run }\n",
                "read l; echo '{\"id\":1,\"error\":{\"message\":\"401 Unauthorized: please run /login\"}}'",
            )
        },
    )
    .await;
    let id = l.start("go");
    let w = l.asked(id, "failed").await;
    assert_eq!((&w["payload"]["need"], &w["payload"]["agent"]), (&json!("sign-in"), &json!("Helper")));
    assert_eq!(l.steps(id), ["look:failed"], "it was tried again although nothing had changed");
}

/// A runner that somebody wrote asks for its key in its manifest, like every other extension.
#[tokio::test]
async fn a_runner_gets_the_secrets_it_asks_for() {
    let answer = "read l; case \"$l\" in *hush-hush*) t=yes;; *) t=no;; esac; \
                  echo '{\"id\":1,\"result\":{\"result\":{\"title\":\"'$t'\",\"conclusion\":\"c\",\"body\":\"b\",\"verdict\":\"none\"}}}'";
    let l = Lab::with(
        "version: 1\nname: Work\nsteps:\n  - { id: look, use: core/agent, agents: [own@1] }\n",
        json!({}),
        |h| {
            write(h.join("agents/own/1.yml"), "name: Own\nrunner: x/run@1\n");
            ext(h, "permissions: { secrets: [TOKEN] }\nrunners:\n  - { id: run }\n", answer)
        },
    )
    .await;
    l.core.call("secrets.set", json!({"name": "x/TOKEN", "value": "hush-hush"})).await.unwrap();
    let id = l.start("go");
    l.until(id, "done").await;
    let v = l.core.call("runs.get", json!({"id": id})).await.unwrap();
    assert_eq!(v["artifacts"][0]["data"]["title"], "yes", "{}", v["artifacts"]);
}

#[tokio::test]
async fn a_key_only_goes_to_a_safe_address() {
    let l = Lab::new(SEND.replace("use: x/send@1, with: { to: team }", "use: core/approval").as_str(), json!({})).await;
    let save = async |url: &str| {
        let c = json!({"id": "gate", "name": "Gate", "provider": "claude", "base_url": url, "models": {}});
        l.core.call("connections.save", json!({"connection": c})).await
    };
    for bad in [
        "http://example.com",
        "http://127.0.0.1.evil.example",
        "http://localhost.evil.example/x",
        "http://localhost@evil.example",
        "http://localhost:80@evil.example",
        "https://good.example@evil.example",
        "ftp://example.com",
        "https://",
    ] {
        assert!(save(bad).await.is_err(), "{bad} was accepted")
    }
    for good in ["", "https://llm.example.com/v1", "http://127.0.0.1:8080", "http://localhost/v1"] {
        save(good).await.unwrap_or_else(|e| panic!("{good}: {e}"));
    }
}

#[tokio::test]
async fn work_from_outside_is_never_waved_through() {
    let body = "read l; echo '{\"emit\":{\"id\":\"1\",\"data\":{\"key\":\"T-1\",\"text\":\"do it\"}}}'; echo '{\"id\":1,\"result\":{}}'";
    let pipeline = POLL.replace("    inputs:", "    start_from: existing\n    inputs:")
        + "  - { id: ok, use: core/approval, seats: risk }\n";
    let mut seen = says("Seen", "");
    seen["result"]["files"] = json!([{"path": "src/a.txt", "change": "modify", "why": ""}]);
    let l = Lab::with(&pipeline, json!({"look": [seen]}), |h| {
        ext(h, "triggers:\n  - { id: ticket, mode: poll, every: 10s }\n", body)
    })
    .await;
    l.deploy();
    while runs(&l).is_empty() {
        tokio::time::sleep(Duration::from_millis(20)).await
    }
    l.asked(1, "approval").await;
    // The same small work started by hand needs nobody.
    let id = l.start("by hand");
    l.until(id, "done").await;
}

#[tokio::test]
async fn a_trigger_that_keeps_failing_is_told_once() {
    let l = Lab::with(POLL, json!({}), |h| {
        ext(h, "triggers:\n  - { id: ticket, mode: poll, every: 10s }\n", "echo 'the token has expired' >&2; exit 1")
    })
    .await;
    let mut news = l.core.bus.subscribe();
    l.deploy();
    seen("the first failure", || count(&l, "SELECT 1 FROM triggers WHERE error IS NOT NULL") == 1).await;
    for _ in 0..5 {
        ask_again(&l).await;
    }
    settle().await;
    let mut told = vec![];
    while let Ok(n) = news.try_recv() {
        if n["type"] == "notify" {
            told.push(n)
        }
    }
    assert_eq!(told.len(), 1, "{told:#?}");
    assert!(told[0]["kind"] == "trigger" && told[0]["pipeline"] == "p", "{told:#?}");
    let list = l.core.call("pipelines.list", json!({})).await.unwrap();
    assert_eq!(list[0]["problem"]["use"], "x/ticket@1", "{list:#}");
    assert!(list[0]["problem"]["text"].as_str().unwrap().contains("the token has expired"), "{list:#}");
}

#[tokio::test]
async fn a_slow_trigger_holds_nothing_up() {
    let l = Lab::with(POLL, json!({"look": [says("Seen", "")]}), |h| {
        ext(h, "triggers:\n  - { id: ticket, mode: poll, every: 10s }\n", "sleep 30")
    })
    .await;
    l.deploy();
    settle().await;
    let id = l.start("by hand");
    tokio::time::timeout(Duration::from_secs(5), l.until(id, "done")).await.expect("the engine stood still");
}

#[tokio::test]
async fn another_weir_takes_over_when_the_first_one_ends() {
    let l = Lab::new(SEND, json!({})).await;
    let open = |dir: &std::path::Path| {
        weir_core::engine::Core::open(weir_core::engine::Options {
            home: dir.join("home"),
            data: dir.join("data"),
            secrets: std::sync::Arc::new(weir_core::secrets::Memory::default()),
            demo: Value::Null,
            tick: Duration::from_millis(20),
        })
        .unwrap()
    };
    let second = open(l.dir.path());
    settle().await;
    assert!(l.core.leads() && !second.leads());
    let Lab { dir, core } = l;
    drop(core);
    for _ in 0..200 {
        if second.leads() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await
    }
    assert!(second.leads(), "nobody moves the runs");
    drop(dir);
}

#[tokio::test]
async fn a_secret_does_not_follow_a_redirect() {
    use std::io::{Read, Write};
    let (first, second) =
        (std::net::TcpListener::bind("127.0.0.1:0").unwrap(), std::net::TcpListener::bind("127.0.0.1:0").unwrap());
    let (a, b) = (first.local_addr().unwrap(), second.local_addr().unwrap());
    std::thread::spawn(move || {
        for c in first.incoming() {
            let mut c = c.unwrap();
            let _ = c.read(&mut [0; 4096]);
            let _ = write!(c, "HTTP/1.1 302 Found\r\nLocation: http://{b}/\r\nContent-Length: 0\r\n\r\n");
        }
    });
    second.set_nonblocking(true).unwrap();
    let pipeline = format!(
        "version: 1\nname: Call\nsteps:\n  - {{ id: call, use: core/http, with: {{ url: \"http://{a}/\", secrets: {{ Authorization: KEY }} }} }}\n"
    );
    let l = Lab::new(&pipeline, json!({})).await;
    l.core.secrets.set("KEY", "Bearer very-secret-value").unwrap();
    let id = l.start("go");
    let w = l.asked(id, "failed").await;
    assert!(w["payload"]["message"].as_str().unwrap().contains("302"), "{w:#}");
    assert!(second.accept().is_err(), "the secret went on to another address");
}

#[tokio::test]
async fn a_merge_is_told_which_commit_was_approved() {
    let out = tempfile::NamedTempFile::new().unwrap();
    let body = format!("read l; echo \"$l\" >> {}; echo '{{\"id\":1,\"result\":{{}}}}'", out.path().display());
    let pipeline = "version: 1\nname: Ship\nrepository: shop\nsteps:\n  \
        - { id: dev, use: core/agent, writes: code, agents: [developer@1] }\n  \
        - { id: early, use: x/tell@1 }\n  \
        - { id: ok, use: core/approval }\n  \
        - { id: late, use: x/tell@1 }\n";
    let l = Lab::with(pipeline, json!({"dev": [writes(json!({"src/order.txt": "reason\n"}))]}), |h| {
        ext(h, "steps:\n  - { id: tell }\n", &body)
    })
    .await;
    let id = l.start("go");
    let w = l.asked(id, "approval").await;
    l.approve(&w, json!({})).await.unwrap();
    l.until(id, "done").await;
    let told: Vec<Value> =
        std::fs::read_to_string(out.path()).unwrap().lines().map(|l| serde_json::from_str(l).unwrap()).collect();
    assert_eq!(told[0]["params"]["run"]["approved"], Value::Null);
    assert_eq!(told[1]["params"]["run"]["approved"], w["payload"]["sha"]);
    assert!(w["payload"]["sha"].is_string());
}

/// Pausing in the middle of a call leaves it open whether it arrived. It must not simply be sent again.
#[tokio::test]
async fn a_call_that_was_cut_off_by_a_pause_is_asked_about() {
    let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let at = server.local_addr().unwrap();
    let (tell, mut calls) = tokio::sync::mpsc::unbounded_channel();
    std::thread::spawn(move || {
        // Takes every call and never answers.
        let mut open = vec![];
        for c in server.incoming() {
            open.push(c);
            if tell.send(()).is_err() {
                return;
            }
        }
    });
    let l = Lab::new(
        &format!(
            "version: 1\nname: Call\nsteps:\n  - {{ id: call, use: core/http, with: {{ url: \"http://{at}/\", method: POST }} }}\n"
        ),
        json!({}),
    )
    .await;
    let id = l.start("Tell them");
    calls.recv().await.unwrap();
    l.core.pause(id).await.unwrap();
    assert_eq!(l.steps(id), ["call:unclear"]);
    l.core.resume(id).unwrap();
    let w = l.asked(id, "unclear").await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(calls.try_recv().is_err(), "it was sent a second time without asking");
    l.core.decide(w["id"].as_i64().unwrap(), &json!({"action": "skip"})).await.unwrap();
    l.until(id, "done").await;
    assert!(calls.try_recv().is_err());
}

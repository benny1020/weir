//! The two ways to a model, exchanged while everything else stays as it is.
mod common;
use common::*;
use serde_json::{Value, json};

const ONE: &str = r#"
version: 1
name: One
repository: shop
steps:
  - { id: look, use: core/agent, agents: [helper@1] }
"#;

/// Notes what it was started with, and answers. The answer costs 60 cents.
const TOOL: &str = r#"dir=$(dirname "$0"); cat > /dev/null
echo "$ANTHROPIC_API_KEY|$ANTHROPIC_BASE_URL" >> "$dir/given"; printf '%s ' "$@" >> "$dir/args"
cat "$dir/answer.json"
"#;

struct Desk {
    lab: Lab,
    tool: tempfile::TempDir,
}
impl Desk {
    async fn new() -> Desk {
        let tool = stand_in("claude", TOOL);
        let answer = json!({"type": "result", "subtype": "success", "session_id": "c1", "total_cost_usd": 0.6,
            "structured_output": says("T", "B")["result"], "usage": {}});
        std::fs::write(tool.path().join("answer.json"), format!("{answer}\n")).unwrap();
        let lab = Lab::with(ONE, json!({}), |home| {
            write(home.join("agents/helper/1.yml"), "name: Helper\nrunner: claude-code\nmodel: claude-opus-5-6\n");
            put_in(home, &tool);
        })
        .await;
        Desk { lab, tool }
    }
    async fn call(&self, method: &str, p: Value) -> Value {
        self.lab.core.call(method, p).await.unwrap_or_else(|e| panic!("{method}: {e:#}"))
    }
    async fn save(&self, id: &str, more: Value, key: Option<&str>) {
        let mut c = json!({"id": id, "name": "Gate", "provider": "claude", "base_url": "https://llm.example.com"});
        c.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        self.call("connections.save", json!({"connection": c, "key": key})).await;
    }
    async fn choose(&self, id: &str) {
        self.call("connections.use", json!({"provider": "claude", "id": id})).await;
    }
    /// The key and the address the tool was given each time it was started.
    fn given(&self) -> Vec<String> {
        let t = std::fs::read_to_string(self.tool.path().join("given")).unwrap_or_default();
        t.lines().map(String::from).collect()
    }
}

#[tokio::test]
async fn the_way_to_the_model_is_changed_in_one_place() {
    let d = Desk::new().await;
    let work = async || {
        let id = d.lab.start("Look");
        d.lab.until(id, "done").await;
        id
    };
    work().await;
    assert_eq!(d.given(), ["|"], "the tool's own sign-in was mixed with a key");

    // One choice, and the same pipeline with the same agent goes the other way.
    d.save("gate", json!({"models": {"claude-opus-5-6": "company-opus"}}), Some("top-secret-key")).await;
    d.choose("gate").await;
    let id = work().await;
    assert_eq!(d.given()[1], "top-secret-key|https://llm.example.com");
    let args = std::fs::read_to_string(d.tool.path().join("args")).unwrap();
    assert!(args.contains("--model company-opus") && !args.contains("top-secret-key"), "{args}");
    let paid = d.lab.core.db.rows("SELECT access, usd FROM spent WHERE run_id = ?1", [id]).unwrap();
    assert_eq!(paid, [json!({"access": "gate", "usd": 0.6})]);

    // And back. Asking about the earlier run goes the new way too.
    d.choose("login").await;
    work().await;
    let a = d.lab.answer(d.lab.say(id, "look", "Why?", None).unwrap()).await;
    assert_eq!(a["status"], "ready", "{a:#}");
    let paid = d.lab.core.db.rows("SELECT access FROM spent ORDER BY id", []).unwrap();
    let paid: Vec<_> = paid.iter().filter_map(|p| p["access"].as_str()).collect();
    assert_eq!(paid, ["login", "gate", "login", "login"]);
    assert_eq!(d.given()[2..], ["|", "|"]);
    let settings = std::fs::read_to_string(d.lab.core.ws.home.join("weir.yml")).unwrap();
    assert!(!settings.contains("top-secret-key") && !settings.contains("access:"), "{settings}");
}

#[tokio::test]
async fn a_connection_that_cannot_be_used_waits_for_a_person_who_may_change_the_way() {
    let d = Desk::new().await;
    d.save("gate", json!({}), None).await;
    d.choose("gate").await;
    let id = d.lab.start("Look");
    let w = d.lab.asked(id, "failed").await;
    let p = &w["payload"];
    assert_eq!((p["need"].as_str(), p["connection"].as_str()), (Some("sign-in"), Some("Gate")), "{p:#}");
    assert!(p["message"].as_str().unwrap().contains("has no key"));
    assert!(d.given().is_empty(), "the tool was started, and would have sent its own sign-in to that address");

    d.choose("login").await;
    d.lab.core.decide(w["id"].as_i64().unwrap(), &json!({"action": "retry"})).await.unwrap();
    d.lab.until(id, "done").await;
    assert_eq!(d.given(), ["|"]);
}

#[tokio::test]
async fn a_connection_stops_at_its_limit_for_the_month() {
    let d = Desk::new().await;
    d.save("gate", json!({"monthly_usd": 1.0}), Some("k")).await;
    d.choose("gate").await;
    for _ in 0..2 {
        let id = d.lab.start("Look");
        d.lab.until(id, "done").await;
    }
    let id = d.lab.start("Look");
    let w = d.lab.asked(id, "failed").await;
    assert_eq!(w["payload"]["need"], "quota", "{w:#}");
    assert!(w["payload"]["message"].as_str().unwrap().contains("$1.20"), "{w:#}");
    assert_eq!(d.given().len(), 2);
}

#[tokio::test]
async fn a_choice_has_to_fit_and_goes_with_its_connection() {
    let d = Desk::new().await;
    d.save("gate", json!({}), Some("k")).await;
    let call = async |method: &str, p: Value| d.lab.core.call(method, p).await;
    assert!(call("connections.use", json!({"provider": "openai", "id": "gate"})).await.is_err());
    assert!(call("connections.use", json!({"provider": "claude", "id": "nobody"})).await.is_err());
    let named_login = json!({"id": "login", "name": "x", "provider": "claude"});
    assert!(call("connections.save", json!({"connection": named_login})).await.is_err());

    d.choose("gate").await;
    // Saving the other settings from a window that was opened before does not undo it.
    d.call("settings.save", json!({"settings": {"name": "Team"}})).await;
    let list = d.call("connections.list", json!({})).await;
    assert_eq!((&list[0]["used"], &list[0]["has_key"]), (&json!(true), &json!(true)));
    d.call("connections.delete", json!({"id": "gate"})).await;
    let id = d.lab.start("Look");
    d.lab.until(id, "done").await;
    assert_eq!(d.given(), ["|"]);
}

#[tokio::test]
async fn a_key_is_not_repeated_in_an_error() {
    let d = Desk::new().await;
    d.save("gate", json!({}), Some("top-secret-key")).await;
    d.choose("gate").await;
    let said = json!({"type": "result", "subtype": "error_during_execution", "is_error": true,
        "result": "the gateway does not know top-secret-key"});
    std::fs::write(d.tool.path().join("answer.json"), format!("{said}\n")).unwrap();
    let id = d.lab.start("Look");
    let w = d.lab.asked(id, "failed").await;
    let kept = d.lab.core.db.rows("SELECT * FROM agent_runs", []).unwrap();
    assert!(w.to_string().contains("•••") && !w.to_string().contains("top-secret-key"), "{w:#}");
    assert!(!json!(kept).to_string().contains("top-secret-key"));
}

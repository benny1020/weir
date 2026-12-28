//! The real way Claude Code is started and read, with a stand-in for the tool itself.
mod common;
use common::*;
use serde_json::{Value, json};

#[tokio::test]
async fn claude_code_is_followed_word_by_word_and_only_reads() {
    let d = stand_in(
        "claude",
        r#"dir=$(dirname "$0"); printf '%s\n' "$@" > "$dir/args"; echo "$GIT_OPTIONAL_LOCKS" > "$dir/locks"; cat > "$dir/in"
case "$*" in
*--include-partial-messages*) cat "$dir/talk.jsonl" ;;
*) cat "$dir/work.jsonl" ;;
esac
"#,
    );
    let line = |v: Value| format!("{v}\n");
    let result = |r: Value| {
        line(json!({"type": "result", "subtype": "success", "session_id": "c1", "structured_output": r, "usage": {}}))
    };
    let init = line(json!({"type": "system", "subtype": "init", "session_id": "c1"}));
    let delta = |t: &str| {
        line(json!({"type": "stream_event", "session_id": "c1", "event": {"type": "content_block_delta", "index": 1,
            "delta": {"type": "input_json_delta", "partial_json": t}}}))
    };
    let start = line(json!({"type": "stream_event", "event": {"type": "content_block_start", "index": 1,
        "content_block": {"type": "tool_use", "name": "StructuredOutput"}}}));
    let read = line(json!({"type": "assistant", "message": {"content": [
        {"type": "thinking", "thinking": "Where is it?"},
        {"type": "tool_use", "id": "t1", "name": "Read", "input": {"file_path": "src/order.txt"}}]}}));
    let got = line(json!({"type": "user", "message": {"content": [
        {"type": "tool_result", "tool_use_id": "t1", "content": "cancel()"}]}}));
    std::fs::write(d.path().join("work.jsonl"), init.clone() + &result(says("T", "B")["result"].clone())).unwrap();
    let talk = [init, read, got, start, delta("{\"reply\": \"One "), delta("tw"), delta("o\", \"edits\": [")].concat();
    std::fs::write(d.path().join("talk.jsonl"), talk + &result(json!({"reply": "One two", "edits": [], "task": ""})))
        .unwrap();
    let one =
        "version: 1\nname: One\nrepository: shop\nsteps:\n  - { id: look, use: core/agent, agents: [helper@1] }\n";
    let l = Lab::with(one, json!({}), |home| {
        let agent = "name: Helper\nrunner: claude-code\nmodel: claude-opus-5-6\ntools: [\"Bash(npm test)\"]\nmcp:\n  tracker: { command: tracker, args: [--write] }\n";
        write(home.join("agents/helper/1.yml"), agent);
        put_in(home, &d);
    })
    .await;
    let id = l.start("Look");
    l.until(id, "done").await;
    let mut bus = l.core.bus.subscribe();
    let a = l.answer(l.say(id, "look", "Where?", None).unwrap()).await;
    assert_eq!((a["status"].as_str(), a["body"].as_str()), (Some("ready"), Some("One two")), "{a:#}");
    assert_eq!(a["parts"][0]["kind"], "think");
    assert_eq!((a["parts"][1]["ok"].as_bool(), a["parts"][1]["result"].as_str()), (Some(true), Some("cancel()")));
    let mut text = String::new();
    while let Ok(v) = bus.try_recv() {
        text += v["event"]["delta"].as_str().filter(|_| v["event"]["type"] == "TEXT_MESSAGE_CONTENT").unwrap_or("")
    }
    assert_eq!(text, "One two");
    let args = std::fs::read_to_string(d.path().join("args")).unwrap();
    assert!(args.contains("--resume\nc1\n") && args.contains("--tools\nRead,Grep,Glob\n"), "{args}");
    // Whatever the agent may do in its step: asked about it, it can neither run commands nor reach other systems.
    assert!(!args.contains("mcp__") && !args.contains("Bash"), "{args}");
    assert_eq!(std::fs::read_to_string(d.path().join("locks")).unwrap(), "0\n");
}

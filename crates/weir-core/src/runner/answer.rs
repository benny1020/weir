//! The shape of what an agent gives back.

use serde_json::{Value, json};

/// What an agent hands in. Every field is required because Codex insists on it;
/// an empty list or text means there is nothing to say.
pub fn schema() -> Value {
    let s = json!({"type": "string"});
    let b = json!({"type": "boolean"});
    let list = |props: Value| {
        let req: Vec<String> = props.as_object().unwrap().keys().cloned().collect();
        json!({
            "type": "array",
            "items": {"type": "object", "properties": props, "required": req, "additionalProperties": false},
        })
    };
    let props = json!({
        "title": s, "conclusion": s, "body": s,
        "decisions": list(json!({
            "id": s,
            "question": s,
            "why": s,
            "options": list(json!({"id": s, "label": s, "detail": s, "recommended": b})),
        })),
        "risks": list(json!({"text": s, "level": {"type": "string", "enum": ["low", "medium", "high"]}})),
        "checks": list(json!({"text": s, "ok": b, "evidence": s})),
        "files": list(json!({"path": s, "change": {"type": "string", "enum": ["add", "modify", "delete"]}, "why": s})),
        "questions": list(json!({"question": s, "options": {"type": "array", "items": s}})),
        "findings": list(json!({
            "text": s,
            "severity": {"type": "string", "enum": ["must", "should"]},
            "file": s,
            "line": {"type": "integer"},
        })),
        "verdict": {"type": "string", "enum": ["pass", "fail", "none"]}
    });
    let req: Vec<String> = props.as_object().unwrap().keys().cloned().collect();
    json!({"type": "object", "properties": props, "required": req, "additionalProperties": false})
}

/// What an agent answers in a conversation.
pub fn chat_schema() -> Value {
    let edit = json!({
        "type": "object",
        "additionalProperties": false,
        "required": ["find", "replace"],
        "properties": {"find": {"type": "string"}, "replace": {"type": "string"}},
    });
    json!({
        "type": "object",
        "additionalProperties": false,
        "required": ["reply", "edits", "task"],
        "properties": {
            "reply": {"type": "string"},
            "edits": {"type": "array", "items": edit},
            "task": {"type": "string"},
        },
    })
}

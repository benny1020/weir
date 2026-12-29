//! Talking to extensions: one folder, one `extension.yml`, any language.
//!
//! Each call starts the extension, writes one JSON line and reads JSON lines
//! back. Nothing an extension prints can crash or stall the app.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{Result, bail};
use serde::Serialize;
use serde_json::{Value, json};
use tokio_util::sync::CancellationToken;

use crate::check::{Kind, check_manifest, parse, with_defaults};
use crate::model::{Entry, Field, Manifest, Obj, at};
use crate::proc::{self, End, Job, Stream, Track};

#[derive(Debug, Clone, Serialize)]
pub struct Extension {
    pub manifest: Manifest,
    pub dir: PathBuf,
    /// Loaded in place from the developer's folder. Not allowed in deployed pipelines.
    pub dev: bool,
}

impl Manifest {
    pub fn entries(&self) -> impl Iterator<Item = (Kind, &Entry)> {
        self.triggers
            .iter()
            .map(|e| (Kind::Trigger, e))
            .chain(self.steps.iter().map(|e| (Kind::Step, e)))
            .chain(self.runners.iter().map(|e| (Kind::Runner, e)))
            .chain(self.notifiers.iter().map(|e| (Kind::Notifier, e)))
    }
}

impl Extension {
    pub fn load(dir: &Path, dev: bool) -> Result<Self> {
        let file = dir.join("extension.yml");
        let text = std::fs::read_to_string(&file).map_err(|e| anyhow::anyhow!("{}: {e}", file.display()))?;
        let manifest: Manifest = parse(&text).map_err(|i| {
            anyhow::anyhow!("extension.yml{}: {}", i.line.map_or(String::new(), |l| format!(" line {l}")), i.message)
        })?;
        let problems = check_manifest(&manifest);
        if !problems.is_empty() {
            bail!("extension.yml: {}", problems.join("; "))
        }
        Ok(Extension { manifest, dir: dir.to_path_buf(), dev })
    }
    pub fn major(&self) -> u32 {
        self.manifest.version.split('.').next().and_then(|v| v.parse().ok()).unwrap_or(0)
    }
    pub fn entries(&self) -> impl Iterator<Item = (Kind, &Entry)> {
        self.manifest.entries()
    }
    pub fn entry(&self, id: &str) -> Option<(Kind, &Entry)> {
        self.entries().find(|(_, e)| e.id == id)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct CallError {
    pub message: String,
    pub retry: bool,
    pub cancelled: bool,
}
impl std::fmt::Display for CallError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}
impl std::error::Error for CallError {}

#[derive(Debug, Default, Clone, PartialEq, Serialize)]
pub struct Reply {
    pub result: Value,
    pub emits: Vec<Emit>,
    pub wait: Option<Waiting>,
}
/// The outside is not ready yet.
#[derive(Debug, Default, Clone, PartialEq, Serialize)]
pub struct Waiting {
    /// Until the next try.
    pub seconds: u64,
    pub reason: String,
    /// It goes on only when somebody does something elsewhere, such as a review.
    pub person: bool,
}
#[derive(Debug, Default, Clone, PartialEq, Serialize)]
pub struct Emit {
    pub id: String,
    pub data: Value,
}

pub struct Call<'a> {
    pub method: String,
    pub params: Value,
    pub secrets: BTreeMap<String, String>,
    pub limit: Duration,
    pub cancel: &'a CancellationToken,
    pub track: Option<Track>,
    /// Everything the extension says while it works: log lines and agent events.
    pub on: &'a mut (dyn FnMut(Value) + Send),
}

const MAX_EVENTS: usize = 1000;

pub async fn call(x: &Extension, c: Call<'_>) -> Result<Reply, CallError> {
    let fail = |message: String| CallError { message, retry: false, cancelled: false };
    let mut params = c.params;
    // Only what the manifest asks for and the user allowed.
    let secrets: BTreeMap<_, _> =
        c.secrets.into_iter().filter(|(k, _)| x.manifest.permissions.secrets.contains(k)).collect();
    params["secrets"] = json!(secrets);
    let mut argv = x.manifest.run.clone();
    if argv.first().is_some_and(|a| a.starts_with("./")) {
        argv[0] = x.dir.join(&argv[0]).to_string_lossy().into_owned()
    }
    // Certificates that a company has put on this Mac count, as they do in a browser. A push over SSH signs in with the
    // keys that the person has opened.
    let keys = std::env::var("SSH_AUTH_SOCK").ok().map(|v| ("SSH_AUTH_SOCK".to_string(), v));
    let job = Job {
        argv,
        dir: x.dir.clone(),
        env: std::iter::once(("NODE_USE_SYSTEM_CA".to_string(), "1".to_string())).chain(keys).collect(),
        limit: c.limit,
        stdin: format!("{}\n", json!({"id": 1, "method": c.method, "params": params})).into_bytes(),
        cancel_line: Some(r#"{"cancel":1}"#.into()),
        track: c.track,
    };
    let (mut reply, mut error, mut waiting, mut tail) = (None, None, None, Vec::<String>::new());
    let mut emits: Vec<Emit> = vec![];
    let on = c.on;
    let end = proc::run(job, c.cancel, |stream, line| {
        let msg = if stream == Stream::Out {
            serde_json::from_str::<Value>(line).ok().filter(Value::is_object)
        } else {
            None
        };
        let Some(msg) = msg else {
            if !line.trim().is_empty() {
                if tail.len() == 5 {
                    tail.remove(0);
                }
                tail.push(line.chars().take(400).collect());
                on(json!({"log": line}));
            }
            return false;
        };
        if let Some(e) = msg.get("emit") {
            match e
                .get("id")
                .map(|i| i.as_str().map_or_else(|| i.to_string(), str::to_string))
                .filter(|i| !i.is_empty() && i != "null")
            {
                Some(id) if emits.len() < MAX_EVENTS => {
                    emits.push(Emit { id, data: e.get("data").cloned().unwrap_or(Value::Null) })
                }
                Some(_) => {
                    error = Some((format!("more than {MAX_EVENTS} events in one call"), false));
                    return true;
                }
                None => {
                    error = Some((
                        "every emitted event needs an `id`, or the same event would start two runs".into(),
                        false,
                    ));
                    return true;
                }
            }
        } else if msg.get("id") == Some(&json!(1)) && msg.get("wait").is_some_and(Value::is_object) {
            let w = &msg["wait"];
            waiting = Some(Waiting {
                seconds: w.get("seconds").and_then(Value::as_u64).unwrap_or(300).clamp(5, 86_400),
                reason: w.get("reason").and_then(Value::as_str).unwrap_or("").to_string(),
                person: w.get("person") == Some(&json!(true)),
            });
            return true;
        } else if msg.get("id") == Some(&json!(1)) && (msg.get("result").is_some() || msg.get("error").is_some()) {
            match msg.get("error") {
                Some(e) if !e.is_null() => {
                    error = Some((
                        e.get("message")
                            .and_then(Value::as_str)
                            .or(e.as_str())
                            .unwrap_or("the extension reported an error")
                            .to_string(),
                        e.get("retry").and_then(Value::as_bool).unwrap_or(false),
                    ))
                }
                _ => reply = Some(msg["result"].clone()),
            }
            return true;
        } else {
            on(msg)
        }
        false
    })
    .await
    .map_err(|e| fail(format!("{e:#}")))?;
    if let Some((message, retry)) = error {
        return Err(CallError { message, retry, cancelled: false });
    }
    if waiting.is_some() {
        return Ok(Reply { wait: waiting, emits, ..Default::default() });
    }
    if let Some(result) = reply {
        return Ok(Reply { result, emits, wait: None });
    }
    let last = if tail.is_empty() { String::new() } else { format!("\n{}", tail.join("\n")) };
    Err(match end {
        End::Cancelled => CallError { message: "cancelled".into(), retry: false, cancelled: true },
        End::Timeout => fail(format!("no answer within {} seconds{last}", c.limit.as_secs_f64().ceil())),
        End::Exit(code) => fail(format!("the extension ended with code {code} and gave no result{last}")),
    })
}

/// One line of the automatic check shown while an extension is being written.
#[derive(Debug, Clone, Serialize)]
pub struct Finding {
    pub name: String,
    pub ok: bool,
    pub detail: String,
}

fn sample(f: &Field) -> Value {
    if !f.default.is_null() {
        return f.default.clone();
    }
    if let Some(c) = f.choices.first() {
        return c.clone();
    }
    match f.kind.as_str() {
        "number" => json!(1),
        "boolean" => json!(false),
        "list" => json!([]),
        "object" => json!({}),
        _ => json!("example"),
    }
}

/// A fixture is `fixtures/<entry>.<name>.json`: what the entry is called with in `params`, and what should come of it:
/// `expect` for the result, `emits` for a number of events or the events themselves, `wait` or `error` for a text in
/// them. With `http` and `commands` the kit takes the answers of services and programs from there, and the entry does
/// all that it does in a real run.
pub async fn self_check(dir: &Path) -> Vec<Finding> {
    let mut out = vec![];
    let mut add = |name: &str, r: Result<String, String>| {
        out.push(Finding { name: name.into(), ok: r.is_ok(), detail: r.unwrap_or_else(|e| e) })
    };
    let x = match Extension::load(dir, true) {
        Ok(x) => {
            add("extension.yml", Ok(format!("{} {}", x.manifest.name, x.manifest.version)));
            x
        }
        Err(e) => {
            add("extension.yml", Err(e.to_string()));
            return out;
        }
    };
    let none = CancellationToken::new();
    let secrets: BTreeMap<_, _> =
        x.manifest.permissions.secrets.iter().map(|s| (s.clone(), format!("example-{s}"))).collect();
    let mut files: Vec<_> = std::fs::read_dir(dir.join("fixtures"))
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e == "json"))
        .collect();
    files.sort();
    let named = |f: &PathBuf| f.file_name().unwrap_or_default().to_string_lossy().into_owned();
    for (_, e) in x.entries().filter(|(_, e)| !files.iter().any(|f| named(f).split('.').next() == Some(&e.id))) {
        add(&e.id, Err(format!("add an example input at fixtures/{}.<name>.json", e.id)))
    }
    for f in files {
        let label = named(&f);
        let id = label.split('.').next().unwrap_or("").to_string();
        let result = async {
            let fx: Value = serde_json::from_str(&std::fs::read_to_string(&f).map_err(|e| e.to_string())?)
                .map_err(|e| format!("not JSON: {e}"))?;
            let (kind, e) = x.entry(&id).ok_or(format!("no entry is called `{id}`"))?;
            let method = format!("{}:{id}", method(kind, e));
            let mut params = fx.get("params").cloned().unwrap_or_else(|| json!({}));
            for (name, fields) in [("config", &e.config), ("settings", &x.manifest.settings)] {
                let mut values: Obj = params.get(name).and_then(Value::as_object).cloned().unwrap_or_default();
                for (k, field) in fields.iter().filter(|(_, f)| f.required) {
                    values.entry(k.clone()).or_insert_with(|| sample(field));
                }
                params[name] = Value::Object(with_defaults(&values, fields));
            }
            let whole = fx.get("http").is_some() || fx.get("commands").is_some();
            params["dry_run"] = json!(!whole);
            if whole {
                params["example"] = json!({"http": fx["http"], "commands": fx["commands"]});
                // `null` is not the same as nothing for every kit.
                params["example"].as_object_mut().unwrap().retain(|_, v| v.is_object());
            }
            // The rest of what a real call carries, unless the fixture sets it.
            for (k, v) in [
                ("cursor", Value::Null),
                ("context", json!({"run_id": 1, "step_id": "check", "attempt": 1, "idempotency_key": "check"})),
                ("run", json!({"title": "Example"})),
                ("event", json!({})),
                ("report", json!("")),
            ] {
                if params.get(k).is_none() {
                    params[k] = v
                }
            }
            let mut ids: Vec<Vec<String>> = vec![];
            let mut last = Reply::default();
            for _ in 0..if kind == Kind::Trigger { 2 } else { 1 } {
                let said = call(
                    &x,
                    Call {
                        method: method.clone(),
                        params: params.clone(),
                        secrets: secrets.clone(),
                        limit: Duration::from_secs(20),
                        cancel: &none,
                        track: None,
                        on: &mut |_| {},
                    },
                )
                .await;
                last = match (said, fx["error"].as_str()) {
                    (Ok(_), Some(want)) => return Err(format!("expected an error with `{want}`, and there was none")),
                    (Err(e), Some(want)) if e.message.contains(want) => return Ok("ok".into()),
                    (said, _) => said.map_err(|e| e.message)?,
                };
                match (&last.wait, fx["wait"].as_str()) {
                    (Some(w), Some(want)) if w.reason.contains(want) => return Ok("ok".into()),
                    (Some(w), _) => return Err(format!("it waits: {}", w.reason)),
                    (None, Some(want)) => return Err(format!("expected to wait with `{want}`")),
                    _ => {}
                }
                if kind == Kind::Runner && !last.result["result"].is_object() {
                    return Err("a runner answers with `result: { result: { title, conclusion, … } }`".into());
                }
                ids.push(last.emits.iter().map(|e| e.id.clone()).collect());
            }
            if ids.len() == 2 && ids[0] != ids[1] {
                return Err("the same input gave different event ids, so one event could start two runs".into());
            }
            let events = fx["emits"].as_array();
            if let Some(n) = events.map(|a| a.len() as u64).or(fx["emits"].as_u64())
                && n as usize != last.emits.len()
            {
                return Err(format!("expected {n} events, got {}", last.emits.len()));
            }
            for (i, (want, got)) in events.into_iter().flatten().zip(&last.emits).enumerate() {
                if let Some(d) = differs(want, &json!(got), &format!("event {}", i + 1)) {
                    return Err(d);
                }
            }
            if let Some(want) = fx.get("expect")
                && let Some(d) = differs(want, &last.result, "result")
            {
                return Err(d);
            }
            Ok(if kind == Kind::Trigger { format!("{} events", last.emits.len()) } else { "ok".to_string() })
        }
        .await;
        add(&label, result);
    }
    let slow = CancellationToken::new();
    slow.cancel();
    let began = std::time::Instant::now();
    if let Some((k, e)) = x.entries().next() {
        let _ = call(
            &x,
            Call {
                method: format!("{}:{}", method(k, e), e.id),
                params: json!({"config": {}, "dry_run": true}),
                secrets,
                limit: Duration::from_secs(5),
                cancel: &slow,
                track: None,
                on: &mut |_| {},
            },
        )
        .await;
        add(
            "cancel",
            if began.elapsed() < Duration::from_secs(4) {
                Ok("stops when asked".into())
            } else {
                Err("keeps running after cancel".into())
            },
        );
    }
    out
}

pub fn method(kind: Kind, e: &Entry) -> &'static str {
    match kind {
        Kind::Trigger if e.mode == "webhook" => "webhook",
        Kind::Trigger => "poll",
        Kind::Step => "run",
        Kind::Runner => "agent",
        Kind::Notifier => "notify",
    }
}

fn differs(want: &Value, got: &Value, at: &str) -> Option<String> {
    match (want, got) {
        (Value::Object(w), Value::Object(g)) => {
            w.iter().find_map(|(k, v)| differs(v, g.get(k).unwrap_or(&Value::Null), &format!("{at}.{k}")))
        }
        _ if want == got => None,
        _ => Some(format!("{at}: expected {want}, got {got}")),
    }
}

/// `jira-ticket/ticket@1` into the extension and entry names.
pub fn split(uses: &str) -> Option<(&str, &str)> {
    at(uses).0.split_once('/')
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make(body: &str) -> (tempfile::TempDir, Extension) {
        let d = tempfile::tempdir().unwrap();
        std::fs::write(
            d.path().join("extension.yml"),
            "\
api: 1
name: t
version: 1.0.0
run: [sh, main.sh]
steps:
  - id: go
permissions:
  secrets: [ALLOWED]
",
        )
        .unwrap();
        std::fs::write(d.path().join("main.sh"), body).unwrap();
        let x = Extension::load(d.path(), true).unwrap();
        (d, x)
    }
    async fn go(x: &Extension, secs: f64) -> (Result<Reply, CallError>, Vec<Value>) {
        let (mut heard, none) = (vec![], CancellationToken::new());
        let r = call(
            x,
            Call {
                method: "run:go".into(),
                params: json!({"config": {"a": 1}}),
                limit: Duration::from_secs_f64(secs),
                cancel: &none,
                track: None,
                secrets: [("ALLOWED".to_string(), "yes".to_string()), ("OTHER".into(), "no".into())].into(),
                on: &mut |v| heard.push(v),
            },
        )
        .await;
        (r, heard)
    }

    #[tokio::test]
    async fn answers_logs_and_events_are_told_apart() {
        let (_d, x) = make(
            "read l; echo 'plain text'; echo '{\"log\":\"hi\"}'; echo \
             '{\"emit\":{\"id\":7,\"data\":{\"k\":1}}}'; echo \"{\\\"id\\\":1,\\\"result\\\":$l}\"",
        );
        let (r, heard) = go(&x, 5.0).await;
        let r = r.unwrap();
        assert_eq!(r.emits, [Emit { id: "7".into(), data: json!({"k": 1}) }]);
        assert_eq!(r.result["params"]["secrets"], json!({"ALLOWED": "yes"}), "a secret it did not ask for was passed");
        assert_eq!(heard, [json!({"log": "plain text"}), json!({"log": "hi"})]);
    }

    #[tokio::test]
    async fn bad_extensions_become_readable_errors() {
        for (body, secs, want) in [
            ("exit 0", 5.0, "gave no result"),
            ("echo boom >&2; exit 9", 5.0, "boom"),
            ("sleep 60", 0.4, "no answer within"),
            ("echo '{\"id\":1,\"error\":{\"message\":\"nope\",\"retry\":true}}'; sleep 60", 5.0, "nope"),
            ("echo '{\"emit\":{\"data\":1}}'; sleep 60", 5.0, "needs an `id`"),
            ("yes '{\"emit\":{\"id\":1}}'", 20.0, "more than 1000"),
        ] {
            let (_d, x) = make(body);
            let began = std::time::Instant::now();
            let e = go(&x, secs).await.0.unwrap_err();
            assert!(e.message.contains(want), "{body}: {e}");
            assert_eq!(e.retry, want == "nope");
            assert!(began.elapsed() < Duration::from_secs(8), "{body}");
        }
    }

    #[tokio::test]
    async fn the_check_finds_an_unstable_event_id() {
        let d = tempfile::tempdir().unwrap();
        std::fs::write(
            d.path().join("extension.yml"),
            "api: 1\nname: t\nversion: 1.0.0\nrun: [sh, main.sh]\ntriggers:\n  - { id: tick, mode: poll }\n",
        )
        .unwrap();
        std::fs::create_dir(d.path().join("fixtures")).unwrap();
        std::fs::write(d.path().join("fixtures/tick.one.json"), "{\"emits\":1}").unwrap();
        for (id, ok) in [("$$", false), ("same", true)] {
            std::fs::write(
                d.path().join("main.sh"),
                format!("read l; echo '{{\"emit\":{{\"id\":\"'{id}'\"}}}}'; echo '{{\"id\":1,\"result\":{{}}}}'"),
            )
            .unwrap();
            let f = self_check(d.path()).await;
            assert_eq!(f.iter().find(|f| f.name == "tick.one.json").unwrap().ok, ok, "{f:?}");
            assert!(f.last().unwrap().ok, "{f:?}");
        }
    }
}

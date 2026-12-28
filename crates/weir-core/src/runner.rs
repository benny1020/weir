//! Running an agent: Claude Code, Codex, the demo script, or an extension.
//!
//! Each runner takes the same job and gives back the same result, so a step does
//! not care which one did the work.

use std::collections::BTreeMap;
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::Result;
use serde_json::{Value, json};
use tokio_util::sync::CancellationToken;

use crate::ext::{Call, Extension, call};
use crate::model::{Agent, Connection, at};
use crate::proc::{self, End, Job, Stream, Track};
use crate::sandbox::Walls;

/// The versions this release was tested with. Older ones may lack a flag.
pub const TESTED_CLAUDE: &str = "2.1.358";
pub const TESTED_CODEX: &str = "0.180.0";

pub struct AgentJob<'a> {
    pub agent: &'a Agent,
    pub system: String,
    pub prompt: String,
    pub schema: Value,
    pub write: bool,
    /// Somebody is watching the answer appear, so its text is passed on as it is written.
    pub live: bool,
    pub resume: Option<String>,
    pub walls: &'a Walls,
    pub connection: Option<(Connection, Option<String>)>,
    /// Secrets the agent's MCP servers name.
    pub secrets: BTreeMap<String, String>,
    pub limit: Duration,
    pub budget: Option<f64>,
    pub cancel: &'a CancellationToken,
    pub track: Option<Track>,
    /// Private folder for files that hold a schema or MCP settings.
    pub tmp: PathBuf,
    pub on: &'a mut (dyn FnMut(Note) + Send),
}

/// What a runner tells while its agent works.
#[derive(Debug, Clone, PartialEq)]
pub enum Note {
    Say(String),
    /// A summary of what the model is thinking.
    Think(String),
    /// A tool is used. The id is empty when the runner does not say how it went.
    Tool {
        id: String,
        text: String,
    },
    Result {
        id: String,
        ok: bool,
        text: String,
    },
    Log(String),
    /// The conversation can be taken up again under this name, also when this turn does not end well.
    Session(String),
    /// The whole `reply` as far as it is written.
    Draft(String),
}
impl Note {
    fn tool(text: String) -> Note {
        Note::Tool { id: String::new(), text }
    }
    /// The same note with its text changed, to hide secrets.
    pub fn map(self, f: impl Fn(&str) -> String) -> Note {
        match self {
            Note::Say(t) => Note::Say(f(&t)),
            Note::Think(t) => Note::Think(f(&t)),
            Note::Tool { id, text } => Note::Tool { id, text: f(&text) },
            Note::Result { id, ok, text } => Note::Result { id, ok, text: f(&text) },
            Note::Log(t) => Note::Log(f(&t)),
            Note::Session(s) => Note::Session(s),
            Note::Draft(t) => Note::Draft(f(&t)),
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct Done {
    pub result: Value,
    pub session: Option<String>,
    pub cost_usd: Option<f64>,
    pub tokens: u64,
    /// `tokens` counts the whole conversation so far and not only this turn.
    pub all_turns: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Trouble {
    SignIn(String),
    Model(String),
    /// The account has used what it may use for now.
    Quota(String),
    SessionGone,
    Budget,
    Cancelled,
    Timeout,
    Other(String),
}
impl std::fmt::Display for Trouble {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Trouble::SignIn(s) => write!(f, "sign-in needed: {s}"),
            Trouble::Model(s) => write!(f, "this model cannot be used: {s}"),
            Trouble::Quota(s) => write!(f, "the usage limit was reached: {s}"),
            Trouble::SessionGone => f.write_str("the earlier conversation is no longer available"),
            Trouble::Budget => f.write_str("the cost limit was reached"),
            Trouble::Cancelled => f.write_str("stopped"),
            Trouble::Timeout => f.write_str("the time limit was reached"),
            Trouble::Other(s) => f.write_str(s),
        }
    }
}

/// A file only this user can read, removed when dropped.
struct Private(PathBuf);
impl Private {
    fn new(dir: &Path, ext: &str, body: &str) -> Result<Self> {
        std::fs::create_dir_all(dir)?;
        let p = dir.join(format!("{}.{ext}", uuid::Uuid::now_v7()));
        std::io::Write::write_all(
            &mut std::fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(&p)?,
            body.as_bytes(),
        )?;
        Ok(Private(p))
    }
    fn arg(&self) -> String {
        self.0.to_string_lossy().into_owned()
    }
}
impl Drop for Private {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

pub async fn run(job: AgentJob<'_>, ext: Option<&Extension>, demo: &Value, key: &str) -> Result<Done, Trouble> {
    if let Some(why) = job.connection.as_ref().and_then(|(c, _)| c.address_problem()) {
        return Err(other(why));
    }
    match job.agent.runner.as_str() {
        "claude-code" => claude(job).await,
        "codex" => codex(job).await,
        "demo" => script(job, demo, key).await,
        _ => match ext {
            Some(x) => external(job, x).await,
            None => Err(Trouble::Other(format!("runner `{}` is not installed", job.agent.runner))),
        },
    }
}

fn model_name(a: &Agent, c: &Option<(Connection, Option<String>)>) -> String {
    c.as_ref().and_then(|(c, _)| c.models.get(&a.model)).unwrap_or(&a.model).clone()
}
fn other(e: impl std::fmt::Display) -> Trouble {
    Trouble::Other(e.to_string())
}
fn brief(s: &str, n: usize) -> String {
    let s = s.trim();
    if s.chars().count() > n { s.chars().take(n).collect::<String>() + "…" } else { s.into() }
}

fn classify(message: &str, status: Option<i64>) -> Trouble {
    let m = message.to_lowercase();
    if matches!(status, Some(401 | 403))
        || [
            "failed to authenticate",
            "invalid api key",
            "not logged in",
            "please run /login",
            "authentication_error",
            "401 unauthorized",
            "codex login",
        ]
        .iter()
        .any(|x| m.contains(x))
    {
        return Trouble::SignIn(brief(message, 300));
    }
    if m.contains("no conversation found")
        || m.contains("no rollout found")
        || m.contains("thread not found")
        || m.contains("session not found")
    {
        return Trouble::SessionGone;
    }
    if m.contains("model_not_found")
        || (m.contains("model")
            && ["not supported", "does not exist", "not found", "may not have access", "not available"]
                .iter()
                .any(|x| m.contains(x)))
    {
        return Trouble::Model(brief(message, 300));
    }
    if m.contains("usage limit") || m.contains("hit your limit") || m.contains("insufficient_quota") {
        return Trouble::Quota(brief(message, 300));
    }
    if m.contains("max_budget") || m.contains("maximum budget") {
        return Trouble::Budget;
    }
    Trouble::Other(brief(message, 1500))
}

fn ended(end: End, said: Option<Trouble>, tail: &[String]) -> Trouble {
    match end {
        End::Cancelled => Trouble::Cancelled,
        End::Timeout => Trouble::Timeout,
        End::Exit(code) => said.unwrap_or_else(|| {
            let t = tail.join("\n");
            if t.is_empty() {
                Trouble::Other(format!("ended with code {code} and gave no result"))
            } else {
                classify(&t, None)
            }
        }),
    }
}

fn keep(tail: &mut Vec<String>, line: &str) {
    if !line.trim().is_empty() {
        if tail.len() == 8 {
            tail.remove(0);
        }
        tail.push(brief(line, 400));
    }
}

async fn claude(job: AgentJob<'_>) -> Result<Done, Trouble> {
    let a = job.agent;
    let tree = job.walls.tree.canonicalize().map_err(other)?.to_string_lossy().into_owned();
    let mut tools: Vec<&str> = vec!["Read", "Grep", "Glob"];
    let mut allow: Vec<String> = tools.iter().map(|s| s.to_string()).collect();
    if job.write {
        tools.extend(["Edit", "Write", "Bash"]);
        allow.extend([format!("Edit(/{tree}/**)"), format!("Write(/{tree}/**)"), "Bash".into()]);
    }
    for t in &a.tools {
        let name = t.split('(').next().unwrap_or(t).trim();
        if !tools.contains(&name) {
            tools.push(name)
        }
        allow.push(t.clone());
    }
    let mut servers = serde_json::Map::new();
    for (name, m) in &a.mcp {
        let env: BTreeMap<&String, &String> =
            m.secrets.iter().filter_map(|(k, s)| job.secrets.get(s).map(|v| (k, v))).collect();
        servers.insert(
            name.clone(),
            match &m.url {
                Some(u) => json!({"type": "http", "url": u, "headers": env}),
                None => json!({"command": m.command, "args": m.args, "env": env}),
            },
        );
        if m.allow.is_empty() {
            allow.push(format!("mcp__{name}"))
        } else {
            allow.extend(m.allow.iter().map(|t| format!("mcp__{name}__{t}")))
        }
    }
    let mcp = Private::new(&job.tmp, "json", &json!({"mcpServers": servers}).to_string()).map_err(other)?;
    let settings =
        Private::new(&job.tmp, "json", &job.walls.claude(job.write, a.harness.network == Some(true)).to_string())
            .map_err(other)?;
    let mut argv: Vec<String> = [
        "claude",
        "-p",
        "--output-format",
        "stream-json",
        "--verbose",
        "--setting-sources",
        "",
        "--strict-mcp-config",
        "--permission-mode",
        "dontAsk",
    ]
    .map(String::from)
    .into();
    argv.extend([
        "--settings".into(),
        settings.arg(),
        "--mcp-config".into(),
        mcp.arg(),
        "--tools".into(),
        tools.join(","),
        "--allowedTools".into(),
        allow.join(","),
    ]);
    argv.extend(["--append-system-prompt".into(), job.system.clone(), "--json-schema".into(), job.schema.to_string()]);
    let model = model_name(a, &job.connection);
    if !model.is_empty() {
        argv.extend(["--model".into(), model])
    }
    if let Some(e) = &a.effort {
        argv.extend(["--effort".into(), e.clone()])
    }
    if let Some(b) = job.budget {
        argv.extend(["--max-budget-usd".into(), format!("{b:.2}")])
    }
    if let Some(s) = &job.resume {
        argv.extend(["--resume".into(), s.clone()])
    }
    if job.live {
        argv.push("--include-partial-messages".into())
    }
    let mut env: BTreeMap<String, String> = [("CLAUDE_CODE_SUBPROCESS_ENV_SCRUB", "1"), ("DISABLE_AUTOUPDATER", "1")]
        .map(|(k, v)| (k.into(), v.into()))
        .into();
    if !job.write {
        // It looks at Git's state when it starts. That must not lock the index of a checkout somebody else writes in.
        env.insert("GIT_OPTIONAL_LOCKS".into(), "0".into());
    }
    if let Some((c, key)) = &job.connection {
        if !c.base_url.is_empty() {
            env.insert("ANTHROPIC_BASE_URL".into(), c.base_url.clone());
        }
        if let Some(k) = key {
            env.insert("ANTHROPIC_API_KEY".into(), k.clone());
        }
    }
    let (mut done, mut said, mut tail, on) = (None, None, vec![], job.on);
    let mut session = None;
    let (mut draft, mut drafting) = (String::new(), None);
    let end = proc::run(
        Job {
            argv,
            dir: job.walls.tree.clone(),
            env,
            stdin: job.prompt.into_bytes(),
            limit: job.limit,
            track: job.track,
            ..Default::default()
        },
        job.cancel,
        |stream, line| {
            let Some(d) = (stream == Stream::Out).then(|| serde_json::from_str::<Value>(line).ok()).flatten() else {
                keep(&mut tail, line);
                on(Note::Log(line.into()));
                return false;
            };
            if let Some(s) = d["session_id"].as_str().filter(|s| session.as_deref() != Some(*s)) {
                session = Some(s.to_string());
                on(Note::Session(s.into()))
            }
            match d["type"].as_str().unwrap_or("") {
                // The answer is the input of a tool, so its text arrives as pieces of JSON.
                "stream_event" => {
                    let (e, at) = (&d["event"], d["event"]["index"].as_i64());
                    match e["type"].as_str().unwrap_or("") {
                        "content_block_start" if e["content_block"]["name"] == "StructuredOutput" => {
                            draft.clear();
                            drafting = at
                        }
                        "content_block_delta" if at == drafting && at.is_some() => {
                            draft += e["delta"]["partial_json"].as_str().unwrap_or("");
                            if let Some(t) = so_far(&draft, "reply").filter(|t| !t.is_empty()) {
                                on(Note::Draft(t))
                            }
                        }
                        "content_block_stop" if at == drafting => drafting = None,
                        _ => {}
                    }
                }
                "assistant" => {
                    for c in d["message"]["content"].as_array().into_iter().flatten() {
                        match c["type"].as_str() {
                            Some("text") => {
                                if let Some(t) = c["text"].as_str().filter(|t| !t.trim().is_empty()) {
                                    on(Note::Say(t.into()))
                                }
                            }
                            Some("thinking") => {
                                if let Some(t) = c["thinking"].as_str().filter(|t| !t.trim().is_empty()) {
                                    on(Note::Think(t.into()))
                                }
                            }
                            Some("tool_use") if c["name"] != "StructuredOutput" => on(Note::Tool {
                                id: text_of(&c["id"]),
                                text: tool_line(c["name"].as_str().unwrap_or("tool"), &c["input"], &tree),
                            }),
                            _ => {}
                        }
                    }
                }
                "user" => {
                    for c in d["message"]["content"].as_array().into_iter().flatten() {
                        if c["type"] == "tool_result" {
                            on(Note::Result {
                                id: text_of(&c["tool_use_id"]),
                                ok: c["is_error"] != true,
                                text: brief(&text_of(&c["content"]), 2000),
                            })
                        }
                    }
                }
                "result" => {
                    let usage = &d["usage"];
                    let tokens =
                        ["input_tokens", "output_tokens", "cache_creation_input_tokens", "cache_read_input_tokens"]
                            .iter()
                            .filter_map(|k| usage[*k].as_u64())
                            .sum();
                    if d["is_error"] == true || d["subtype"].as_str().is_some_and(|s| s.starts_with("error")) {
                        let m = d["result"]
                            .as_str()
                            .map(str::to_string)
                            .or_else(|| {
                                d["errors"].as_array().map(|e| e.iter().map(text_of).collect::<Vec<_>>().join("; "))
                            })
                            .unwrap_or_default();
                        said = Some(classify(
                            &format!("{} {m}", d["subtype"].as_str().filter(|s| *s != "success").unwrap_or("")),
                            d["api_error_status"].as_i64(),
                        ));
                    } else {
                        let result = if d["structured_output"].is_object() {
                            d["structured_output"].clone()
                        } else {
                            d["result"].as_str().and_then(loose_json).unwrap_or(Value::Null)
                        };
                        done = Some(Done {
                            result,
                            session: session.clone(),
                            cost_usd: d["total_cost_usd"].as_f64(),
                            tokens,
                            ..Default::default()
                        });
                    }
                    return true;
                }
                _ => {}
            }
            false
        },
    )
    .await
    .map_err(|e| other(format!("{e:#}")))?;
    match done {
        Some(d) if d.result.is_object() => Ok(d),
        Some(_) => Err(other("the agent finished without the requested result")),
        None => Err(ended(end, said, &tail)),
    }
}

async fn codex(job: AgentJob<'_>) -> Result<Done, Trouble> {
    let a = job.agent;
    let schema = Private::new(&job.tmp, "json", &job.schema.to_string()).map_err(other)?;
    let q = |s: &str| Value::String(s.into()).to_string();
    let mut argv: Vec<String> = ["codex", "exec"].map(String::from).into();
    if job.resume.is_some() {
        argv.push("resume".into())
    }
    argv.extend(
        ["--json", "--skip-git-repo-check", "--ignore-user-config", "--ignore-rules", "--output-schema"]
            .map(String::from),
    );
    argv.push(schema.arg());
    let model = model_name(a, &job.connection);
    if !model.is_empty() {
        argv.extend(["-m".into(), model])
    }
    let roots: Vec<String> = job.walls.open_folders().iter().map(|p| p.to_string_lossy().into_owned()).collect();
    let mut set = vec![
        format!("sandbox_mode={}", if job.write { "\"workspace-write\"" } else { "\"read-only\"" }),
        "approval_policy=\"never\"".into(),
        "project_doc_max_bytes=0".into(),
        "shell_environment_policy.inherit=\"core\"".into(),
        format!("sandbox_workspace_write.network_access={}", a.harness.network == Some(true)),
        format!("sandbox_workspace_write.writable_roots={}", json!(roots)),
    ];
    if let Some(e) = &a.effort {
        set.push(format!("model_reasoning_effort={}", q(e)))
    }
    let mut env = BTreeMap::new();
    if let Some((c, key)) = &job.connection {
        let url = if c.base_url.is_empty() { "https://api.openai.com/v1" } else { &c.base_url };
        set.extend([
            "model_provider=\"weir\"".into(),
            format!("model_providers.weir.name={}", q(&c.name)),
            format!("model_providers.weir.base_url={}", q(url)),
            "model_providers.weir.env_key=\"WEIR_MODEL_KEY\"".into(),
            "model_providers.weir.wire_api=\"responses\"".into(),
        ]);
        if let Some(k) = key {
            env.insert("WEIR_MODEL_KEY".to_string(), k.clone());
        }
    }
    for (name, m) in &a.mcp {
        // Secrets travel in the environment: arguments can be seen by every program.
        for (k, s) in &m.secrets {
            if let Some(v) = job.secrets.get(s) {
                env.insert(k.clone(), v.clone());
            }
        }
        match &m.url {
            Some(u) => {
                set.push(format!("mcp_servers.{name}.url={}", q(u)));
                if let Some(k) = m.secrets.keys().next() {
                    set.push(format!("mcp_servers.{name}.bearer_token_env_var={}", q(k)))
                }
            }
            None => {
                set.push(format!("mcp_servers.{name}.command={}", q(m.command.as_deref().unwrap_or(""))));
                set.push(format!("mcp_servers.{name}.args={}", json!(m.args)));
                set.push(format!("mcp_servers.{name}.env_vars={}", json!(m.secrets.keys().collect::<Vec<_>>())))
            }
        }
        if !m.allow.is_empty() {
            set.push(format!("mcp_servers.{name}.enabled_tools={}", json!(m.allow)))
        }
    }
    for s in set {
        argv.extend(["-c".into(), s])
    }
    if let Some(s) = &job.resume {
        argv.push(s.clone())
    }
    argv.push("-".into());
    let prompt = if job.resume.is_some() { job.prompt.clone() } else { format!("{}\n\n{}", job.system, job.prompt) };
    let (mut last, mut session, mut usage, mut said, mut tail, on) = (None, None, None, None, vec![], job.on);
    let tree = job.walls.tree.canonicalize().unwrap_or_default().to_string_lossy().into_owned();
    let mut running = std::collections::HashSet::new();
    let end = proc::run(
        Job {
            argv,
            dir: job.walls.tree.clone(),
            env,
            stdin: prompt.into_bytes(),
            limit: job.limit,
            track: job.track,
            ..Default::default()
        },
        job.cancel,
        |stream, line| {
            let Some(d) = (stream == Stream::Out).then(|| serde_json::from_str::<Value>(line).ok()).flatten() else {
                // Older versions only know the setting, newer ones warn about it.
                if !line.contains("model_reasoning_effort is deprecated") {
                    keep(&mut tail, line);
                    on(Note::Log(line.into()));
                }
                return false;
            };
            let i = &d["item"];
            match d["type"].as_str().unwrap_or("") {
                "thread.started" => {
                    session = d["thread_id"].as_str().map(str::to_string);
                    if let Some(s) = &session {
                        on(Note::Session(s.clone()))
                    }
                }
                "item.started" if i["type"] == "command_execution" => {
                    running.insert(text_of(&i["id"]));
                    on(Note::Tool { id: text_of(&i["id"]), text: shell_line(i) })
                }
                "item.completed" => match i["type"].as_str().unwrap_or("") {
                    "reasoning" => {
                        if let Some(t) = i["text"].as_str().filter(|t| !t.trim().is_empty()) {
                            on(Note::Think(t.into()))
                        }
                    }
                    "agent_message" => {
                        let t = i["text"].as_str().unwrap_or("");
                        match loose_json(t) {
                            Some(j) => last = Some(j),
                            None => on(Note::Say(t.into())),
                        }
                    }
                    "command_execution" => {
                        if !running.remove(&text_of(&i["id"])) {
                            on(Note::Tool { id: text_of(&i["id"]), text: shell_line(i) })
                        }
                        on(Note::Result {
                            id: text_of(&i["id"]),
                            ok: i["exit_code"].as_i64().unwrap_or(0) == 0 && i["status"] != "failed",
                            text: brief(i["aggregated_output"].as_str().unwrap_or(""), 2000),
                        })
                    }
                    "file_change" => {
                        for c in i["changes"].as_array().into_iter().flatten() {
                            on(Note::tool(format!("Edit {}", short(c["path"].as_str().unwrap_or(""), &tree))))
                        }
                    }
                    "mcp_tool_call" => on(Note::tool(format!(
                        "{} {}",
                        i["server"].as_str().unwrap_or("mcp"),
                        i["tool"].as_str().unwrap_or("")
                    ))),
                    "error" => on(Note::Log(brief(i["message"].as_str().unwrap_or(""), 300))),
                    _ => {}
                },
                "turn.completed" => {
                    usage = Some(d["usage"].clone());
                    return true;
                }
                "turn.failed" | "error" => {
                    said = Some(classify(
                        d["error"]["message"].as_str().or(d["message"].as_str()).unwrap_or("the turn failed"),
                        None,
                    ));
                    return d["type"] == "turn.failed";
                }
                _ => {}
            }
            false
        },
    )
    .await
    .map_err(|e| other(format!("{e:#}")))?;
    match (last, usage) {
        (Some(result), Some(u)) => Ok(Done {
            result,
            session: session.or(job.resume),
            cost_usd: None,
            tokens: u["input_tokens"].as_u64().unwrap_or(0) + u["output_tokens"].as_u64().unwrap_or(0),
            all_turns: true,
        }),
        (None, Some(_)) => Err(other("the agent finished without the requested result")),
        _ => Err(ended(end, said, &tail)),
    }
}

async fn external(job: AgentJob<'_>, x: &Extension) -> Result<Done, Trouble> {
    let on = job.on;
    let params = json!({
        "system": job.system,
        "prompt": job.prompt,
        "schema": job.schema,
        "model": model_name(job.agent, &job.connection),
        "effort": job.agent.effort,
        "dir": job.walls.tree,
        "write": job.write,
        "resume": job.resume,
    });
    let id = at(&job.agent.runner).0.split_once('/').map_or("", |(_, i)| i);
    let mut hear = |v: Value| {
        on(match (v["say"].as_str(), v["tool"].as_str()) {
            (Some(s), _) => Note::Say(s.into()),
            (_, Some(t)) => Note::tool(t.into()),
            _ if v["draft"].is_string() => Note::Draft(text_of(&v["draft"])),
            _ => Note::Log(v["log"].as_str().map_or_else(|| v.to_string(), str::to_string)),
        })
    };
    let r = call(
        x,
        Call {
            method: format!("agent:{id}"),
            params,
            secrets: job.secrets,
            limit: job.limit,
            cancel: job.cancel,
            track: job.track,
            on: &mut hear,
        },
    )
    .await
    .map_err(|e| if e.cancelled { Trouble::Cancelled } else { classify(&e.message, None) })?;
    if !r.result["result"].is_object() {
        return Err(other("the runner gave no `result`"));
    }
    Ok(Done {
        result: r.result["result"].clone(),
        session: r.result["session"].as_str().map(str::to_string),
        cost_usd: r.result["cost_usd"].as_f64(),
        tokens: r.result["tokens"].as_u64().unwrap_or(0),
        ..Default::default()
    })
}

/// Plays prepared answers. Shows the whole flow without a model or a cost.
async fn script(job: AgentJob<'_>, demo: &Value, key: &str) -> Result<Done, Trouble> {
    let (name, turn) = key.rsplit_once('#').unwrap_or((key, "0"));
    let turns = demo[name].as_array().ok_or_else(|| other(format!("the demo has no answer for `{name}`")))?;
    let t = &turns[turn.parse::<usize>().unwrap_or(0).min(turns.len().saturating_sub(1))];
    let total = if std::env::var_os("WEIR_DEMO_FAST").is_some() { 0 } else { t["ms"].as_u64().unwrap_or(0) };
    let lines: Vec<_> = t["say"].as_array().cloned().unwrap_or_default();
    for l in &lines {
        let s = l.as_str().unwrap_or("");
        (job.on)(if let Some(x) = s.strip_prefix("> ") { Note::tool(x.into()) } else { Note::Say(s.into()) });
        let pause = Duration::from_millis(total / lines.len().max(1) as u64);
        tokio::select! {
            _ = job.cancel.cancelled() => return Err(Trouble::Cancelled),
            _ = tokio::time::sleep(pause) => {}
        }
    }
    if lines.is_empty() && total > 0 {
        tokio::select! {
            _ = job.cancel.cancelled() => return Err(Trouble::Cancelled),
            _ = tokio::time::sleep(Duration::from_millis(total)) => {}
        }
    }
    if let Some(e) = t["error"].as_str() {
        return Err(classify(e, None));
    }
    if let (true, Some(reply)) = (job.live, t["result"]["reply"].as_str()) {
        // Word by word, the way a model writes.
        let ends: Vec<usize> = reply.char_indices().filter(|(_, c)| c.is_whitespace()).map(|(i, _)| i).collect();
        for i in ends {
            (job.on)(Note::Draft(reply[..i].into()));
            let pause = Duration::from_millis(if total == 0 { 0 } else { 35 });
            tokio::select! {
                _ = job.cancel.cancelled() => return Err(Trouble::Cancelled),
                _ = tokio::time::sleep(pause) => {}
            }
        }
    }
    for (p, body) in t["write"].as_object().into_iter().flatten() {
        let f = job.walls.tree.join(p);
        if body.is_null() {
            let _ = std::fs::remove_file(&f);
            continue;
        }
        if let Some(d) = f.parent() {
            let _ = std::fs::create_dir_all(d);
        }
        std::fs::write(&f, body.as_str().unwrap_or("")).map_err(other)?;
    }
    Ok(Done {
        result: t["result"].clone(),
        session: Some(format!("demo-{name}")),
        cost_usd: t["cost_usd"].as_f64(),
        tokens: t["tokens"].as_u64().unwrap_or(0),
        ..Default::default()
    })
}

fn text_of(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Array(a) => {
            a.iter().map(|x| x["text"].as_str().unwrap_or("").to_string()).collect::<Vec<_>>().join("\n")
        }
        Value::Null => String::new(),
        o => o.to_string(),
    }
}
fn short<'a>(path: &'a str, tree: &str) -> &'a str {
    path.strip_prefix(tree).map_or(path, |p| p.trim_start_matches('/'))
}
fn shell_line(item: &Value) -> String {
    let all = item["command"].as_str().unwrap_or("");
    // Codex wraps every command in a shell, which says nothing to a reader.
    let bare =
        ["/bin/zsh -lc ", "/bin/zsh -c ", "/bin/bash -lc ", "/bin/bash -c "].iter().find_map(|p| all.strip_prefix(p));
    let line = bare.unwrap_or(all);
    let quote = bare.and_then(|b| ["'", "\""].into_iter().find(|q| b.len() > 1 && b.starts_with(q) && b.ends_with(q)));
    format!("$ {}", brief(quote.map_or(line, |_| &line[1..line.len() - 1]), 200))
}
fn tool_line(name: &str, input: &Value, tree: &str) -> String {
    let what = ["command", "file_path", "path", "pattern", "url", "query", "description"]
        .iter()
        .find_map(|k| input[*k].as_str())
        .unwrap_or("");
    let what = short(what, tree);
    if name == "Bash" { format!("$ {}", brief(what, 200)) } else { format!("{name} {}", brief(what, 200)) }
}
/// JSON from a model that may have wrapped it in a code fence.
fn loose_json(s: &str) -> Option<Value> {
    let t = s.trim().trim_start_matches("```json").trim_start_matches("```").trim_end_matches("```").trim();
    if !t.starts_with('{') {
        return None;
    }
    serde_json::from_str(t).ok()
}

/// The text under `key` in JSON that is still being written, up to the last whole character.
fn so_far(json: &str, key: &str) -> Option<String> {
    // Inside a text the quotes are escaped, so this only finds the key itself.
    let rest = json.split_once(&format!("\"{key}\""))?.1.trim_start().strip_prefix(':')?.trim_start();
    let rest = rest.strip_prefix('"')?;
    let (mut end, mut chars) = (0, rest.char_indices());
    while let Some((i, c)) = chars.next() {
        match c {
            '"' => return serde_json::from_str(&format!("\"{}\"", &rest[..i])).ok(),
            '\\' => match chars.next() {
                Some((_, 'u')) => {
                    let Some((j, _)) = chars.nth(3) else { break };
                    end = j + 1
                }
                Some((j, _)) => end = j + 1,
                None => break,
            },
            _ => end = i + c.len_utf8(),
        }
    }
    let whole = |s: &str| serde_json::from_str::<String>(&format!("\"{s}\"")).ok();
    // Half of a character that takes two escapes is left for later.
    whole(&rest[..end]).or_else(|| whole(&rest[..rest[..end].rfind("\\u")?]))
}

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

/// How to bring a tool up to date, which depends on where it came from.
pub fn update_command(runner: &str) -> &'static str {
    let codex = runner == "codex";
    let at = proc::which(if codex { "codex" } else { "claude" }).and_then(|p| p.canonicalize().ok());
    let brew = at.is_some_and(|p| p.components().any(|c| c.as_os_str() == "Caskroom"));
    match (codex, brew) {
        (true, true) => "brew upgrade --cask codex",
        (true, false) => "npm install -g @openai/codex@latest",
        (false, true) => "brew upgrade --cask claude-code",
        (false, false) => "claude update",
    }
}

/// Whether a command line tool is there and signed in, without spending anything.
pub async fn probe(runner: &str) -> Value {
    let (bin, auth, tested): (&str, &[&str], &str) = if runner == "codex" {
        ("codex", &["login", "status"], TESTED_CODEX)
    } else {
        ("claude", &["auth", "status"], TESTED_CLAUDE)
    };
    if proc::which(bin).is_none() {
        return json!({"installed": false, "tested": tested});
    }
    let ask = async |args: &[&str]| {
        let mut out = String::new();
        let argv = std::iter::once(bin.to_string()).chain(args.iter().map(|s| s.to_string())).collect();
        let end = proc::run(
            Job { argv, dir: std::env::temp_dir(), limit: Duration::from_secs(15), ..Default::default() },
            &CancellationToken::new(),
            |_, l| {
                out.push_str(l);
                out.push('\n');
                false
            },
        )
        .await;
        (matches!(end, Ok(End::Exit(0))), out)
    };
    let (v, a) = (ask(&["--version"]).await.1, ask(auth).await);
    let version =
        v.split(|c: char| !(c.is_ascii_digit() || c == '.')).find(|s| s.contains('.')).unwrap_or("").to_string();
    let old = {
        let n = |s: &str| s.split('.').map(|x| x.parse::<u32>().unwrap_or(0)).collect::<Vec<_>>();
        n(&version) < n(tested)
    };
    let signed_in = a.0 && !a.1.contains("\"loggedIn\": false");
    json!({
        "installed": true,
        "version": version,
        "tested": tested,
        "old": old,
        "signed_in": signed_in,
        "update": update_command(runner),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn troubles_are_told_apart() {
        assert!(matches!(
            classify("Failed to authenticate. API Error: 401 OAuth access token is invalid.", Some(401)),
            Trouble::SignIn(_)
        ));
        assert!(matches!(
            classify("The 'gpt-6.2' model is not supported when using Codex with a ChatGPT account.", None),
            Trouble::Model(_)
        ));
        assert_eq!(classify("No conversation found with session ID: x", None), Trouble::SessionGone);
        let used = "You\u{2019}ve hit your usage limit. Upgrade to Pro or try again at 11:44 AM.";
        assert!(matches!(classify(used, None), Trouble::Quota(m) if m.contains("11:44 AM")));
        assert_eq!(classify("error_max_budget_usd ", None), Trouble::Budget);
        assert!(matches!(classify("boom", None), Trouble::Other(_)));
    }

    #[test]
    fn a_command_is_shown_without_the_shell_around_it() {
        let line = |c: &str| shell_line(&json!({"command": c}));
        assert_eq!(line("/bin/zsh -lc 'ls -a; cat x'"), "$ ls -a; cat x");
        assert_eq!(line("/bin/zsh -lc \"echo 'a'\""), "$ echo 'a'");
        assert_eq!(line("/bin/zsh -lc ls"), "$ ls");
        assert_eq!(line("'a' and 'b'"), "$ 'a' and 'b'");
    }

    #[test]
    fn a_text_can_be_read_while_it_is_written() {
        let all = r#"{"reply": "첫 줄\n\"둘\" \ud83d\ude00 끝", "edits": [], "task": ""}"#;
        let mut last = String::new();
        for (i, _) in all.char_indices() {
            let Some(t) = so_far(&all[..i], "reply") else { continue };
            assert!(t.starts_with(&last), "{t:?} after {last:?}");
            last = t
        }
        assert_eq!(last, "첫 줄\n\"둘\" 😀 끝");
        assert_eq!(so_far(r#"{"task": "say \"reply\": \"no\"", "reply": "yes"#, "reply").unwrap(), "yes");
        assert!(so_far(r#"{"reply"#, "reply").is_none());
    }

    #[test]
    fn json_is_found_in_a_fence_but_not_in_prose() {
        assert_eq!(loose_json("```json\n{\"a\":1}\n```").unwrap()["a"], 1);
        assert!(loose_json("I will check {this}").is_none());
    }
}

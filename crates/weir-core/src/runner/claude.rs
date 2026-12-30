//! Claude Code.

use std::collections::BTreeMap;

use serde_json::{Value, json};

use super::cli::{Cli, Launch, Private};
use super::text::{brief, loose_json, so_far, text_of, tool_line};
use super::trouble::{classify, other};
use super::{AgentJob, Done, Note, Trouble};

/// How often a sign-in or a key may be refused before a person is told.
const REFUSED: i64 = 2;

#[derive(Default)]
pub(super) struct ClaudeCode {
    tree: String,
    session: Option<String>,
    /// The answer as far as it is written, and which block of the message it is.
    draft: String,
    drafting: Option<i64>,
    outcome: Option<Result<Done, Trouble>>,
}

impl Cli for ClaudeCode {
    fn launch(job: &AgentJob<'_>) -> Result<(Self, Launch), Trouble> {
        let a = job.agent;
        let tree = job.walls.tree.canonicalize().map_err(other)?.to_string_lossy().into_owned();
        let mut tools: Vec<&str> = vec!["Read", "Grep", "Glob"];
        // `Read` also says where Grep and Glob may look.
        let along = job.walls.along.iter().map(|p| Ok(p.canonicalize().map_err(other)?.to_string_lossy().into_owned()));
        let trees: Vec<String> = std::iter::once(Ok(tree.clone())).chain(along).collect::<Result<_, Trouble>>()?;
        let mut allow: Vec<String> = trees.iter().map(|t| format!("Read(/{t}/**)")).collect();
        if job.write {
            tools.extend(["Edit", "Write", "Bash"]);
            allow.extend(trees.iter().flat_map(|t| [format!("Edit(/{t}/**)"), format!("Write(/{t}/**)")]));
            allow.push("Bash".into())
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
        let mcp = Private::json(&job.tmp, &json!({"mcpServers": servers}))?;
        let settings = Private::json(&job.tmp, &job.walls.claude(job.write, a.harness.network == Some(true)))?;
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
        argv.extend([
            "--append-system-prompt".into(),
            job.system.clone(),
            "--json-schema".into(),
            job.schema.to_string(),
        ]);
        let model = job.access.model(&a.model);
        if !model.is_empty() {
            argv.extend(["--model".into(), model.into()])
        }
        if let Some(e) = &a.effort {
            argv.extend(["--effort".into(), e.clone()])
        }
        for dir in &trees[1..] {
            argv.extend(["--add-dir".into(), dir.clone()])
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
        let mut env: BTreeMap<String, String> =
            [("CLAUDE_CODE_SUBPROCESS_ENV_SCRUB", "1"), ("DISABLE_AUTOUPDATER", "1")]
                .map(|(k, v)| (k.into(), v.into()))
                .into();
        if !job.write {
            // It looks at Git's state when it starts. That must not lock the index of a checkout somebody else writes in.
            env.insert("GIT_OPTIONAL_LOCKS".into(), "0".into());
        }
        if let Some(e) = job.access.endpoint() {
            env.insert("ANTHROPIC_API_KEY".into(), e.key.into());
            if let Some(url) = e.url {
                env.insert("ANTHROPIC_BASE_URL".into(), url.into());
            }
        }
        let start = Launch { argv, env, stdin: job.prompt.clone(), files: vec![mcp, settings] };
        Ok((ClaudeCode { tree, ..Default::default() }, start))
    }

    fn hear(&mut self, said: &Value, on: &mut dyn FnMut(Note)) -> bool {
        if let Some(s) = said["session_id"].as_str().filter(|s| self.session.as_deref() != Some(*s)) {
            self.session = Some(s.into());
            on(Note::Session(s.into()))
        }
        match said["type"].as_str().unwrap_or("") {
            "system" if said["subtype"] == "api_retry" => {
                let (status, tries) = (said["error_status"].as_i64(), said["attempt"].as_i64().unwrap_or(0));
                let why = format!("{} {}", status.unwrap_or(0), text_of(&said["error"]).replace('_', " "));
                on(Note::Log(format!("The model could not be reached ({}). Trying again.", why.trim())));
                // It goes on for minutes. A sign-in that has only run out is renewed after the first try.
                if tries > REFUSED && matches!(status, Some(401 | 403)) {
                    self.outcome = Some(Err(classify(&why, status)));
                    return true;
                }
            }
            // The answer is the input of a tool, so its text arrives as pieces of JSON.
            "stream_event" => {
                let (e, at) = (&said["event"], said["event"]["index"].as_i64());
                match e["type"].as_str().unwrap_or("") {
                    "content_block_start" if e["content_block"]["name"] == "StructuredOutput" => {
                        self.draft.clear();
                        self.drafting = at
                    }
                    "content_block_delta" if at.is_some() && at == self.drafting => {
                        self.draft += e["delta"]["partial_json"].as_str().unwrap_or("");
                        if let Some(t) = so_far(&self.draft, "reply").filter(|t| !t.is_empty()) {
                            on(Note::Draft(t))
                        }
                    }
                    "content_block_stop" if at == self.drafting => self.drafting = None,
                    _ => {}
                }
            }
            "assistant" => {
                for c in said["message"]["content"].as_array().into_iter().flatten() {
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
                            text: tool_line(c["name"].as_str().unwrap_or("tool"), &c["input"], &self.tree),
                        }),
                        _ => {}
                    }
                }
            }
            "user" => {
                for c in said["message"]["content"].as_array().into_iter().flatten() {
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
                let usage = &said["usage"];
                let tokens =
                    ["input_tokens", "output_tokens", "cache_creation_input_tokens", "cache_read_input_tokens"]
                        .iter()
                        .filter_map(|k| usage[*k].as_u64())
                        .sum();
                if said["is_error"] == true || said["subtype"].as_str().is_some_and(|s| s.starts_with("error")) {
                    let m = said["result"]
                        .as_str()
                        .map(str::to_string)
                        .or_else(|| {
                            said["errors"].as_array().map(|e| e.iter().map(text_of).collect::<Vec<_>>().join("; "))
                        })
                        .unwrap_or_default();
                    self.outcome = Some(Err(classify(
                        &format!("{} {m}", said["subtype"].as_str().filter(|s| *s != "success").unwrap_or("")),
                        said["api_error_status"].as_i64(),
                    )));
                } else {
                    let result = if said["structured_output"].is_object() {
                        said["structured_output"].clone()
                    } else {
                        said["result"].as_str().and_then(loose_json).unwrap_or(Value::Null)
                    };
                    self.outcome = Some(Ok(Done {
                        result,
                        session: self.session.clone(),
                        cost_usd: said["total_cost_usd"].as_f64(),
                        tokens,
                        ..Default::default()
                    }));
                }
                return true;
            }
            _ => {}
        }
        false
    }

    fn outcome(self) -> Option<Result<Done, Trouble>> {
        self.outcome
    }
}

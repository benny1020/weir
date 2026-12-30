//! Codex.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Mutex, OnceLock};
use std::time::SystemTime;

use serde_json::{Value, json};

use super::cli::{Cli, Launch, Private};
use super::text::{brief, loose_json, shell_line, short, text_of};
use super::trouble::classify;
use super::{AgentJob, Done, Note, Trouble};
use crate::proc::{path_var, which};
use crate::sandbox::Room;

#[derive(Default)]
pub(super) struct Codex {
    tree: String,
    session: Option<String>,
    /// Commands that have been told of and have not ended.
    running: HashSet<String>,
    answer: Value,
    /// Said once, when a turn has come to its end.
    used: Option<Value>,
    failed: Option<Trouble>,
}

/// Whether the Codex on this computer can close folders for reading. Those from before that ignore what they are told, so
/// it is tried out, once for each program.
pub fn closes_folders() -> bool {
    type Seen = HashMap<(PathBuf, Option<SystemTime>), bool>;
    static SEEN: OnceLock<Mutex<Seen>> = OnceLock::new();
    let Some(bin) = which("codex") else { return false };
    let made = std::fs::metadata(&bin).and_then(|m| m.modified()).ok();
    let mut seen = SEEN.get_or_init(Default::default).lock().unwrap_or_else(|e| e.into_inner());
    *seen.entry((bin.clone(), made)).or_insert_with(|| tried(&bin).unwrap_or(false))
}
fn tried(bin: &Path) -> std::io::Result<bool> {
    let dir = std::env::temp_dir().canonicalize()?.join(format!("weir-{}", uuid::Uuid::now_v7()));
    std::fs::create_dir_all(dir.join("closed"))?;
    std::fs::write(dir.join("open"), "")?;
    std::fs::write(dir.join("closed/file"), "")?;
    let reads = |file: &str| {
        let table = json!(dir.join("closed"));
        let mut cmd = Command::new(bin);
        cmd.args(["sandbox", "-c", "default_permissions=\"weir\"", "-c"])
            .arg(format!("permissions.weir.filesystem={{\":root\"=\"read\",{table}=\"none\"}}"))
            .args(["--", "/bin/cat"])
            .arg(dir.join(file));
        let cmd = cmd.env("PATH", path_var()).current_dir(&dir).stdin(Stdio::null()).output();
        cmd.map(|o| o.status.success())
    };
    let can = reads("open")? && !reads("closed/file")?;
    let _ = std::fs::remove_dir_all(dir);
    Ok(can)
}

impl Cli for Codex {
    fn launch(job: &AgentJob<'_>) -> Result<(Self, Launch), Trouble> {
        let a = job.agent;
        let schema = Private::json(&job.tmp, &job.schema)?;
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
        let model = job.access.model(&a.model);
        if !model.is_empty() {
            argv.extend(["-m".into(), model.into()])
        }
        let online = a.harness.network == Some(true);
        let mut set = vec![
            "approval_policy=\"never\"".into(),
            "project_doc_max_bytes=0".into(),
            "shell_environment_policy.inherit=\"core\"".into(),
            format!("shell_environment_policy.set={{WEIR_RUN=\"{}\"}}", job.walls.room.as_ref().map_or(0, |r| r.run)),
        ];
        if closes_folders() {
            let table = job.walls.table(job.write);
            let one = |(path, how): (&String, &Value)| format!("{}={how}", q(if path == "/" { ":root" } else { path }));
            let table: Vec<String> = table.as_object().into_iter().flatten().map(one).collect();
            set.extend([
                "default_permissions=\"weir\"".into(),
                format!("permissions.weir.filesystem={{{}}}", table.join(",")),
                // All or nothing. Codex could open only the ports of this computer, but then it throws away what a command
                // has printed as soon as anything in it asks for an address outside, and a look for updates is enough.
                format!("permissions.weir.network={{enabled={online}}}"),
            ])
        } else {
            let along = job.walls.along.iter().filter(|_| job.write).cloned();
            let roots = job.walls.open_folders().into_iter().chain(job.walls.room.iter().map(Room::path)).chain(along);
            let roots: Vec<String> = roots.map(|p| p.to_string_lossy().into_owned()).collect();
            set.extend([
                format!("sandbox_mode={}", if job.write { "\"workspace-write\"" } else { "\"read-only\"" }),
                format!("sandbox_workspace_write.network_access={online}"),
                format!("sandbox_workspace_write.writable_roots={}", json!(roots)),
            ])
        }
        if let Some(e) = &a.effort {
            set.push(format!("model_reasoning_effort={}", q(e)))
        }
        let mut env = BTreeMap::<String, String>::new();
        if let Some(e) = job.access.endpoint() {
            set.extend([
                "model_provider=\"weir\"".into(),
                format!("model_providers.weir.name={}", q(e.name)),
                format!("model_providers.weir.base_url={}", q(e.url.unwrap_or("https://api.openai.com/v1"))),
                "model_providers.weir.env_key=\"WEIR_MODEL_KEY\"".into(),
                "model_providers.weir.wire_api=\"responses\"".into(),
            ]);
            env.insert("WEIR_MODEL_KEY".into(), e.key.into());
        }
        for (name, m) in &a.mcp {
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
        // It has no place of its own for the instructions of an agent.
        let stdin = if job.resume.is_some() { job.prompt.clone() } else { format!("{}\n\n{}", job.system, job.prompt) };
        let tree = job.walls.tree.canonicalize().unwrap_or_default().to_string_lossy().into_owned();
        let codex = Codex { tree, session: job.resume.clone(), ..Default::default() };
        Ok((codex, Launch { argv, env, stdin, files: vec![schema] }))
    }

    fn hear(&mut self, said: &Value, on: &mut dyn FnMut(Note)) -> bool {
        let i = &said["item"];
        match said["type"].as_str().unwrap_or("") {
            "thread.started" => {
                if let Some(s) = said["thread_id"].as_str() {
                    self.session = Some(s.into());
                    on(Note::Session(s.into()))
                }
            }
            "item.started" if i["type"] == "command_execution" => {
                self.running.insert(text_of(&i["id"]));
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
                        Some(j) => self.answer = j,
                        None => on(Note::Say(t.into())),
                    }
                }
                "command_execution" => {
                    if !self.running.remove(&text_of(&i["id"])) {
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
                        on(Note::tool(format!("Edit {}", short(c["path"].as_str().unwrap_or(""), &self.tree))))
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
                self.used = Some(said["usage"].clone());
                return true;
            }
            "turn.failed" | "error" => {
                self.failed = Some(classify(
                    said["error"]["message"].as_str().or(said["message"].as_str()).unwrap_or("the turn failed"),
                    None,
                ));
                return said["type"] == "turn.failed";
            }
            _ => {}
        }
        false
    }

    fn outcome(self) -> Option<Result<Done, Trouble>> {
        let Some(used) = self.used else { return self.failed.map(Err) };
        Some(Ok(Done {
            result: self.answer,
            session: self.session,
            tokens: ["input_tokens", "output_tokens"].iter().filter_map(|k| used[*k].as_u64()).sum(),
            all_turns: true,
            ..Default::default()
        }))
    }

    /// Older versions only know the setting for the effort, newer ones warn about it.
    fn noise(line: &str) -> bool {
        line.contains("model_reasoning_effort is deprecated")
    }
}

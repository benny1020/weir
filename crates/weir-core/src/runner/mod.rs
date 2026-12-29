//! Running an agent: Claude Code, Codex, the demo script, or an extension.
//!
//! Each runner takes the same job and gives back the same result, so a step does not care which one did the work.
//! One more command line tool is a type that implements [`cli::Cli`], a line in [`tools::TOOLS`] and one in [`run`].

mod answer;
mod claude;
mod cli;
mod codex;
mod demo;
mod external;
mod text;
pub mod tools;
mod trouble;

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::Duration;

use serde_json::Value;
use tokio_util::sync::CancellationToken;

pub use answer::{chat_schema, schema};
pub use trouble::Trouble;

use crate::access::Access;
use crate::ext::Extension;
use crate::model::{Agent, Obj};
use crate::proc::Track;
use crate::sandbox::Walls;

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
    /// How it reaches its model.
    pub access: &'a dyn Access,
    /// Secrets the agent's MCP servers name.
    pub secrets: BTreeMap<String, String>,
    /// What is filled in for the extension, when one runs the agent.
    pub settings: Obj,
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

pub async fn run(job: AgentJob<'_>, ext: Option<&Extension>, demo: &Value, key: &str) -> Result<Done, Trouble> {
    job.access.ready().map_err(Trouble::SignIn)?;
    match (job.agent.runner.as_str(), ext) {
        ("claude-code", _) => cli::run::<claude::ClaudeCode>(job).await,
        ("codex", _) => cli::run::<codex::Codex>(job).await,
        ("demo", _) => demo::run(job, demo, key).await,
        (_, Some(x)) => external::run(job, x).await,
        (name, None) => Err(trouble::other(format!("runner `{name}` is not installed"))),
    }
}

//! A command line tool as a runner: it is started once for each turn and says what it does in lines of JSON.

use std::collections::BTreeMap;
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};

use serde_json::Value;

use super::text::brief;
use super::trouble::{classify, other};
use super::{AgentJob, Done, Note, Trouble};
use crate::proc::{self, End, Job, Stream};
use crate::sandbox::Room;

/// What to start for a job.
#[derive(Default)]
pub(super) struct Launch {
    pub argv: Vec<String>,
    /// Secrets travel here: arguments can be seen by every program.
    pub env: BTreeMap<String, String>,
    pub stdin: String,
    /// Files it reads, kept until it has ended.
    pub files: Vec<Private>,
}

pub(super) trait Cli: Sized {
    fn launch(job: &AgentJob<'_>) -> Result<(Self, Launch), Trouble>;
    /// One thing it says. True when that was the last one.
    fn hear(&mut self, said: &Value, on: &mut dyn FnMut(Note)) -> bool;
    /// What came of it, or nothing when it ended without a word about that.
    fn outcome(self) -> Option<Result<Done, Trouble>>;
    /// A line that is not JSON and means nothing to anybody.
    fn noise(_line: &str) -> bool {
        false
    }
}

pub(super) async fn run<T: Cli + Send>(job: AgentJob<'_>) -> Result<Done, Trouble> {
    let (mut tool, start) = T::launch(&job)?;
    let (mut tail, on) = (Tail::default(), job.on);
    let work = Job {
        argv: start.argv,
        dir: job.walls.tree.clone(),
        env: job.walls.room.iter().flat_map(Room::env).chain(start.env).collect(),
        stdin: start.stdin.into_bytes(),
        limit: job.limit,
        track: job.track,
        ..Default::default()
    };
    let end = proc::run(work, job.cancel, |stream, line| {
        let said = (stream == Stream::Out).then(|| serde_json::from_str::<Value>(line).ok()).flatten();
        match said {
            Some(said) => tool.hear(&said, &mut *on),
            None if T::noise(line) => false,
            None => {
                tail.keep(line);
                on(Note::Log(line.into()));
                false
            }
        }
    })
    .await
    .map_err(|e| other(format!("{e:#}")))?;
    drop(start.files);
    match (tool.outcome(), end) {
        (Some(Ok(done)), _) if done.result.is_object() => Ok(done),
        (Some(Ok(_)), _) => Err(other("the agent finished without the requested result")),
        (_, End::Cancelled) => Err(Trouble::Cancelled),
        (_, End::Timeout) => Err(Trouble::Timeout),
        (Some(Err(t)), _) => Err(t),
        (None, End::Exit(code)) => Err(tail.trouble(code)),
    }
}

/// The last lines, for when the tool ends without saying why.
#[derive(Default)]
struct Tail(Vec<String>);
impl Tail {
    fn keep(&mut self, line: &str) {
        if !line.trim().is_empty() {
            if self.0.len() == 8 {
                self.0.remove(0);
            }
            self.0.push(brief(line, 400));
        }
    }
    fn trouble(&self, code: i32) -> Trouble {
        if self.0.is_empty() {
            return other(format!("ended with code {code} and gave no result"));
        }
        classify(&self.0.join("\n"), None)
    }
}

/// A file only this user can read, removed when dropped.
pub(super) struct Private(PathBuf);
impl Private {
    pub(super) fn json(dir: &Path, body: &Value) -> Result<Self, Trouble> {
        Self::write(dir, &body.to_string()).map_err(other)
    }
    fn write(dir: &Path, body: &str) -> anyhow::Result<Self> {
        std::fs::create_dir_all(dir)?;
        let p = dir.join(format!("{}.json", uuid::Uuid::now_v7()));
        std::io::Write::write_all(
            &mut std::fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(&p)?,
            body.as_bytes(),
        )?;
        Ok(Private(p))
    }
    pub(super) fn arg(&self) -> String {
        self.0.to_string_lossy().into_owned()
    }
}
impl Drop for Private {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

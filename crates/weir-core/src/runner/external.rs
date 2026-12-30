//! A runner that somebody wrote as an extension.

use serde_json::{Value, json};

use super::text::text_of;
use super::trouble::{classify, other};
use super::{AgentJob, Done, Note, Trouble};
use crate::ext::{Call, Extension, call};
use crate::model::at;

pub(super) async fn run(job: AgentJob<'_>, x: &Extension) -> Result<Done, Trouble> {
    let on = job.on;
    let params = json!({
        "system": job.system,
        "prompt": job.prompt,
        "schema": job.schema,
        "model": job.access.model(&job.agent.model),
        "effort": job.agent.effort,
        "dir": job.walls.tree,
        "along": job.walls.along,
        "write": job.write,
        "resume": job.resume,
        "settings": job.settings,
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

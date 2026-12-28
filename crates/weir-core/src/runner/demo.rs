//! The demo: prepared answers, so that the whole flow can be seen without a model or a cost.

use std::time::Duration;

use serde_json::Value;

use super::trouble::{classify, other};
use super::{AgentJob, Done, Note, Trouble};

pub(super) async fn run(job: AgentJob<'_>, demo: &Value, key: &str) -> Result<Done, Trouble> {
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

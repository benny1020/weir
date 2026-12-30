//! What starts runs: schedules, extensions that are asked every few minutes, and webhooks.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context as _, Result, bail};
use rusqlite::{Transaction, params};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use tokio_util::sync::CancellationToken;

use crate::check::{SOONEST, duration};
use crate::engine::{Core, Ready, State};
use crate::expr::{self, text};
use crate::ext::{Call, Emit, call, split};
use crate::model::*;
use crate::secrets::refused;
use crate::store::{after, now, stamp};
use crate::ws::Snapshot;

/// The same trigger with the same settings keeps its place. Other settings start fresh.
pub fn key(t: &Trigger) -> String {
    let h = Sha256::digest(json!([t.uses, t.with]).to_string());
    format!("{}#{}", at(&t.uses).0, h[..6].iter().map(|b| format!("{b:02x}")).collect::<String>())
}

pub struct NewRun<'a> {
    pub snap: &'a Snapshot,
    pub number: i64,
    pub source: &'a str,
    pub title: String,
    pub inputs: Value,
    pub event: Value,
    pub test: bool,
}

pub fn queue(t: &Transaction, n: &NewRun) -> Result<i64> {
    let title = n.title.lines().next().unwrap_or("").trim().chars().take(120).collect::<String>();
    if title.is_empty() {
        bail!("give the work a title or a request")
    }
    let st = State { event: n.event.clone(), ..Default::default() };
    let along: Vec<&String> = n.snap.along.iter().map(|a| &a.id).collect();
    t.execute(
        "INSERT INTO runs(pipeline, number, title, status, source, inputs, state, snapshot, repository, test, \
         created_at, along) VALUES(?1, ?2, ?3, 'queued', ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
        params![
            n.snap.id,
            n.number,
            title,
            n.source,
            n.inputs.to_string(),
            serde_json::to_string(&st)?,
            serde_json::to_string(n.snap)?,
            n.snap.repository_id,
            n.test,
            now(),
            (!along.is_empty()).then(|| json!(along).to_string())
        ],
    )?;
    Ok(t.last_insert_rowid())
}

impl Core {
    /// Settings of the type `secret` hold a name. The extension gets the value, if it may have it.
    pub(crate) fn with_secrets(
        &self,
        extension: &str,
        cfg: Obj,
        fields: &std::collections::BTreeMap<String, Field>,
    ) -> Result<Value> {
        let mut config = Value::Object(cfg);
        for k in fields.iter().filter(|(_, f)| f.kind == "secret").map(|(k, _)| k) {
            let Some(name) = config[k].as_str() else { continue };
            if let Some(why) = refused(name, Some(extension)) {
                bail!("{why}")
            }
            if let Some(v) = self.secrets.get(name) {
                config[k] = v.into()
            }
        }
        Ok(config)
    }

    /// What is deployed now, with its numbers. This is asked twice a second and a deployment never changes, so each
    /// one is read only once.
    fn deployed(&self) -> Result<Vec<(Arc<Snapshot>, i64)>> {
        let now = self.db.rows(
            "SELECT pipeline, number FROM deployments d WHERE active = 1 AND number = (SELECT max(number) \
             FROM deployments x WHERE x.pipeline = d.pipeline)",
            [],
        )?;
        let mut known = self.deployed.lock().unwrap_or_else(|e| e.into_inner());
        let mut still = HashMap::new();
        for d in now {
            let key = (text(&d["pipeline"]), d["number"].as_i64().unwrap_or(0));
            let snap = match known.remove(&key) {
                Some(s) => s,
                None => {
                    let row = self.db.row(
                        "SELECT snapshot FROM deployments WHERE pipeline = ?1 AND number = ?2",
                        params![key.0, key.1],
                    )?;
                    Arc::new(serde_json::from_value(row.context("a deployment is gone")?["snapshot"].take())?)
                }
            };
            still.insert(key, snap);
        }
        *known = still;
        Ok(known.iter().map(|((_, number), snap)| (snap.clone(), *number)).collect())
    }

    /// Ask whatever is due. Each one on its own, so that a slow service holds nothing else up.
    pub(crate) fn triggers(self: &Arc<Self>) -> Result<()> {
        for (snap, number) in self.deployed()? {
            for t in &snap.pipeline.triggers {
                if t.uses == "core/manual" {
                    continue;
                }
                let k = key(t);
                let row =
                    self.db.row("SELECT * FROM triggers WHERE pipeline = ?1 AND trigger = ?2", params![snap.id, k])?;
                if row.as_ref().and_then(|r| r["next_at"].as_str()).is_some_and(|n| n > now().as_str()) {
                    continue;
                }
                let me = format!("{}\n{k}", snap.id);
                if !self.asking.lock().unwrap_or_else(|e| e.into_inner()).insert(me.clone()) {
                    continue;
                }
                let (core, snap, t) = (self.clone(), snap.clone(), t.clone());
                tokio::spawn(async move {
                    let look = async {
                        let snap = core.ws.at_host((*snap).clone())?;
                        if t.uses == "core/schedule" {
                            core.scheduled(&snap, number, &t, &k, row.as_ref())
                        } else {
                            core.poll(&snap, number, &t, &k, row.as_ref()).await
                        }
                    };
                    let r = look.await;
                    let times = {
                        let mut failing = core.failing.lock().unwrap_or_else(|e| e.into_inner());
                        let n = if r.is_err() { failing.get(&me).map_or(1, |n| n + 1) } else { 0 };
                        failing.insert(me.clone(), n);
                        n
                    };
                    // A network that was gone for a moment is no news. An expired token is, and nothing else would say
                    // so: no run starts, and that looks like a quiet day.
                    if times == 3 {
                        core.say(json!({
                            "type": "notify", "kind": "trigger", "title": snap.pipeline.name, "pipeline": snap.id
                        }))
                    }
                    if let Err(e) = r {
                        // Keep trying, but not every second.
                        let _ = core.db.exec(
                            "INSERT INTO triggers(pipeline, trigger, error, next_at, last_at) \
                             VALUES(?1, ?2, ?3, ?4, ?5) ON CONFLICT(pipeline, trigger) \
                             DO UPDATE SET error = ?3, next_at = ?4, last_at = ?5",
                            params![snap.id, k, format!("{e:#}"), after(chrono::Duration::minutes(2)), now()],
                        );
                        core.say(json!({"type": "trigger", "pipeline": snap.id}));
                    }
                    core.asking.lock().unwrap_or_else(|e| e.into_inner()).remove(&me);
                });
            }
        }
        Ok(())
    }

    fn scheduled(&self, snap: &Snapshot, number: i64, t: &Trigger, k: &str, row: Option<&Value>) -> Result<()> {
        let cron: croner::Cron = text(&t.with["cron"]).parse().map_err(|e| anyhow::anyhow!("{e}"))?;
        let next = stamp(
            cron.find_next_occurrence(&chrono::Local::now(), false)
                .map_err(|e| anyhow::anyhow!("{e}"))?
                .with_timezone(&chrono::Utc),
        );
        // However many times it was missed while the app was closed, it runs once.
        let due = row.and_then(|r| r["next_at"].as_str());
        self.db.tx(|tx| {
            if let Some(d) = due {
                self.enter(tx, snap, number, t, k, &[Emit { id: d.into(), data: json!({"scheduled_at": d}) }], false)?;
            }
            tx.execute(
                "INSERT INTO triggers(pipeline, trigger, next_at, last_at, primed) VALUES(?1, ?2, ?3, ?4, 1) ON \
                 CONFLICT(pipeline, trigger) DO UPDATE SET next_at = ?3, last_at = ?4, error = NULL",
                params![snap.id, k, next, now()],
            )
            .map(drop)
            .map_err(Into::into)
        })
    }

    async fn poll(
        self: &Arc<Self>,
        snap: &Snapshot,
        number: i64,
        t: &Trigger,
        k: &str,
        row: Option<&Value>,
    ) -> Result<()> {
        let (name, id) = split(&t.uses).context("bad trigger")?;
        let x = self.ws.extension(name, snap.ext.get(name).context("extension")?)?;
        let (_, e) = x.entry(id).with_context(|| format!("`{name}` has no trigger `{id}`"))?;
        let Ready { config, settings, secrets, hide } = self.ready(&x, e, &t.with)?;
        let every = config["every"]
            .as_str()
            .and_then(duration)
            .or_else(|| duration(&e.every))
            .unwrap_or(chrono::Duration::minutes(5))
            .max(SOONEST);
        let none = CancellationToken::new();
        let cursor = row.map_or(Value::Null, |r| r["cursor"].clone());
        let params = json!({
            "config": config,
            "settings": settings,
            "cursor": cursor,
            "dry_run": false,
            "context": {"run_id": null, "step_id": null, "attempt": 1, "idempotency_key": k},
        });
        let r = call(
            &x,
            Call {
                method: format!("poll:{id}"),
                params,
                secrets,
                limit: Duration::from_secs(120),
                cancel: &none,
                track: Some(self.track(0)),
                on: &mut |_| {},
            },
        )
        .await
        .map_err(|e| anyhow::anyhow!(hide.text(&e.message)))?;
        // The first look only learns what is already there, or a switched-on trigger would start a run for all of it.
        let first = row.is_none_or(|r| r["primed"] != 1) && t.start_from == StartFrom::Now;
        self.db.tx(|tx| {
            self.enter(tx, snap, number, t, k, &r.emits, first)?;
            tx.execute(
                "INSERT INTO triggers(pipeline, trigger, cursor, next_at, last_at, primed) VALUES(?1, ?2, ?3, \
                 ?4, ?5, 1) ON CONFLICT(pipeline, trigger) DO UPDATE \
                 SET cursor = ?3, next_at = ?4, last_at = ?5, primed = 1, error = NULL",
                params![snap.id, k, r.result["cursor"].to_string(), after(every), now()],
            )
            .map(drop)
            .map_err(Into::into)
        })?;
        if !r.emits.is_empty() && !first {
            self.say(json!({"type": "inbox"}))
        }
        Ok(())
    }

    /// Record events and queue their runs in one go. An event that was seen before does nothing.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn enter(
        &self,
        tx: &Transaction,
        snap: &Snapshot,
        number: i64,
        t: &Trigger,
        k: &str,
        events: &[Emit],
        only_note: bool,
    ) -> Result<Vec<i64>> {
        let mut runs = vec![];
        for e in events {
            if tx.execute(
                "INSERT OR IGNORE INTO events(pipeline, trigger, event, data, created_at) VALUES(?1, ?2, ?3, ?4, ?5)",
                params![snap.id, k, e.id, e.data.to_string(), now()],
            )? == 0
                || only_note
            {
                continue;
            }
            let ev = tx.last_insert_rowid();
            let ctx = json!({"event": e.data});
            let mut inputs = serde_json::Map::new();
            for (n, v) in &t.inputs {
                inputs.insert(n.clone(), expr::fill(v, &ctx)?);
            }
            if !inputs.contains_key("request") {
                inputs.insert(
                    "request".into(),
                    if t.uses == "core/schedule" {
                        snap.pipeline.name.clone().into()
                    } else {
                        serde_json::to_string_pretty(&e.data)?.into()
                    },
                );
            }
            let title =
                inputs.get("title").map(text).filter(|t| !t.is_empty()).unwrap_or_else(|| text(&inputs["request"]));
            let id = queue(
                tx,
                &NewRun {
                    snap,
                    number,
                    source: at(&t.uses).0,
                    title,
                    inputs: Value::Object(inputs),
                    event: e.data.clone(),
                    test: false,
                },
            )?;
            tx.execute("UPDATE events SET run_id = ?2 WHERE id = ?1", params![ev, id])?;
            runs.push(id);
        }
        Ok(runs)
    }

    /// Tell people through the notifiers a pipeline names. Failures are logged, never fatal.
    pub async fn deliver(self: &Arc<Self>, n: &Value) -> Result<()> {
        let id = n["run"].as_i64().context("run")?;
        let (run, snap, _) = self.run(id)?;
        for w in
            snap.pipeline.notify.iter().filter(|w| {
                w.uses != "core/desktop" && (w.on.is_empty() || w.on.iter().any(|o| n["kind"] == o.as_str()))
            })
        {
            let Some((name, entry)) = split(&w.uses) else { continue };
            let sent = async {
                let x = self.ws.extension(name, snap.ext.get(name).context("extension")?)?;
                let (_, e) = x.entry(entry).context("entry")?;
                // An address with a token in it must not end up in the message about a failed delivery.
                let Ready { config, settings, secrets, hide } = self.ready(&x, e, &w.with)?;
                let none = CancellationToken::new();
                let idempotency_key = format!("weir-{id}-{}-{}", text(&n["kind"]), n["wait"]);
                let params = json!({
                    "config": config,
                    "settings": settings,
                    "dry_run": run["test"] == 1,
                    "event": {
                        "kind": n["kind"],
                        "what": n["what"],
                        "title": run["title"],
                        "pipeline": snap.pipeline.name,
                        "run_id": id,
                        "error": run["error"],
                    },
                    "context": {"run_id": id, "step_id": null, "attempt": 1, "idempotency_key": idempotency_key},
                });
                call(
                    &x,
                    Call {
                        method: format!("notify:{entry}"),
                        params,
                        secrets,
                        limit: Duration::from_secs(30),
                        cancel: &none,
                        track: None,
                        on: &mut |_| {},
                    },
                )
                .await
                .map_err(|e| anyhow::anyhow!(hide.text(&e.message)))
            }
            .await;
            if let Err(e) = sent {
                self.say(json!({"type": "problem", "text": format!("{}: {e:#}", w.uses)}))
            }
        }
        Ok(())
    }
}

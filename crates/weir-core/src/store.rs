//! Everything a run knows lives in SQLite. Memory can be thrown away at any time.

use std::path::Path;
use std::sync::{Mutex, MutexGuard};

use anyhow::{Context, Result, bail};
use rusqlite::{Connection, Row, Transaction, types::ValueRef};
use serde_json::{Map, Value};

const SCHEMA: &[&str] = &[
    "
CREATE TABLE deployments(pipeline TEXT NOT NULL, number INTEGER NOT NULL, snapshot TEXT NOT NULL, \
    active INTEGER NOT NULL DEFAULT 1, created_at TEXT NOT NULL, PRIMARY KEY(pipeline, number));
CREATE TABLE runs(id INTEGER PRIMARY KEY AUTOINCREMENT, pipeline TEXT NOT NULL, number INTEGER NOT NULL, \
    title TEXT NOT NULL, status TEXT NOT NULL,
  source TEXT NOT NULL, inputs TEXT NOT NULL, state TEXT NOT NULL, snapshot TEXT NOT NULL, repository TEXT, \
    worktree TEXT, branch TEXT, base_sha TEXT,
  test INTEGER NOT NULL DEFAULT 0, error TEXT, cost_usd REAL NOT NULL DEFAULT 0, \
    tokens INTEGER NOT NULL DEFAULT 0, extra_usd REAL NOT NULL DEFAULT 0,
  created_at TEXT NOT NULL, ended_at TEXT);
CREATE INDEX runs_status ON runs(status);
CREATE TABLE step_runs(id INTEGER PRIMARY KEY AUTOINCREMENT, \
    run_id INTEGER NOT NULL REFERENCES runs(id) ON DELETE CASCADE, step TEXT NOT NULL, attempt INTEGER NOT NULL, \
    status TEXT NOT NULL,
  start_sha TEXT, end_sha TEXT, output TEXT, error TEXT, stale INTEGER NOT NULL DEFAULT 0, \
    cost_usd REAL NOT NULL DEFAULT 0, tokens INTEGER NOT NULL DEFAULT 0,
  wake_at TEXT, started_at TEXT NOT NULL, ended_at TEXT);
CREATE INDEX step_runs_run ON step_runs(run_id, step);
CREATE TABLE agent_runs(id INTEGER PRIMARY KEY AUTOINCREMENT, \
    step_run_id INTEGER NOT NULL REFERENCES step_runs(id) ON DELETE CASCADE, run_id INTEGER NOT NULL, \
    step TEXT NOT NULL, agent TEXT NOT NULL,
  status TEXT NOT NULL, session TEXT, model TEXT, prompt TEXT, system TEXT, result TEXT, rounds TEXT, \
    error TEXT, cost_usd REAL, tokens INTEGER NOT NULL DEFAULT 0, started_at TEXT NOT NULL, ended_at TEXT);
CREATE INDEX agent_runs_run ON agent_runs(run_id, step);
CREATE TABLE artifacts(id INTEGER PRIMARY KEY AUTOINCREMENT, \
    run_id INTEGER NOT NULL REFERENCES runs(id) ON DELETE CASCADE, step TEXT NOT NULL, version INTEGER NOT NULL, \
    data TEXT NOT NULL,
  stale INTEGER NOT NULL DEFAULT 0, by TEXT NOT NULL, created_at TEXT NOT NULL, UNIQUE(run_id, step, \
    version));
CREATE TABLE waits(id INTEGER PRIMARY KEY AUTOINCREMENT, \
    run_id INTEGER NOT NULL REFERENCES runs(id) ON DELETE CASCADE, step TEXT NOT NULL, kind TEXT NOT NULL, \
    status TEXT NOT NULL,
  payload TEXT NOT NULL, decision TEXT, created_at TEXT NOT NULL, due_at TEXT, decided_at TEXT, \
    effective_at TEXT, reminded INTEGER NOT NULL DEFAULT 0);
CREATE INDEX waits_status ON waits(status);
CREATE TABLE messages(id INTEGER PRIMARY KEY AUTOINCREMENT, \
    run_id INTEGER NOT NULL REFERENCES runs(id) ON DELETE CASCADE, step TEXT NOT NULL, role TEXT NOT NULL, \
    body TEXT NOT NULL,
  quote TEXT, proposal TEXT, status TEXT NOT NULL, created_at TEXT NOT NULL);
CREATE TABLE events(id INTEGER PRIMARY KEY AUTOINCREMENT, pipeline TEXT NOT NULL, trigger TEXT NOT NULL, \
    event TEXT NOT NULL, data TEXT NOT NULL, run_id INTEGER, created_at TEXT NOT NULL, UNIQUE(pipeline, trigger, \
    event));
CREATE TABLE triggers(pipeline TEXT NOT NULL, trigger TEXT NOT NULL, cursor TEXT, next_at TEXT, last_at TEXT, \
    error TEXT, primed INTEGER NOT NULL DEFAULT 0, PRIMARY KEY(pipeline, trigger));
CREATE TABLE logs(id INTEGER PRIMARY KEY AUTOINCREMENT, \
    run_id INTEGER NOT NULL REFERENCES runs(id) ON DELETE CASCADE, step_run_id INTEGER NOT NULL, \
    source TEXT NOT NULL, line TEXT NOT NULL, at TEXT NOT NULL);
CREATE INDEX logs_step ON logs(step_run_id, id);
CREATE TABLE children(pgid INTEGER PRIMARY KEY, started TEXT, step_run_id INTEGER);
CREATE TABLE audit(id INTEGER PRIMARY KEY AUTOINCREMENT, at TEXT NOT NULL, run_id INTEGER, who TEXT NOT NULL, \
    what TEXT NOT NULL, detail TEXT NOT NULL);
CREATE TRIGGER audit_keep BEFORE DELETE ON audit BEGIN SELECT RAISE(ABORT, \
    'the approval record cannot be deleted'); END;
CREATE TRIGGER audit_fixed BEFORE UPDATE ON audit BEGIN SELECT RAISE(ABORT, \
    'the approval record cannot be changed'); END;
",
    "
ALTER TABLE messages ADD COLUMN agent TEXT;
ALTER TABLE messages ADD COLUMN parts TEXT;
ALTER TABLE messages ADD COLUMN cost_usd REAL;
ALTER TABLE messages ADD COLUMN tokens INTEGER NOT NULL DEFAULT 0;
ALTER TABLE messages ADD COLUMN ended_at TEXT;
ALTER TABLE agent_runs ADD COLUMN session_tokens INTEGER NOT NULL DEFAULT 0;
UPDATE messages SET agent = (SELECT json_extract(s.value, '$.agents[0].use') FROM runs r, \
    json_each(r.snapshot, '$.pipeline.steps') s WHERE r.id = messages.run_id \
    AND json_extract(s.value, '$.id') = messages.step);
CREATE INDEX messages_run ON messages(run_id, step, agent);
CREATE INDEX runs_pipeline ON runs(pipeline, id);
CREATE INDEX audit_run ON audit(run_id);
",
    // What every call to a model has cost, and which way to it has paid.
    "
CREATE TABLE spent(id INTEGER PRIMARY KEY AUTOINCREMENT, at TEXT NOT NULL, access TEXT NOT NULL, \
    run_id INTEGER NOT NULL, usd REAL NOT NULL);
INSERT INTO spent(at, access, run_id, usd) SELECT c.at, \
    coalesce(json_extract(r.snapshot, '$.agents.\"' || c.agent || '\".connection'), 'login'), c.run_id, c.usd FROM ( \
    SELECT started_at AS at, agent, run_id, cost_usd AS usd FROM agent_runs \
    UNION ALL SELECT created_at, agent, run_id, cost_usd FROM messages) c JOIN runs r ON r.id = c.run_id \
    WHERE c.usd > 0 ORDER BY c.at;
CREATE INDEX spent_access ON spent(access, at);
",
    // The repositories that a run changes besides the one that it is about.
    "
ALTER TABLE runs ADD COLUMN along TEXT;
",
];

pub struct Store(Mutex<Connection>);

impl Store {
    pub fn open(path: &Path) -> Result<Store> {
        if let Some(p) = path.parent() {
            std::fs::create_dir_all(p)?;
        }
        let mut c = Connection::open(path).with_context(|| format!("could not open {}", path.display()))?;
        c.busy_timeout(std::time::Duration::from_secs(10))?;
        c.pragma_update(None, "journal_mode", "WAL")?;
        c.pragma_update(None, "synchronous", "FULL")?;
        c.pragma_update(None, "foreign_keys", true)?;
        let have: usize = c.pragma_query_value(None, "user_version", |r| r.get::<_, i64>(0))? as usize;
        if have > SCHEMA.len() {
            bail!("this data was written by a newer version of Weir. Update the app to open it")
        }
        if have > 0 && have < SCHEMA.len() {
            c.execute("VACUUM INTO ?1", [path.with_extension(format!("v{have}.bak")).to_string_lossy()])?;
        }
        for (i, sql) in SCHEMA.iter().enumerate().skip(have) {
            let tx = c.transaction()?;
            tx.execute_batch(sql)?;
            tx.pragma_update(None, "user_version", (i + 1) as i64)?;
            tx.commit()?;
        }
        Ok(Store(Mutex::new(c)))
    }

    fn lock(&self) -> MutexGuard<'_, Connection> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// All of `f` or none of it.
    pub fn tx<T>(&self, f: impl FnOnce(&Transaction) -> Result<T>) -> Result<T> {
        let mut c = self.lock();
        let tx = c.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let out = f(&tx)?;
        tx.commit()?;
        Ok(out)
    }
    pub fn rows(&self, sql: &str, p: impl rusqlite::Params) -> Result<Vec<Value>> {
        rows(&self.lock(), sql, p)
    }
    pub fn row(&self, sql: &str, p: impl rusqlite::Params) -> Result<Option<Value>> {
        Ok(self.rows(sql, p)?.into_iter().next())
    }
    pub fn exec(&self, sql: &str, p: impl rusqlite::Params) -> Result<usize> {
        Ok(self.lock().execute(sql, p)?)
    }
}

/// Columns that hold JSON come back as JSON.
const JSON: [&str; 16] = [
    "snapshot", "inputs", "state", "output", "result", "rounds", "data", "payload", "decision", "proposal", "cursor",
    "detail", "extra", "parts", "steps", "along",
];

pub fn rows(c: &Connection, sql: &str, p: impl rusqlite::Params) -> Result<Vec<Value>> {
    let mut st = c.prepare_cached(sql)?;
    let names: Vec<String> = st.column_names().map(|s| s.to_string()).collect();
    let read = |r: &Row| -> rusqlite::Result<Value> {
        let mut m = Map::new();
        for (i, n) in names.iter().enumerate() {
            m.insert(
                n.clone(),
                match r.get_ref(i)? {
                    ValueRef::Null | ValueRef::Blob(_) => Value::Null,
                    ValueRef::Integer(x) => x.into(),
                    ValueRef::Real(x) => x.into(),
                    ValueRef::Text(t) => {
                        let s = String::from_utf8_lossy(t);
                        if JSON.contains(&n.as_str()) {
                            serde_json::from_str(&s).unwrap_or(Value::Null)
                        } else {
                            Value::String(s.into_owned())
                        }
                    }
                },
            );
        }
        Ok(Value::Object(m))
    };
    Ok(st.query_map(p, read)?.collect::<rusqlite::Result<_>>()?)
}
pub fn row(c: &Connection, sql: &str, p: impl rusqlite::Params) -> Result<Option<Value>> {
    Ok(rows(c, sql, p)?.into_iter().next())
}

pub fn now() -> String {
    stamp(chrono::Utc::now())
}
pub fn stamp(t: chrono::DateTime<chrono::Utc>) -> String {
    t.to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}
pub fn after(d: chrono::Duration) -> String {
    stamp(chrono::Utc::now() + d)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn data_from_the_first_version_is_carried_over() {
        let d = tempfile::tempdir().unwrap();
        let path = d.path().join("weir.db");
        let c = Connection::open(&path).unwrap();
        c.execute_batch(SCHEMA[0]).unwrap();
        c.pragma_update(None, "user_version", 1).unwrap();
        c.execute_batch(
            "INSERT INTO runs(pipeline, number, title, status, source, inputs, state, snapshot, created_at) \
             VALUES('p', 1, 'x', 'done', 'manual', '{}', '{}', '{\"pipeline\": {\"steps\": [{\"id\": \"look\"}, \
             {\"id\": \"plan\", \"agents\": [{\"use\": \"architect\"}]}]}}', 't'); \
             INSERT INTO messages(run_id, step, role, body, status, created_at) VALUES(1, 'plan', 'person', 'why', \
             'sent', 't');",
        )
        .unwrap();
        drop(c);
        let s = Store::open(&path).unwrap();
        assert_eq!(s.row("SELECT agent FROM messages", []).unwrap().unwrap()["agent"], "architect");
        assert!(path.with_extension("v1.bak").exists(), "no copy was kept");
    }

    #[test]
    fn what_was_spent_before_is_counted_under_its_connection() {
        let d = tempfile::tempdir().unwrap();
        let path = d.path().join("weir.db");
        let c = Connection::open(&path).unwrap();
        c.execute_batch(&SCHEMA[..2].concat()).unwrap();
        c.pragma_update(None, "user_version", 2).unwrap();
        c.execute_batch(
            "INSERT INTO runs(pipeline, number, title, status, source, inputs, state, snapshot, created_at) \
             VALUES('p', 1, 'x', 'done', 'manual', '{}', '{}', '{\"agents\": {\"a@1\": {\"connection\": \"gate\"}, \
             \"b@1\": {}}}', 't'); \
             INSERT INTO step_runs(run_id, step, attempt, status, started_at) VALUES(1, 's', 1, 'done', 't'); \
             INSERT INTO agent_runs(step_run_id, run_id, step, agent, status, model, prompt, system, started_at, \
             cost_usd) VALUES(1, 1, 's', 'a@1', 'done', '', '', '', '2026-12-01', 2.0), \
             (1, 1, 's', 'b@1', 'done', '', '', '', '2026-12-02', 1.0); \
             INSERT INTO messages(run_id, step, agent, role, body, status, created_at, cost_usd) \
             VALUES(1, 's', 'a@1', 'agent', '', 'ready', '2026-12-03', 0.5);",
        )
        .unwrap();
        drop(c);
        let s = Store::open(&path).unwrap();
        let by = s.rows("SELECT access, sum(usd) AS usd FROM spent GROUP BY access ORDER BY access", []).unwrap();
        assert_eq!((by[0]["access"].as_str(), by[0]["usd"].as_f64()), (Some("gate"), Some(2.5)), "{by:?}");
        assert_eq!((by[1]["access"].as_str(), by[1]["usd"].as_f64()), (Some("login"), Some(1.0)), "{by:?}");
    }

    #[test]
    fn a_failed_change_leaves_nothing_behind_and_the_record_is_permanent() {
        let d = tempfile::tempdir().unwrap();
        let s = Store::open(&d.path().join("x/weir.db")).unwrap();
        let add = "INSERT INTO audit(at, who, what, detail) VALUES('t', 'me', 'approve', '{\"a\":1}')";
        assert!(
            s.tx(|t| {
                t.execute(add, [])?;
                bail!("stop") as Result<()>
            })
            .is_err()
        );
        assert_eq!(s.rows("SELECT * FROM audit", []).unwrap().len(), 0);
        s.exec(add, []).unwrap();
        assert_eq!(s.row("SELECT detail FROM audit", []).unwrap().unwrap()["detail"]["a"], 1);
        assert!(s.exec("DELETE FROM audit", []).is_err() && s.exec("UPDATE audit SET who = 'you'", []).is_err());
        drop(s);
        assert_eq!(Store::open(&d.path().join("x/weir.db")).unwrap().rows("SELECT * FROM audit", []).unwrap().len(), 1);
    }
}

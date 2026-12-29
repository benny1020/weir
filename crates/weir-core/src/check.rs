//! Reading and checking pipeline files, and joining them with a team standard.

use std::collections::{BTreeMap, HashMap, HashSet};

use serde::{Serialize, de::DeserializeOwned};
use serde_json::Value;

use crate::access::LOGIN;
use crate::address::unsafe_for_secrets;
use crate::expr;
use crate::ext::split;
use crate::model::*;
use crate::runner::tools;
use crate::secrets::refused;

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Issue {
    pub error: bool,
    pub line: Option<u64>,
    /// The step the problem is in, when it belongs to one.
    pub step: Option<String>,
    pub message: String,
}

impl Issue {
    fn at(text: &str, step: &str, message: impl Into<String>) -> Self {
        Issue { error: true, line: line_of(text, step), step: Some(step.into()), message: message.into() }
    }
    fn plain(message: impl Into<String>) -> Self {
        Issue { error: true, line: None, step: None, message: message.into() }
    }
    fn warn(mut self) -> Self {
        self.error = false;
        self
    }
}

fn line_of(text: &str, id: &str) -> Option<u64> {
    text.lines()
        .position(|l| {
            let l = l.trim_start().trim_start_matches("- ").trim_start_matches("{ ");
            l.strip_prefix("id:")
                .is_some_and(|r| r.split(['#', ',', '}']).next().unwrap_or("").trim().trim_matches(['"', '\'']) == id)
        })
        .map(|i| i as u64 + 1)
}

pub fn parse<T: DeserializeOwned>(text: &str) -> Result<T, Issue> {
    serde_saphyr::from_str::<T>(text).map_err(|e| {
        let line = e.location().map(|l| l.line());
        Issue { error: true, line, step: None, message: e.render_with_formatter(&serde_saphyr::UserMessageFormatter) }
    })
}

pub fn valid_id(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 64
        && s.starts_with(|c: char| c.is_ascii_lowercase() || c.is_ascii_digit())
        && s.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '-' | '_'))
}

/// Join a pipeline with its standard. Locked steps can be made stricter, never weaker.
pub fn join(mut child: Pipeline, base: Pipeline, text: &str) -> (Pipeline, Vec<Issue>) {
    let mut issues = vec![];
    let mut steps = base.steps.clone();
    for s in &mut steps {
        s.after = None
    }
    let mut last: Option<String> = None;
    for mut own in std::mem::take(&mut child.steps) {
        if let Some(b) = steps.iter_mut().find(|b| b.id == own.id) {
            let mut bad = |what: &str| {
                issues.push(Issue::at(text, &own.id, format!("`{}` is locked by the team standard: {what}", own.id)))
            };
            if own.after.is_some() {
                bad("it cannot be moved")
            }
            if b.lock {
                if !own.uses.is_empty() && own.uses != b.uses {
                    bad("its kind cannot change")
                }
                if own.when.is_some() && own.when != b.when {
                    bad("`when` cannot be added or changed")
                }
                if own.mode == Some(Mode::Observe) && b.mode != Some(Mode::Observe) {
                    bad("it cannot be switched to observe")
                }
                if own.pass == Some(Pass::Any) && b.pass != Some(Pass::Any) {
                    bad("every reviewer has to pass")
                }
                if own.on_fail.is_some() && own.on_fail != b.on_fail {
                    bad("`on_fail` cannot change")
                }
                if own.seats.is_some() && own.seats != b.seats && own.seats != Some(Seats::Count(1)) {
                    bad("it cannot need fewer approvals")
                }
                if !own.show.is_empty() && b.show.iter().any(|x| !own.show.contains(x)) {
                    bad("everything it shows has to stay")
                }
                if own.with.iter().any(|(k, v)| b.with.get(k).is_some_and(|x| x != v)) {
                    bad("its settings cannot change")
                }
                if !own.agents.is_empty() {
                    let ids = |a: &[AgentUse]| a.iter().map(|x| at(&x.uses).0.to_string()).collect::<HashSet<_>>();
                    if !ids(&b.agents).is_subset(&ids(&own.agents)) {
                        bad("agents can be added but not removed")
                    }
                }
            }
            over(b, own);
            last = None;
        } else {
            let place = own.after.take().or_else(|| last.clone());
            let at = match &place {
                Some(a) => match steps.iter().position(|s| &s.id == a) {
                    Some(i) => i + 1,
                    None => {
                        issues.push(Issue::at(text, &own.id, format!("`after: {a}` names a step that does not exist")));
                        steps.len()
                    }
                },
                None => {
                    issues.push(Issue::at(text, &own.id, "say where this step goes with `after: <step id>`"));
                    steps.len()
                }
            };
            last = Some(own.id.clone());
            if own.lock {
                own.lock = false
            }
            steps.insert(at, own);
        }
    }
    child.steps = steps;
    if child.instructions.is_empty() {
        child.instructions = base.instructions
    } else if !base.instructions.is_empty() {
        child.instructions = format!("{}\n\n{}", base.instructions, child.instructions);
    }
    child.context.splice(0..0, base.context);
    if child.triggers.is_empty() {
        child.triggers = base.triggers
    }
    if child.notify.is_empty() {
        child.notify = base.notify
    }
    child.limits = child.limits.or(base.limits);
    (child, issues)
}

fn over(b: &mut Step, o: Step) {
    macro_rules! set { ($($f:ident),*) => { $( if o.$f.is_some() { b.$f = o.$f } )* } }
    set!(run, pass, writes, save_as, when, on_fail, mode, limits, chat_with, seats, due);
    if !o.name.is_empty() {
        b.name = o.name
    }
    if !o.uses.is_empty() {
        b.uses = o.uses
    }
    if !o.group.is_empty() {
        b.group = o.group
    }
    if !o.agents.is_empty() {
        b.agents = o.agents
    }
    if !o.input.is_empty() {
        b.input = o.input
    }
    if !o.show.is_empty() {
        b.show = o.show
    }
    if !o.instructions.is_empty() {
        b.instructions = if b.instructions.is_empty() {
            o.instructions
        } else {
            format!("{}\n\n{}", b.instructions, o.instructions)
        };
    }
    b.with.extend(o.with);
}

/// What the checker needs to know about the rest of the workspace.
#[derive(Default)]
pub struct Known {
    /// Agent id to its versions.
    pub agents: HashMap<String, Vec<u32>>,
    /// `ext/id` to (kind, major version, entry, in development).
    pub entries: HashMap<String, (Kind, u32, Entry, bool)>,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Trigger,
    Step,
    Runner,
    Notifier,
}

pub const CORE_STEPS: [&str; 6] = ["core/agent", "core/command", "core/http", "core/approval", "core/ask", "core/wait"];
pub const CORE_TRIGGERS: [&str; 2] = ["core/manual", "core/schedule"];

pub fn check(p: &Pipeline, text: &str, known: &Known) -> Vec<Issue> {
    let mut out = vec![];
    if p.version != 1 {
        out.push(Issue::plain("`version` has to be 1"))
    }
    if p.name.trim().is_empty() {
        out.push(Issue::plain("give the pipeline a `name`"))
    }
    if p.steps.is_empty() {
        out.push(Issue::plain("add at least one step").warn())
    }
    let order: Vec<&str> = p.steps.iter().map(|s| s.id.as_str()).collect();
    let mut seen = HashSet::new();
    for (i, s) in p.steps.iter().enumerate() {
        let mut bad = |m: String| out.push(Issue::at(text, &s.id, m));
        if !valid_id(&s.id) {
            bad(format!("`{}` is not a usable id: use a-z, 0-9, - and _", s.id))
        }
        if !seen.insert(&s.id) {
            bad(format!("two steps are called `{}`", s.id))
        }
        let before = |id: &str| order[..i].contains(&id);
        if s.uses.is_empty() {
            bad("say what this step does with `use:`".into())
        } else if s.uses.starts_with("core/") {
            if !CORE_STEPS.contains(&s.uses.as_str()) {
                bad(format!("`{}` does not exist. Built-in steps: {}", s.uses, CORE_STEPS.join(", ")))
            }
        } else {
            entry(&s.uses, Kind::Step, &s.with, known, &mut bad)
        }

        if s.is_agent() {
            if s.agents.is_empty() {
                bad("put at least one agent in this step".into())
            }
            for a in &s.agents {
                harness(&a.add.harness, &mut bad);
                let (id, v) = at(&a.uses);
                match known.agents.get(id) {
                    None => bad(format!("there is no agent called `{id}`")),
                    Some(vs) => match v {
                        None => bad(format!("pin a version: `{id}@{}`", vs.iter().max().unwrap_or(&1))),
                        Some(v) if !vs.contains(&v) => bad(format!("agent `{id}` has no version {v}")),
                        _ => {}
                    },
                }
            }
            if s.writes_code() && s.agents.len() > 1 && s.run != Some(RunMode::Sequence) {
                bad("two agents cannot change the same code at once. Use `run: sequence`".into())
            }
        } else if !s.agents.is_empty() {
            bad("only `core/agent` steps have agents".into())
        }

        let need = |k: &str| s.with.get(k).and_then(Value::as_str).is_some_and(|v| !v.trim().is_empty());
        match s.uses.as_str() {
            "core/command" if !need("run") => bad("`with.run` is the command to run".into()),
            "core/http" if !need("url") => bad("`with.url` is the address to call".into()),
            "core/http" => http_secrets(&s.with).into_iter().for_each(&mut bad),
            "core/ask" if !need("question") => bad("`with.question` is what to ask".into()),
            "core/wait" if !need("for") => bad("`with.for` is how long to wait, such as `30m`".into()),
            "core/wait" if duration(s.with["for"].as_str().unwrap_or("")).is_none() => {
                bad("`with.for` looks like `45s`, `30m`, `2h` or `1d`".into())
            }
            "core/command" => {
                let cmd = s.with["run"].as_str().unwrap_or("");
                for p in expr::paths(cmd).unwrap_or_default() {
                    if p[0] != "repository" {
                        bad(format!(
                            "`{}` cannot go into a command line. Pass it through `with.env` and read it as a variable",
                            p.join(".")
                        ))
                    }
                }
                command_secrets(&s.with).into_iter().for_each(&mut bad)
            }
            _ => {}
        }
        if s.is_approval() {
            for x in &s.show {
                if !before(x) {
                    bad(format!("`show` names `{x}`, which is not an earlier step"))
                }
            }
            match &s.chat_with {
                Some(c) if !p.steps[..i].iter().any(|b| &b.id == c && b.is_agent()) => {
                    bad(format!("`chat_with: {c}` has to be an earlier agent step"))
                }
                _ => {}
            }
        }
        if let Some(d) = &s.due
            && duration(d).is_none()
        {
            bad("`due` looks like `4h` or `1d`".into())
        }
        if let Some(f) = &s.on_fail {
            if let Some(b) = &f.back_to
                && !before(b)
                && b != &s.id
            {
                bad(format!("`back_to: {b}` has to be this step or an earlier one"))
            }
            if f.max > 10 {
                bad("`max` can be 10 at most".into())
            }
        }
        let mut texts: Vec<&str> = s.input.iter().map(String::as_str).collect();
        texts.extend(s.when.as_deref());
        texts.extend(s.save_as.as_deref());
        let with = Value::Object(s.with.clone());
        strings(&with, &mut texts);
        for t in texts {
            match expr::paths(t) {
                Err(e) => bad(e.to_string()),
                Ok(ps) => ps.iter().filter_map(|q| path_problem(q, &p.steps[..i])).for_each(&mut bad),
            }
        }
        // What only a program outside knows may be right all the same. A condition that reads it is worth a look.
        for q in s.when.iter().flat_map(|w| expr::paths(w).unwrap_or_default()) {
            if let Some(m) = unsaid(&q, p, known) {
                out.push(Issue::at(text, &s.id, m).warn())
            }
        }
    }
    for t in &p.triggers {
        let mut bad = |m: String| {
            out.push(Issue {
                error: true,
                line: text.lines().position(|l| l.contains(&t.uses)).map(|i| i as u64 + 1),
                step: None,
                message: m,
            })
        };
        if t.uses.starts_with("core/") {
            if !CORE_TRIGGERS.contains(&t.uses.as_str()) {
                bad(format!("`{}` does not exist. Built-in triggers: {}", t.uses, CORE_TRIGGERS.join(", ")))
            }
            if t.uses == "core/schedule" {
                match t.with.get("cron").and_then(Value::as_str) {
                    None => bad("`with.cron` is the schedule, such as `0 9 * * 1-5`".into()),
                    Some(c) => {
                        if let Err(e) = c.parse::<croner::Cron>() {
                            bad(format!("`{c}` is not a schedule: {e}"))
                        }
                    }
                }
            }
        } else {
            entry(&t.uses, Kind::Trigger, &t.with, known, &mut bad)
        }
        for (k, v) in &t.inputs {
            match expr::paths(v) {
                Err(e) => bad(e.to_string()),
                Ok(ps) => {
                    for q in ps {
                        if q[0] != "event" {
                            bad(format!("input `{k}` can only read `event`"))
                        }
                    }
                }
            }
        }
    }
    for n in &p.notify {
        let mut bad = |m: String| out.push(Issue::plain(m));
        if n.uses != "core/desktop" {
            entry(&n.uses, Kind::Notifier, &n.with, known, &mut bad)
        }
        for o in &n.on {
            if !["waiting", "failed", "done"].contains(&o.as_str()) {
                bad(format!("`on: {o}` is not waiting, failed or done"))
            }
        }
    }
    out
}

/// Variables that say how a command runs, and are not for what somebody hands to it.
const FIXED: [&str; 7] = ["PATH", "HOME", "TMPDIR", "SHELL", "USER", "WEIR_RUN", "WEIR_TOKEN"];

/// Why a command may not get the secrets that it names. They reach it as variables, and never in its text.
pub fn command_secrets(with: &Obj) -> Vec<String> {
    let all = match carried(with) {
        Ok(all) => all,
        Err(why) => return vec![why],
    };
    let mut out = vec![];
    for (name, secret) in all {
        let plain = name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
        if !plain || name.is_empty() || name.starts_with(|c: char| c.is_ascii_digit()) {
            out.push(format!("`{name}` is no name for a variable. It has letters, digits and _"))
        }
        if FIXED.contains(&name) || name.starts_with("DYLD_") {
            out.push(format!("`{name}` is set by Weir itself. Choose another name"))
        }
        if with.get("env").and_then(Value::as_object).is_some_and(|e| e.contains_key(name)) {
            out.push(format!("`{name}` is in `with.env` and in `with.secrets`"))
        }
        out.extend(refused(secret, None))
    }
    out
}

/// The header or variable and the name of each secret that a step carries. Only what is written in the step counts: names that came
/// out of a value would be names that nobody has seen.
pub fn carried(with: &Obj) -> Result<Vec<(&str, &str)>, String> {
    let odd = || "`with.secrets` has a name and the name of a saved secret on each line".to_string();
    let Some(all) = with.get("secrets").filter(|s| !s.is_null()) else { return Ok(vec![]) };
    all.as_object().ok_or_else(odd)?.iter().map(|(k, v)| Ok((k.as_str(), v.as_str().ok_or_else(odd)?))).collect()
}
/// Why a call may not carry the secrets that it names.
pub fn http_secrets(with: &Obj) -> Vec<String> {
    let names = match carried(with) {
        Ok(n) => n,
        Err(why) => return vec![why],
    };
    let mut out: Vec<String> = names.iter().filter_map(|(_, n)| refused(n, None)).collect();
    if let Some(why) = unsafe_for_secrets(with.get("url").and_then(Value::as_str).unwrap_or(""))
        && !names.is_empty()
    {
        out.push(format!("`with.url`: {why}"))
    }
    out
}
/// The same for a server of tools.
pub fn mcp_secrets(name: &str, m: &Mcp) -> Vec<String> {
    let mut out: Vec<String> = m.secrets.values().filter_map(|n| refused(n, None)).collect();
    if let Some(why) = m.url.as_deref().and_then(unsafe_for_secrets)
        && !m.secrets.is_empty()
    {
        out.push(format!("MCP `{name}`: {why}"))
    }
    out
}

fn strings<'a>(v: &'a Value, out: &mut Vec<&'a str>) {
    match v {
        Value::String(s) => out.push(s),
        Value::Array(a) => a.iter().for_each(|x| strings(x, out)),
        Value::Object(o) => o.values().for_each(|x| strings(x, out)),
        _ => {}
    }
}

/// What Weir itself fills in, so that everything else there is a slip. It would read as nothing, and a condition with it
/// would leave its step out without a word. `Core::values` has to give exactly these.
pub const CHANGE: [&str; 7] = ["small", "risk", "files", "lines", "protected", "binary", "actual"];
pub const RUN: [&str; 8] = ["id", "title", "branch", "base", "sha", "test", "source", "triggered"];
pub const REPOSITORY: [&str; 5] = ["name", "base", "commands", "host", "github"];
const OF_STEP: [&str; 3] = ["output", "status", "error"];

/// What is wrong with a path that an expression reads, when only the steps in `before` have run.
fn path_problem(p: &[String], before: &[Step]) -> Option<String> {
    let known = |all: &[&str], at: usize| {
        let name = p.get(at).filter(|n| !all.contains(&n.as_str()))?;
        Some(format!("`{}.{name}` does not exist. There is {}", p[..at].join("."), all.join(", ")))
    };
    match p[0].as_str() {
        "steps" => match p.get(1) {
            Some(id) => match before.iter().find(|s| s.id == *id) {
                None => Some(format!("`steps.{id}` is not an earlier step")),
                Some(s) => known(&OF_STEP, 2).or_else(|| {
                    let of_agents = s.is_agent() && p.get(2).is_some_and(|x| x == "output");
                    of_agents.then(|| known(&crate::agents::RESULT, 3)).flatten()
                }),
            },
            None => Some("write `steps.<id>.output`".into()),
        },
        "change" => known(&CHANGE, 1),
        "run" => known(&RUN, 1),
        "repository" => known(&REPOSITORY, 1),
        "event" | "inputs" => None,
        other => Some(format!("`{other}` is unknown. Use steps, change, inputs, event, run or repository")),
    }
}
/// A value that no trigger, extension or start of this pipeline says it gives.
fn unsaid(q: &[String], p: &Pipeline, known: &Known) -> Option<String> {
    let gives = |uses: &str| known.entries.get(at(uses).0).map(|(_, _, e, _)| &e.output).filter(|o| !o.is_empty());
    let said = match (q[0].as_str(), q.get(1)?) {
        ("event", name) => {
            let of = |t: &Trigger| match t.uses.as_str() {
                "core/manual" => Some(false),
                "core/schedule" => Some(name == "scheduled_at"),
                // One that does not say what it gives can give anything.
                uses => gives(uses).map(|o| o.contains_key(name)),
            };
            p.triggers.iter().map(of).collect::<Option<Vec<_>>>()?.contains(&true)
        }
        ("inputs", name) => {
            ["request", "link", "title"].contains(&name.as_str())
                || p.triggers.iter().any(|t| t.inputs.contains_key(name))
        }
        ("steps", id) => gives(&p.steps.iter().find(|s| s.id == *id)?.uses)?.contains_key(q.get(3)?),
        _ => return None,
    };
    (!said).then(|| format!("nothing says that it gives `{}`. Without a value this step is left out", q.join(".")))
}

fn entry(uses: &str, kind: Kind, with: &Obj, known: &Known, bad: &mut dyn FnMut(String)) {
    let (name, v) = at(uses);
    let Some((k, major, e, dev)) = known.entries.get(name) else {
        return bad(format!("extension `{name}` is not installed"));
    };
    if *k != kind {
        return bad(format!("`{name}` is a {k:?}, not a {kind:?}").to_lowercase());
    }
    match v {
        None => bad(format!("pin the version: `{name}@{major}`")),
        Some(v) if v != *major && !dev => bad(format!("`{name}` is installed as version {major}, not {v}")),
        _ => {}
    }
    for (key, f) in &e.config {
        if f.required && f.default.is_null() && with.get(key).is_none_or(|x| x.is_null() || x == "") {
            bad(format!(
                "`with.{key}` is needed{}",
                match f.title.to("en") {
                    "" => String::new(),
                    t => format!(" ({t})"),
                }
            ));
        }
    }
    for (key, x) in with {
        match e.config.get(key) {
            None => bad(format!("`{name}` has no setting called `{key}`")),
            Some(f) if f.kind == "secret" && x.is_string() => {
                let owner = split(uses).map(|s| s.0);
                refused(x.as_str().unwrap_or(""), owner).into_iter().for_each(&mut *bad)
            }
            Some(_) if x.as_str().is_some_and(|s| s.contains("${{")) || x.is_null() => {}
            Some(f) => {
                let ok = match f.kind.as_str() {
                    "number" => x.is_number(),
                    "boolean" => x.is_boolean(),
                    "list" => x.is_array(),
                    "object" => x.is_object(),
                    _ => x.is_string() || x.is_number(),
                };
                if !ok {
                    bad(format!("`with.{key}` should be {}", f.kind))
                }
                if !f.choices.is_empty() && !f.choices.contains(x) {
                    bad(format!(
                        "`with.{key}` has to be one of {}",
                        f.choices.iter().map(expr::text).collect::<Vec<_>>().join(", ")
                    ))
                }
            }
        }
    }
}

/// Runners that come with the app and the models offered for each.
pub const EFFORTS: [&str; 5] = ["low", "medium", "high", "xhigh", "max"];
pub const RESULT_PARTS: [&str; 8] =
    ["conclusion", "body", "decisions", "risks", "checks", "files", "findings", "verdict"];

pub fn check_agent(a: &Agent, connections: &[Connection], known: &Known) -> Vec<Issue> {
    let mut out = vec![];
    let mut bad = |m: String| out.push(Issue::plain(m));
    if a.name.trim().is_empty() {
        bad("give the agent a `name`".into())
    }
    let tool = tools::find(&a.runner);
    if tool.is_none() && a.runner != "demo" && known.entries.get(at(&a.runner).0).is_none_or(|e| e.0 != Kind::Runner) {
        let names: Vec<&str> = tools::TOOLS.iter().map(|t| t.runner).collect();
        bad(format!("`runner` is one of {} or an installed runner extension", names.join(", ")))
    }
    let m = a.model.to_lowercase();
    match a.runner.as_str() {
        "claude-code" if m.starts_with("gpt") => bad(format!("Claude Code cannot run `{}`", a.model)),
        "codex" if m.starts_with("claude") => bad(format!("Codex cannot run `{}`", a.model)),
        _ => {}
    }
    if let Some(e) = &a.effort
        && !EFFORTS.contains(&e.as_str())
    {
        bad(format!("`effort` is one of {}", EFFORTS.join(", ")))
    }
    if tool.is_none() && a.connection.is_some() {
        bad("`connection` is for Claude Code and Codex. A runner extension has secrets of its own".into())
    } else if let Some(c) = a.connection.as_ref().filter(|c| *c != LOGIN) {
        match connections.iter().find(|x| &x.id == c) {
            None => bad(format!("there is no connection called `{c}`")),
            Some(x) if tool.is_some_and(|t| t.provider != x.provider) => {
                bad(format!("connection `{c}` is for the other provider"))
            }
            _ => {}
        }
    }
    for (name, m) in &a.mcp {
        if !valid_id(name) {
            bad(format!("MCP name `{name}` uses a-z, 0-9, - and _"))
        }
        if m.command.is_some() == m.url.is_some() {
            bad(format!("MCP `{name}` needs either `command` or `url`"))
        }
        mcp_secrets(name, m).into_iter().for_each(&mut bad);
    }
    harness(&a.harness, &mut bad);
    if a.harness.network == Some(true) {
        let warn = |m: &str| Issue::plain(m).warn();
        match a.runner.as_str() {
            "claude-code" => out.push(warn(
                "with `network: true` this agent's shell can reach the internet and the sign-ins saved on this \
                 computer",
            )),
            // Its sandbox has no list of what may not be read.
            "codex" => out.push(warn(
                "with `network: true` this agent's shell can read every file that you can read, and reach the internet",
            )),
            _ => {}
        }
    }
    out
}

fn harness(h: &Harness, bad: &mut dyn FnMut(String)) {
    for c in &h.checks {
        if c.run.trim().is_empty() {
            bad("a harness check needs a command in `run`".into())
        }
    }
    for c in h.checks.iter().map(|c| &c.run).chain(&h.before) {
        match expr::paths(c) {
            Err(e) => bad(e.to_string()),
            Ok(ps) => {
                for p in ps {
                    if p[0] != "repository" {
                        bad(format!("harness commands can only read `repository`, not `{}`", p.join(".")))
                    }
                }
            }
        }
    }
    if h.max_rounds.is_some_and(|r| r > 10) {
        bad("harness `max_rounds` can be 10 at most".into())
    }
    for g in h.allow_paths.iter().chain(&h.deny_paths) {
        if globset::Glob::new(g).is_err() {
            bad(format!("`{g}` is not a valid path pattern"))
        }
    }
    for r in &h.require {
        if !RESULT_PARTS.contains(&r.as_str()) {
            bad(format!("harness `require: {r}` is not one of {}", RESULT_PARTS.join(", ")))
        }
    }
}

/// No trigger asks more often than this.
pub const SOONEST: chrono::Duration = chrono::Duration::seconds(10);

pub fn duration(s: &str) -> Option<chrono::Duration> {
    let s = s.trim();
    let n: i64 = s.get(..s.len().checked_sub(1)?)?.trim().parse().ok().filter(|n| (1..=100_000).contains(n))?;
    Some(match s.chars().last()? {
        's' => chrono::Duration::seconds(n),
        'm' => chrono::Duration::minutes(n),
        'h' => chrono::Duration::hours(n),
        'd' => chrono::Duration::days(n),
        _ => return None,
    })
}

/// Settings with the defaults from the extension filled in.
pub fn with_defaults(with: &Obj, config: &BTreeMap<String, Field>) -> Obj {
    let mut out = with.clone();
    for (k, f) in config {
        if !f.default.is_null() && out.get(k).is_none_or(Value::is_null) {
            out.insert(k.clone(), f.default.clone());
        }
    }
    out
}

/// Names that mean something else before a slash: `core/http`, or `connection/main` for the key of a model.
const OURS: [&str; 7] = ["connection", "core", "demo", "login", "any", "weir", crate::host::HOST];

/// What a setting or an output can be.
const TYPES: [&str; 7] = ["string", "text", "number", "boolean", "list", "secret", "object"];

pub fn check_manifest(m: &Manifest) -> Vec<String> {
    let mut out = vec![];
    if m.api != 1 {
        out.push(format!("`api: {}` is not supported by this version of Weir. It speaks api 1", m.api))
    }
    if !valid_id(&m.name) {
        out.push("`name` uses a-z, 0-9, - and _".into())
    }
    if OURS.contains(&m.name.as_str()) {
        out.push(format!("`{}` is a name that Weir uses itself. Choose another one", m.name))
    }
    let v: Vec<_> = m.version.split('.').collect();
    if v.len() != 3 || v.iter().any(|x| x.parse::<u32>().is_err()) {
        out.push("`version` looks like 1.2.0".into())
    }
    if m.run.is_empty() {
        out.push("`run` is the command that starts the extension".into())
    }
    for (k, f) in &m.settings {
        match f.kind.as_str() {
            "secret" if m.permissions.secrets.contains(k) => {}
            "secret" => out.push(format!("`settings.{k}` is a secret, so `permissions.secrets` has to list it too")),
            kind if TYPES.contains(&kind) => {}
            kind => out.push(format!("`settings.{k}` has the unknown type `{kind}`")),
        }
    }
    for p in m.provides.iter().filter(|p| *p != crate::host::HOST) {
        out.push(format!("`provides: {p}` is no interface of this version of Weir. It has `host`"))
    }
    if crate::host::is_one(m) {
        out.extend(crate::host::lacks(m))
    }
    for s in m.permissions.secrets.iter().filter(|s| s.contains('/')) {
        out.push(format!(
            "`permissions.secrets` has `{s}`. An extension has secrets of its own, so write the name alone"
        ))
    }
    let mut ids = HashSet::new();
    for (kind, list) in
        [("trigger", &m.triggers), ("step", &m.steps), ("runner", &m.runners), ("notifier", &m.notifiers)]
    {
        for e in list {
            if !valid_id(&e.id) {
                out.push(format!("{kind} id `{}` uses a-z, 0-9, - and _", e.id))
            }
            if !ids.insert(&e.id) {
                out.push(format!("two entries are called `{}`", e.id))
            }
            if kind == "trigger" && e.mode != "poll" {
                out.push(format!(
                    "trigger `{}` needs `mode: poll`. This version of Weir asks for news and cannot be called \
                     from outside",
                    e.id
                ))
            }
            match duration(&e.every) {
                None if !e.every.is_empty() => out.push(format!("`every: {}` looks like `5m`", e.every)),
                Some(d) if d < SOONEST => out.push(format!("`every: {}` has to be `10s` or more", e.every)),
                _ => {}
            }
            for (k, f) in e.config.iter().chain(&e.output) {
                if !TYPES.contains(&f.kind.as_str()) {
                    out.push(format!("`{}.{k}` has the unknown type `{}`", e.id, f.kind))
                }
            }
        }
    }
    if ids.is_empty() {
        out.push("add a trigger, step, runner or notifier".into())
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn known() -> Known {
        let mut k = Known::default();
        for a in ["architect", "reviewer", "security", "developer"] {
            k.agents.insert(a.into(), vec![1, 2]);
        }
        k
    }
    const BASE: &str = "\
version: 1
name: base
steps:
  - id: design
    use: core/agent
    agents: [architect@2]
  - id: review
    use: core/agent
    agents: [reviewer@1, security@1]
    pass: all
    lock: true
  - id: plan
    use: core/approval
    show: [design, review]
    chat_with: design
    seats: 1
    lock: true
  - id: dev
    use: core/agent
    writes: code
    agents: [developer@1]
";

    #[test]
    fn a_correct_file_has_no_issues() {
        let p: Pipeline = parse(BASE).unwrap();
        assert_eq!(check(&p, BASE, &known()), vec![]);
    }

    #[test]
    fn unknown_keys_point_at_their_line() {
        let e = parse::<Pipeline>(&BASE.replace("    pass: all\n", "    passs: all\n")).unwrap_err();
        assert_eq!(e.line, Some(10), "{e:?}");
        assert!(e.message.contains("passs"), "{e:?}");
    }

    #[test]
    fn a_locked_step_cannot_be_weakened() {
        for (weak, why) in [
            ("agents: [reviewer@1]", "removed"),
            ("pass: any", "every reviewer"),
            ("mode: observe", "observe"),
            ("when: ${{ change.small }}", "when"),
            ("after: dev", "moved"),
            ("use: core/command", "kind"),
        ] {
            let text = format!("version: 1\nname: mine\nextends: base@1\nsteps:\n  - id: review\n    {weak}\n");
            let (_, issues) = join(parse(&text).unwrap(), parse(BASE).unwrap(), &text);
            assert!(issues.iter().any(|i| i.message.contains(why) && i.line == Some(5)), "{weak}: {issues:?}");
        }
        let text = "version: 1\nname: mine\nextends: base@1\nsteps:\n  - { id: plan, seats: 0 }\n";
        assert_eq!(join(parse(text).unwrap(), parse(BASE).unwrap(), text).1.len(), 1);
    }

    #[test]
    fn a_locked_step_can_be_made_stricter_and_steps_can_be_added() {
        let text = "\
version: 1
name: mine
extends: base@1
steps:
  - id: review
    agents: [reviewer@2, security@2, architect@1]
  - id: lint
    after: dev
    use: core/command
    with: { run: make lint }
  - id: unit
    use: core/command
    with: { run: make test }
";
        let (p, issues) = join(parse(text).unwrap(), parse(BASE).unwrap(), text);
        assert_eq!(issues, vec![]);
        assert_eq!(
            p.steps.iter().map(|s| s.id.as_str()).collect::<Vec<_>>(),
            ["design", "review", "plan", "dev", "lint", "unit"]
        );
        assert_eq!(p.steps[1].agents.len(), 3);
        assert_eq!(check(&p, text, &known()), vec![]);
    }

    #[test]
    fn mistakes_are_named() {
        for (from, to, want) in [
            ("architect@2", "architect", "pin a version"),
            ("architect@2", "architect@9", "no version 9"),
            ("architect@2", "nobody@1", "no agent called"),
            ("chat_with: design", "chat_with: dev", "earlier agent step"),
            ("show: [design, review]", "show: [dev]", "not an earlier step"),
            ("id: dev", "id: plan", "two steps"),
            ("use: core/approval", "use: core/aproval", "does not exist"),
        ] {
            let t = BASE.replacen(from, to, 1);
            let p: Pipeline = parse(&t).unwrap();
            assert!(check(&p, &t, &known()).iter().any(|i| i.message.contains(want)), "{to}");
        }
    }

    #[test]
    fn outside_text_cannot_reach_a_command_line() {
        let t = r#"version: 1
name: x
steps:
  - id: a
    use: core/command
    with: { run: "echo ${{ event.body }}" }
"#;
        let p: Pipeline = parse(t).unwrap();
        assert!(check(&p, t, &known())[0].message.contains("with.env"));
    }
}

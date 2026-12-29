//! The files people write: pipelines, agents, repositories, extensions.
//!
//! Every struct rejects unknown keys, so a typo is an error with a line number
//! instead of a setting that silently does nothing.

use std::collections::BTreeMap;

use serde::{Deserialize, Deserializer, Serialize, de};
use serde_json::{Map, Value};

pub type Obj = Map<String, Value>;

fn is_default<T: Default + PartialEq>(v: &T) -> bool {
    *v == T::default()
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Pipeline {
    pub version: u32,
    pub name: String,
    #[serde(default, skip_serializing_if = "is_default")]
    pub description: String,
    /// A team standard this pipeline builds on, such as `development@7`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub extends: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repository: Option<String>,
    /// Told to every agent in this pipeline.
    #[serde(default, skip_serializing_if = "is_default")]
    pub instructions: String,
    #[serde(default, skip_serializing_if = "is_default")]
    pub context: Vec<Context>,
    #[serde(default, skip_serializing_if = "is_default")]
    pub triggers: Vec<Trigger>,
    #[serde(default, skip_serializing_if = "is_default")]
    pub notify: Vec<Notify>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limits: Option<Limits>,
    #[serde(default)]
    pub steps: Vec<Step>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Trigger {
    #[serde(rename = "use")]
    pub uses: String,
    #[serde(default, rename = "with", skip_serializing_if = "is_default")]
    pub with: Obj,
    /// Event values mapped to run inputs. `request` is what agents read first.
    #[serde(default, skip_serializing_if = "is_default")]
    pub inputs: BTreeMap<String, String>,
    /// `now` (default) ignores what already exists when the trigger is switched on.
    #[serde(default, skip_serializing_if = "is_default")]
    pub start_from: StartFrom,
}

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum StartFrom {
    #[default]
    Now,
    Existing,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Notify {
    #[serde(rename = "use")]
    pub uses: String,
    #[serde(default, rename = "with", skip_serializing_if = "is_default")]
    pub with: Obj,
    /// `waiting`, `failed`, `done`. Empty means all of them.
    #[serde(default, skip_serializing_if = "is_default")]
    pub on: Vec<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Step {
    pub id: String,
    #[serde(default, skip_serializing_if = "is_default")]
    pub name: String,
    #[serde(default, rename = "use", skip_serializing_if = "is_default")]
    pub uses: String,
    #[serde(default, skip_serializing_if = "is_default")]
    pub group: String,
    #[serde(default, rename = "with", skip_serializing_if = "is_default")]
    pub with: Obj,
    #[serde(default, skip_serializing_if = "is_default")]
    pub instructions: String,
    #[serde(default, skip_serializing_if = "is_default")]
    pub agents: Vec<AgentUse>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub run: Option<RunMode>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pass: Option<Pass>,
    #[serde(default, skip_serializing_if = "is_default", deserialize_with = "one_or_many")]
    pub input: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub writes: Option<Writes>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub save_as: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub when: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub on_fail: Option<OnFail>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mode: Option<Mode>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limits: Option<Limits>,
    // approval
    #[serde(default, skip_serializing_if = "is_default")]
    pub show: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chat_with: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seats: Option<Seats>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub due: Option<String>,
    /// Seconds an approval can be taken back. Defaults to 60 before a step that changes something outside.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub undo_window: Option<u32>,
    // team standards
    #[serde(default, skip_serializing_if = "is_default")]
    pub lock: bool,
    /// Where an added step goes when the pipeline extends a standard.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub after: Option<String>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum RunMode {
    Parallel,
    Sequence,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Pass {
    All,
    Any,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Writes {
    None,
    Code,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    Enforce,
    Observe,
}

/// How many people must approve: `1`, `0`, or `risk` to decide from the change.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Seats {
    Count(u8),
    Risk,
}

impl Serialize for Seats {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        match self {
            Seats::Count(n) => s.serialize_u8(*n),
            Seats::Risk => s.serialize_str("risk"),
        }
    }
}
impl<'de> Deserialize<'de> for Seats {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct V;
        impl de::Visitor<'_> for V {
            type Value = Seats;
            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                f.write_str("0, 1 or `risk`")
            }
            fn visit_u64<E: de::Error>(self, n: u64) -> Result<Seats, E> {
                if n <= 1 {
                    Ok(Seats::Count(n as u8))
                } else {
                    Err(E::custom("one app has one approver, so seats is 0, 1 or `risk`"))
                }
            }
            fn visit_i64<E: de::Error>(self, n: i64) -> Result<Seats, E> {
                self.visit_u64(u64::try_from(n).unwrap_or(99))
            }
            fn visit_str<E: de::Error>(self, s: &str) -> Result<Seats, E> {
                if s == "risk" {
                    return Ok(Seats::Risk);
                }
                s.parse().map_err(|_| E::custom("seats is 0, 1 or `risk`")).and_then(|n| self.visit_u64(n))
            }
        }
        d.deserialize_any(V)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct OnFail {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub back_to: Option<String>,
    #[serde(default = "two")]
    pub max: u32,
    #[serde(default)]
    pub then: Then,
}
fn two() -> u32 {
    2
}

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Then {
    #[default]
    Ask,
    Stop,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Limits {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub minutes: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cost_usd: Option<f64>,
}

/// An agent placed into a step: `architect@5`, or the same with additions.
#[derive(Debug, Clone, Default, Serialize, PartialEq)]
pub struct AgentUse {
    #[serde(rename = "use")]
    pub uses: String,
    #[serde(skip_serializing_if = "is_default")]
    pub add: AgentAdd,
}
impl<'de> Deserialize<'de> for AgentUse {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Full {
            #[serde(rename = "use")]
            uses: String,
            #[serde(default)]
            add: AgentAdd,
        }
        struct V;
        impl<'de> de::Visitor<'de> for V {
            type Value = AgentUse;
            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                f.write_str("`agent@version` or `{ use, add }`")
            }
            fn visit_str<E>(self, s: &str) -> Result<AgentUse, E> {
                Ok(AgentUse { uses: s.into(), add: AgentAdd::default() })
            }
            fn visit_map<A: de::MapAccess<'de>>(self, m: A) -> Result<AgentUse, A::Error> {
                let f = Full::deserialize(de::value::MapAccessDeserializer::new(m))?;
                Ok(AgentUse { uses: f.uses, add: f.add })
            }
        }
        d.deserialize_any(V)
    }
}

/// Settings that apply to an agent in one step only.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct AgentAdd {
    #[serde(default, skip_serializing_if = "is_default")]
    pub instructions: String,
    #[serde(default, skip_serializing_if = "is_default")]
    pub context: Vec<Context>,
    #[serde(default, skip_serializing_if = "is_default")]
    pub tools: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub effort: Option<String>,
    /// Can only make the agent's own harness stricter.
    #[serde(default, skip_serializing_if = "is_default")]
    pub harness: Harness,
}

/// Limits the core enforces on an agent, whatever runs it. The agent cannot
/// finish a step until every one of them holds.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Harness {
    /// Commands run first. The agent gets their output.
    #[serde(default, skip_serializing_if = "is_default")]
    pub before: Vec<String>,
    /// Commands that have to pass before the agent may finish.
    #[serde(default, skip_serializing_if = "is_default")]
    pub checks: Vec<Check>,
    /// How many times a failure goes back to the agent. Default 2.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_rounds: Option<u32>,
    /// The only paths it may change. Empty means any.
    #[serde(default, skip_serializing_if = "is_default")]
    pub allow_paths: Vec<String>,
    /// Paths it may never change. Changes there are undone.
    #[serde(default, skip_serializing_if = "is_default")]
    pub deny_paths: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_files: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_lines: Option<u32>,
    /// Whether commands the agent runs may use the internet. Off unless switched on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub network: Option<bool>,
    /// Parts of the result that may not be empty, such as `risks` or `checks`.
    #[serde(default, skip_serializing_if = "is_default")]
    pub require: Vec<String>,
}

#[derive(Debug, Clone, Default, Serialize, PartialEq)]
pub struct Check {
    #[serde(skip_serializing_if = "is_default")]
    pub name: String,
    pub run: String,
}
impl<'de> Deserialize<'de> for Check {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Full {
            #[serde(default)]
            name: String,
            run: String,
        }
        struct V;
        impl<'de> de::Visitor<'de> for V {
            type Value = Check;
            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                f.write_str("a command or `{ name, run }`")
            }
            fn visit_str<E>(self, s: &str) -> Result<Check, E> {
                Ok(Check { name: String::new(), run: s.into() })
            }
            fn visit_map<A: de::MapAccess<'de>>(self, m: A) -> Result<Check, A::Error> {
                let f = Full::deserialize(de::value::MapAccessDeserializer::new(m))?;
                Ok(Check { name: f.name, run: f.run })
            }
        }
        d.deserialize_any(V)
    }
}
impl Check {
    pub fn label(&self) -> &str {
        if self.name.is_empty() { &self.run } else { &self.name }
    }
}

impl Harness {
    /// Both sets of limits at once. Lists add up and numbers take the smaller one.
    /// `allow_paths` cannot be merged into one list: a path has to satisfy both.
    pub fn stricter(&self, o: &Harness) -> Harness {
        let join = |a: &[String], b: &[String]| {
            let mut v = a.to_vec();
            for x in b {
                if !v.contains(x) {
                    v.push(x.clone())
                }
            }
            v
        };
        let least = |a: Option<u32>, b: Option<u32>| match (a, b) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        };
        let mut checks = self.checks.clone();
        for c in &o.checks {
            if !checks.contains(c) {
                checks.push(c.clone())
            }
        }
        Harness {
            before: join(&self.before, &o.before),
            checks,
            max_rounds: least(self.max_rounds, o.max_rounds),
            max_files: least(self.max_files, o.max_files),
            max_lines: least(self.max_lines, o.max_lines),
            allow_paths: if self.allow_paths.is_empty() { o.allow_paths.clone() } else { self.allow_paths.clone() },
            deny_paths: join(&self.deny_paths, &o.deny_paths),
            network: if o.network == Some(false) { Some(false) } else { self.network },
            require: join(&self.require, &o.require),
        }
    }
}

/// Something an agent reads: a file path, or `{ name, text | file | url }`.
#[derive(Debug, Clone, Default, Serialize, PartialEq)]
pub struct Context {
    #[serde(skip_serializing_if = "is_default")]
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub file: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
}
impl<'de> Deserialize<'de> for Context {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Full {
            #[serde(default)]
            name: String,
            text: Option<String>,
            file: Option<String>,
            url: Option<String>,
        }
        struct V;
        impl<'de> de::Visitor<'de> for V {
            type Value = Context;
            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                f.write_str("a file path or `{ name, text | file | url }`")
            }
            fn visit_str<E>(self, s: &str) -> Result<Context, E> {
                Ok(Context { file: Some(s.into()), ..Default::default() })
            }
            fn visit_map<A: de::MapAccess<'de>>(self, m: A) -> Result<Context, A::Error> {
                let f = Full::deserialize(de::value::MapAccessDeserializer::new(m))?;
                if [f.text.is_some(), f.file.is_some(), f.url.is_some()].iter().filter(|x| **x).count() != 1 {
                    return Err(de::Error::custom("give exactly one of text, file or url"));
                }
                Ok(Context { name: f.name, text: f.text, file: f.file, url: f.url })
            }
        }
        d.deserialize_any(V)
    }
}
impl Context {
    pub fn label(&self) -> String {
        if !self.name.is_empty() {
            return self.name.clone();
        }
        self.file.clone().or_else(|| self.url.clone()).unwrap_or_else(|| "text".into())
    }
}

fn one_or_many<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<String>, D::Error> {
    struct V;
    impl<'de> de::Visitor<'de> for V {
        type Value = Vec<String>;
        fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
            f.write_str("text or a list of text")
        }
        fn visit_str<E>(self, s: &str) -> Result<Vec<String>, E> {
            Ok(vec![s.into()])
        }
        fn visit_seq<A: de::SeqAccess<'de>>(self, mut s: A) -> Result<Vec<String>, A::Error> {
            let mut v = vec![];
            while let Some(x) = s.next_element()? {
                v.push(x)
            }
            Ok(v)
        }
    }
    d.deserialize_any(V)
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Agent {
    pub name: String,
    #[serde(default, skip_serializing_if = "is_default")]
    pub description: String,
    /// `claude-code`, `codex`, `demo`, or an extension runner `<ext>/<id>@<major>`.
    pub runner: String,
    #[serde(default, skip_serializing_if = "is_default")]
    pub model: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub effort: Option<String>,
    /// A connection from `weir.yml`, or `login` for the tool's own sign-in. Left out, it is what `access` says there.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub connection: Option<String>,
    #[serde(default, skip_serializing_if = "is_default")]
    pub instructions: String,
    #[serde(default, skip_serializing_if = "is_default")]
    pub context: Vec<Context>,
    /// Extra tools by name, such as `Bash(npm test)` or `WebSearch`.
    #[serde(default, skip_serializing_if = "is_default")]
    pub tools: Vec<String>,
    #[serde(default, skip_serializing_if = "is_default")]
    pub mcp: BTreeMap<String, Mcp>,
    #[serde(default, skip_serializing_if = "is_default")]
    pub harness: Harness,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limits: Option<Limits>,
    #[serde(default, skip_serializing_if = "is_default")]
    pub color: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Mcp {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub command: Option<String>,
    #[serde(default, skip_serializing_if = "is_default")]
    pub args: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    /// Environment or header name to the name of a saved secret.
    #[serde(default, skip_serializing_if = "is_default")]
    pub secrets: BTreeMap<String, String>,
    /// Tools of this server the agent may call. Empty means every tool.
    #[serde(default, skip_serializing_if = "is_default")]
    pub allow: Vec<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Repository {
    pub name: String,
    pub path: String,
    #[serde(default = "main_branch")]
    pub base: String,
    #[serde(default, skip_serializing_if = "is_default")]
    pub instructions: String,
    #[serde(default, skip_serializing_if = "is_default")]
    pub context: Vec<Context>,
    /// Named commands. Steps read them as `${{ repository.commands.test }}`.
    #[serde(default, skip_serializing_if = "is_default")]
    pub commands: BTreeMap<String, String>,
    /// Globs that always take the full path, however small the change is.
    #[serde(default, skip_serializing_if = "is_default")]
    pub protected: Vec<String>,
    /// More folders its commands may write to, such as a package cache.
    #[serde(default, skip_serializing_if = "is_default")]
    pub writable: Vec<String>,
    /// Files and folders in the home folder that its commands and agents may read, such as `~/.npmrc`.
    #[serde(default, skip_serializing_if = "is_default")]
    pub readable: Vec<String>,
    /// The extension that opens its pull requests. Empty finds it by the address of `origin`, `none` is none.
    #[serde(default, skip_serializing_if = "is_default")]
    pub host: String,
}
fn main_branch() -> String {
    "main".into()
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Settings {
    #[serde(default)]
    pub name: String,
    /// The language agents write in: `ko` or `en`.
    #[serde(default, skip_serializing_if = "is_default")]
    pub language: String,
    #[serde(default, skip_serializing_if = "is_default")]
    pub instructions: String,
    #[serde(default, skip_serializing_if = "is_default")]
    pub context: Vec<Context>,
    #[serde(default, skip_serializing_if = "is_default")]
    pub protected: Vec<String>,
    #[serde(default, skip_serializing_if = "is_default")]
    pub connections: Vec<Connection>,
    /// The connection for every agent that has not chosen one itself. Without an entry it is the tool's own sign-in.
    #[serde(default, skip_serializing_if = "is_default")]
    pub access: BTreeMap<Provider, String>,
    /// What is filled in once for an extension, by its name.
    #[serde(default, skip_serializing_if = "is_default")]
    pub extensions: BTreeMap<String, Obj>,
    /// The folder for the checkouts of runs. Empty is one in the data of the app.
    #[serde(default, skip_serializing_if = "is_default")]
    pub trees: String,
    /// Folders of extensions being developed, loaded in place.
    #[serde(default, skip_serializing_if = "is_default")]
    pub develop: Vec<String>,
    /// How many files still count as a small change. Default 3.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub small_files: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_runs: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_agents: Option<usize>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Connection {
    pub id: String,
    pub name: String,
    pub provider: Provider,
    #[serde(default, skip_serializing_if = "is_default")]
    pub base_url: String,
    /// Model names this endpoint uses, when they differ from the public ones.
    #[serde(default, skip_serializing_if = "is_default")]
    pub models: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub monthly_usd: Option<f64>,
}

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "lowercase")]
pub enum Provider {
    #[default]
    Claude,
    Openai,
}

impl Connection {
    pub fn address_problem(&self) -> Option<&'static str> {
        if self.base_url.is_empty() { None } else { crate::address::unsafe_for_secrets(&self.base_url) }
    }
}
/// Text in an extension's manifest: one text, or one for each language (`{ en: …, ko: … }`).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(untagged)]
pub enum Words {
    One(String),
    Each(BTreeMap<String, String>),
}
impl Default for Words {
    fn default() -> Self {
        Words::One(String::new())
    }
}
impl Words {
    pub fn to(&self, language: &str) -> &str {
        match self {
            Words::One(s) => s,
            Words::Each(m) => {
                m.get(language).or_else(|| m.get("en")).or_else(|| m.values().next()).map_or("", String::as_str)
            }
        }
    }
}

/// `extension.yml`.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct Manifest {
    pub api: u32,
    pub name: String,
    pub version: String,
    #[serde(default)]
    pub title: Words,
    #[serde(default)]
    pub description: Words,
    pub run: Vec<String>,
    #[serde(default)]
    pub triggers: Vec<Entry>,
    #[serde(default)]
    pub steps: Vec<Entry>,
    #[serde(default)]
    pub runners: Vec<Entry>,
    #[serde(default)]
    pub notifiers: Vec<Entry>,
    #[serde(default)]
    pub permissions: Permissions,
    /// What is filled in once for the whole extension, such as the address of the service. Every entry gets it.
    #[serde(default)]
    pub settings: BTreeMap<String, Field>,
    /// Interfaces of Weir that it takes the part of: `host` for a place that keeps code.
    #[serde(default)]
    pub provides: Vec<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct Permissions {
    #[serde(default)]
    pub network: Vec<String>,
    #[serde(default)]
    pub secrets: Vec<String>,
    /// Commands on this computer the extension runs, such as `gh`.
    #[serde(default)]
    pub commands: Vec<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct Entry {
    pub id: String,
    #[serde(default)]
    pub title: Words,
    #[serde(default)]
    pub description: Words,
    /// Triggers: `poll` or `webhook`.
    #[serde(default)]
    pub mode: String,
    #[serde(default)]
    pub every: String,
    #[serde(default)]
    pub config: BTreeMap<String, Field>,
    #[serde(default)]
    pub output: BTreeMap<String, Field>,
    #[serde(default)]
    pub changes_outside: bool,
    #[serde(default)]
    pub minutes: Option<f64>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct Field {
    #[serde(default, rename = "type")]
    pub kind: String,
    #[serde(default)]
    pub title: Words,
    #[serde(default)]
    pub help: Words,
    #[serde(default)]
    pub required: bool,
    #[serde(default)]
    pub default: Value,
    #[serde(default, rename = "enum")]
    pub choices: Vec<Value>,
}

/// `name@7` or `ext/id@1` split into the name and the version.
pub fn at(s: &str) -> (&str, Option<u32>) {
    match s.rsplit_once('@') {
        Some((n, v)) => (n, v.parse().ok()),
        None => (s, None),
    }
}

impl Step {
    pub fn is_agent(&self) -> bool {
        self.uses == "core/agent"
    }
    pub fn is_approval(&self) -> bool {
        self.uses == "core/approval"
    }
    /// Whether the agents of this step have to say if something is good enough: it can send the work back to an earlier
    /// step, or it says how many of them have to pass. A review without an answer is not one that has passed.
    pub fn judges(&self) -> bool {
        let back = self.on_fail.as_ref().and_then(|f| f.back_to.as_deref()).is_some_and(|b| b != self.id);
        self.uses == "core/agent"
            && !self.writes_code()
            && self.mode != Some(Mode::Observe)
            && (back || self.pass.is_some())
    }
    pub fn writes_code(&self) -> bool {
        self.writes == Some(Writes::Code)
    }
    pub fn title(&self) -> &str {
        if self.name.is_empty() { &self.id } else { &self.name }
    }
}

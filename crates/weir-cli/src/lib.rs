//! `weir`: write extensions, check files, start runs, or serve the window to a browser.
//!
//! There is no command that approves anything. Approving takes a person at the window.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, Result, bail};
use serde_json::{Value, json};
use weir_core::engine::{Core, Options};
use weir_core::secrets::{Keychain, Memory, Secrets};
use weir_core::ws::Workspace;
use weir_core::{ext, scaffold};

mod serve;

const HELP: &str = "weir: pipelines of agents that people supervise

  weir ext new <name> [--kind trigger|step|notifier|host|runner] [--lang js|python|shell]
                                  make an extension that already works
  weir ext check <folder>         run its example inputs and check the contract
  weir ext install <folder>       copy it into Weir
  weir check [file.yml]           check a pipeline or an agent, or all of them, and say what is wrong where
  weir run <pipeline> <request>   put work in the queue
  weir export <pipeline> [--all]  write it to a file, with its agents and rules
  weir import <file> <name>       bring one in as a draft
  weir serve [--port N] [--ui <folder>]
                                  run without the app, on this computer only

  --home <folder>  settings folder, ~/Weir if not given
  --data <folder>  runs and records";

struct Args {
    words: Vec<String>,
    flags: std::collections::HashMap<String, String>,
}
impl Args {
    fn read() -> Self {
        let (mut words, mut flags) = (vec![], std::collections::HashMap::new());
        let mut it = std::env::args().skip(1).peekable();
        while let Some(a) = it.next() {
            match a.strip_prefix("--") {
                Some(f) => {
                    let v = if f != "all" && it.peek().is_some_and(|n| !n.starts_with("--")) {
                        it.next().unwrap()
                    } else {
                        "true".into()
                    };
                    flags.insert(f.into(), v);
                }
                None => words.push(a),
            }
        }
        Args { words, flags }
    }
    fn word(&self, i: usize, what: &str) -> Result<&str> {
        self.words.get(i).map(String::as_str).with_context(|| format!("{what} is missing\n\n{HELP}"))
    }
}

/// `WEIR_SECRETS=memory` keeps them only as long as the program runs, for tests and for places without a keychain.
fn secrets(data: &Path) -> Arc<dyn Secrets> {
    if std::env::var("WEIR_SECRETS").is_ok_and(|v| v == "memory") {
        return Arc::new(Memory::default());
    }
    Arc::new(Keychain { index: data.join("secrets.json") })
}

fn settings_folder(a: &Args) -> Result<PathBuf> {
    let home = PathBuf::from(std::env::var_os("HOME").context("HOME is not set")?);
    Ok(a.flags.get("home").map_or_else(|| home.join("Weir"), PathBuf::from))
}

fn open(a: &Args) -> Result<Arc<Core>> {
    let home = PathBuf::from(std::env::var_os("HOME").context("HOME is not set")?);
    let data = a.flags.get("data").map_or_else(|| home.join("Library/Application Support/Weir"), PathBuf::from);
    Core::open(Options {
        home: settings_folder(a)?,
        secrets: secrets(&data),
        data,
        demo: std::env::var("WEIR_DEMO_SCRIPT")
            .ok()
            .and_then(|f| std::fs::read_to_string(f).ok())
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or(Value::Null),
        tick: Duration::from_millis(500),
    })
}

/// The words this program understands. The app uses this to tell a command from a double click.
pub const COMMANDS: [&str; 7] = ["ext", "check", "run", "export", "import", "serve", "help"];

pub async fn main() -> i32 {
    match go().await {
        Ok(ok) => {
            if ok {
                0
            } else {
                1
            }
        }
        Err(e) => {
            eprintln!("{e:#}");
            1
        }
    }
}

/// One file, or all of them when none is named. Says what is wrong and where, and whether it can be used like that.
/// It only reads files: opening the records would make this the program that moves the runs.
fn check(ws: &Workspace, file: Option<&Path>) -> Result<bool> {
    let agent = |name: String, text: &str| (name, ws.agent_issues(text));
    let pipeline = |name: String, text: &str| (name, ws.resolve(text).1);
    let all = match file {
        Some(f) => {
            let (text, name) = (std::fs::read_to_string(f)?, f.display().to_string());
            let kind = f.canonicalize()?.ancestors().nth(2).and_then(|d| d.file_name()?.to_str().map(String::from));
            vec![if kind.as_deref() == Some("agents") { agent(name, &text) } else { pipeline(name, &text) }]
        }
        None => {
            let agents = ws.agents().into_iter().map(|(id, versions)| {
                let v = versions.last().copied().unwrap_or(1);
                let name = format!("agents/{id}/{v}.yml");
                agent(name.clone(), &std::fs::read_to_string(ws.home.join(&name)).unwrap_or_default())
            });
            let pipelines = ws
                .pipelines()
                .into_iter()
                .map(|id| pipeline(format!("pipelines/{id}.yml"), &ws.pipeline_text(&id).unwrap_or_default()));
            agents.chain(pipelines).collect()
        }
    };
    for (name, issues) in &all {
        for i in issues {
            let line = i.line.map_or(String::new(), |l| format!(", line {l}"));
            println!("{} {name}{line}: {}", if i.error { "error" } else { "note " }, i.message)
        }
    }
    let wrong = all.iter().flat_map(|(_, i)| i).filter(|i| i.error).count();
    println!("{} checked, {wrong} to correct", all.len());
    Ok(wrong == 0)
}

async fn go() -> Result<bool> {
    let a = Args::read();
    match a.words.first().map(String::as_str) {
        None | Some("help") => println!("{HELP}"),
        Some("ext") => match a.word(1, "what to do")? {
            "new" => {
                let flag = |k: &str, d: &str| a.flags.get(k).cloned().unwrap_or_else(|| d.into());
                let p = scaffold::create(
                    &std::env::current_dir()?,
                    a.word(2, "a name")?,
                    &flag("kind", "trigger"),
                    &flag("lang", "js"),
                )?;
                let ws = Workspace { home: settings_folder(&a)? };
                if ws.home.join("weir.yml").exists() {
                    // As with the button in the app: it works in test runs from the first moment.
                    let mut s = ws.settings()?;
                    s.develop.push(p.canonicalize()?.to_string_lossy().into_owned());
                    ws.save_settings(&s)?;
                }
                println!("Made {}\nNext: weir ext check {}", p.display(), p.file_name().unwrap().to_string_lossy());
            }
            "check" => {
                let found = ext::self_check(a.word(2, "the folder")?.as_ref()).await;
                for f in &found {
                    println!("{} {:<28} {}", if f.ok { "ok  " } else { "FAIL" }, f.name, f.detail)
                }
                return Ok(found.iter().all(|f| f.ok));
            }
            "install" => {
                let x = open(&a)?.ws.install(a.word(2, "the folder")?.as_ref())?;
                println!("Installed {} {}", x.manifest.name, x.manifest.version);
            }
            o => bail!("there is no `weir ext {o}`\n\n{HELP}"),
        },
        Some("check") => return check(&Workspace { home: settings_folder(&a)? }, a.words.get(1).map(Path::new)),
        Some("run") => {
            let core = open(&a)?;
            let r = core
                .call(
                    "runs.start",
                    json!({"pipeline": a.word(1, "the pipeline")?, "request": a.word(2, "the request")?}),
                )
                .await?;
            println!(
                "Run {} is in the queue. {}",
                r["run"],
                if core.leads() { "Open the app to follow it." } else { "The app picks it up now." }
            );
        }
        Some("export") => {
            let core = open(&a)?;
            let id = a.word(1, "the pipeline")?;
            let all = a.flags.contains_key("all");
            let to = format!("{id}.{}", if all { "zip" } else { "yml" });
            let r = core.call("pipelines.export", json!({"id": id, "all": all, "to": to})).await?;
            println!("Wrote {}", r["to"].as_str().unwrap_or(""))
        }
        Some("import") => {
            let core = open(&a)?;
            let p = core.call("pipelines.preview", json!({"from": a.word(1, "the file")?})).await?;
            for (k, what) in [("agents", "agent"), ("extensions", "extension")] {
                for x in p[k].as_array().into_iter().flatten().filter(|x| x["state"] == "missing") {
                    println!("note  {what} {} is not here", x["use"].as_str().unwrap_or(""))
                }
            }
            // What it gets hold of, before anybody deploys it.
            for w in p["reach"].as_array().into_iter().flatten() {
                let to = w["to"].as_str().map_or(String::new(), |to| format!(", goes to {to}"));
                println!("note  {}: {}{to}", w["kind"].as_str().unwrap_or(""), w["text"].as_str().unwrap_or(""))
            }
            let r = core.call("pipelines.import", json!({"from": a.word(1, "")?, "id": a.word(2, "a name")?})).await?;
            println!("Imported as a draft: {}", r["id"].as_str().unwrap_or(""));
        }
        Some("serve") => {
            serve::run(
                open(&a)?,
                a.flags.get("port").and_then(|p| p.parse().ok()).unwrap_or(4317),
                a.flags.get("ui").map(PathBuf::from),
            )
            .await?
        }
        Some(o) => bail!("there is no `weir {o}`\n\n{HELP}"),
    }
    Ok(true)
}

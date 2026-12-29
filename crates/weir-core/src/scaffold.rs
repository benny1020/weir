//! `weir ext new`: a folder that works before the first edit.

use std::path::{Path, PathBuf};

use anyhow::{Result, bail};

use crate::check::valid_id;

const MJS: &str = include_str!("../../../templates/scaffold/weir.mjs");
const TYPES: &str = include_str!("../../../templates/scaffold/weir.d.mts");
const PY: &str = include_str!("../../../templates/scaffold/weir.py");

pub fn create(dir: &Path, name: &str, kind: &str, lang: &str) -> Result<PathBuf> {
    if !valid_id(name) {
        bail!("`{name}` is not a usable name: use a-z, 0-9, - and _")
    }
    let to = dir.join(name);
    if to.exists() {
        bail!("{} already exists", to.display())
    }
    let run = match lang {
        "js" => "[node, main.mjs]",
        "python" => "[python3, main.py]",
        "shell" => "[sh, main.sh]",
        _ => bail!("the language is js, python or shell"),
    };
    let kind = template(kind)?;
    let code = match lang {
        "js" => kind.js,
        "python" => kind.python,
        _ => kind.shell,
    };
    if code.is_empty() {
        bail!("this kind starts out in js or python")
    }
    let manifest = format!(
        r#"api: 1
name: {name}
version: 0.1.0
title: {name}
description: What this extension is for, in one line
run: {run}

{}
permissions:
  network: [{}]              # hosts it talks to, shown to whoever installs it
  secrets: [{}]              # names of saved secrets it needs, such as API_TOKEN
  commands: [{}]             # programs it runs on this computer
"#,
        (kind.entry)(),
        kind.asks[0],
        kind.asks[1],
        kind.asks[2],
    );
    let examples: std::collections::BTreeMap<String, serde_json::Value> = serde_json::from_str(kind.examples)?;
    let first = examples.keys().next().and_then(|n| n.split('.').next()).unwrap_or("").to_string();
    let mut files = vec![("extension.yml".to_string(), manifest), ("README.md".into(), readme(name, &first, lang))];
    files.extend(FOR_AI.map(|(n, t)| (n.to_string(), t.to_string())));
    for (n, x) in &examples {
        files.push((format!("fixtures/{n}.json"), serde_json::to_string_pretty(x)? + "\n"))
    }
    let mut add = |name: &str, text: &str| files.push((name.into(), text.into()));
    match lang {
        "js" => {
            add("weir.mjs", MJS);
            add("weir.d.mts", TYPES);
            add("main.mjs", code)
        }
        "python" => {
            add("weir.py", PY);
            add("main.py", code)
        }
        _ => add("main.sh", code),
    }
    for (n, t) in files {
        let p = to.join(n);
        std::fs::create_dir_all(p.parent().unwrap())?;
        std::fs::write(p, t)?;
    }
    Ok(to)
}

/// What differs from one kind of extension to another.
struct Template {
    /// The part of `extension.yml` that declares the entries.
    entry: fn() -> String,
    /// Example inputs by the name of their file. `weir ext check` runs them.
    examples: &'static str,
    /// The places, secrets and programs it starts out with.
    asks: [&'static str; 3],
    js: &'static str,
    python: &'static str,
    /// Empty when there is none.
    shell: &'static str,
}

macro_rules! template {
    ($kind:literal, $entry:expr, $asks:expr, $shell:expr) => {
        Template {
            entry: $entry,
            examples: include_str!(concat!("../../../templates/scaffold/", $kind, "/fixture.json")),
            asks: $asks,
            js: include_str!(concat!("../../../templates/scaffold/", $kind, "/main.mjs")),
            python: include_str!(concat!("../../../templates/scaffold/", $kind, "/main.py")),
            shell: $shell,
        }
    };
    ($kind:literal) => {
        template!(
            $kind,
            || include_str!(concat!("../../../templates/scaffold/", $kind, "/entry.yml")).into(),
            ["", "", ""],
            include_str!(concat!("../../../templates/scaffold/", $kind, "/main.sh"))
        )
    };
}

/// What `--kind` can be.
pub const KINDS: [&str; 5] = ["trigger", "step", "notifier", "runner", "host"];

fn template(kind: &str) -> Result<Template> {
    Ok(match kind {
        "trigger" => template!("trigger"),
        "step" => template!("step"),
        "notifier" => template!("notifier"),
        "runner" => template!("runner"),
        // Its steps are those of the interface, so they are taken from there.
        "host" => template!(
            "host",
            || {
                let (_, steps) = include_str!("host.yml").split_once("\nsteps:").unwrap_or_default();
                format!("{}\nsteps:{steps}", include_str!("../../../templates/scaffold/host/entry.yml"))
            },
            ["\"${{ settings.url }}\"", "API_TOKEN", "git"],
            ""
        ),
        _ => bail!("the kind is one of {}", KINDS.join(", ")),
    })
}

/// For people, and for an AI tool that is opened in the folder and asked to finish it.
fn readme(name: &str, id: &str, lang: &str) -> String {
    let (main, types) = match lang {
        "js" => ("main.mjs", "`weir.d.mts` has every type: what a method gets in `call`, and what it gives back.\n"),
        "python" => ("main.py", "`weir.py` has the classes to derive from, and says what is in `call`.\n"),
        _ => ("main.sh", "It reads one line of JSON and writes lines of JSON.\n"),
    };
    format!(
        "# {name}

An extension of Weir. {types}
1. Change `extension.yml`: what it is called, and what a person fills in. `config` is filled in for each pipeline, and \
`settings` once for the whole extension, such as an address. A secret goes there with `type: secret`, and into \
`permissions.secrets`.
2. Write what it does in `{main}`. Leave the other files of the kit as they are.
3. Put examples in `fixtures/{id}.<name>.json`: `params` go in, and `expect` (the result), `emits` (events), `wait` or \
`error` (a text in them) should come out. With `http` the answers of a service are part of the example, as \
`{{ \"GET /api/items?state=open\": [] }}`, and the real code runs without a network. Every entry needs one.
4. Check it until everything is ok: `weir ext check .`
5. Try it in a test run while it is still in this folder. Then raise `version` and install it: `weir ext install .`

What to keep to:

- A trigger emits everything it sees, each with an `id` that stays the same. One `id` starts one run, once.
- A step that sends, writes or deletes something elsewhere says `changes_outside: true`, and does nothing when \
`dry_run` is true.
- An error says what helps. People read it, and so does the agent that has to put it right.
- Secrets come from `call.secrets`, and never from a file or a log.

The whole guide: https://github.com/benny1020/weir/blob/main/docs/extensions.md
"
    )
}

/// Claude Code reads the one, Codex the other.
const FOR_AI: [(&str, &str); 2] = [
    ("AGENTS.md", "Read `README.md` in this folder before you change something, and finish with `weir ext check .`\n"),
    ("CLAUDE.md", "@README.md\n"),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn every_new_extension_passes_its_own_check() {
        let d = tempfile::tempdir().unwrap();
        let mut n = 0;
        for lang in ["js", "python", "shell"] {
            for kind in KINDS {
                if (kind, lang) == ("host", "shell") {
                    assert!(create(d.path(), "no", kind, lang).is_err());
                    continue;
                }
                let p = create(d.path(), &format!("{kind}-{lang}"), kind, lang).unwrap();
                let f = crate::ext::self_check(&p).await;
                assert!(f.len() >= 3 && f.iter().all(|f| f.ok), "{kind} {lang}: {f:#?}");
                n += 1;
            }
        }
        assert_eq!(n, 14);
    }

    #[tokio::test]
    async fn the_extensions_that_come_with_the_app_pass() {
        for n in crate::api::BUNDLED {
            let p = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../extensions").join(n);
            for (file, now) in [("weir.mjs", MJS), ("weir.d.mts", TYPES)] {
                assert_eq!(std::fs::read_to_string(p.join(file)).unwrap(), now, "{n} has an old copy of {file}");
            }
            let f = crate::ext::self_check(&p).await;
            assert!(f.iter().all(|f| f.ok), "{n}: {f:#?}");
        }
    }
}

//! `weir ext new`: a folder that works before the first edit.

use std::path::{Path, PathBuf};

use anyhow::{Result, bail};

use crate::check::valid_id;

const MJS: &str = include_str!("../../../templates/scaffold/weir.mjs");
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
    let (entry, id) = (kind.entry, kind.id);
    let manifest = format!(
        r#"api: 1
name: {name}
version: 0.1.0
title: {name}
description: What this extension is for, in one line
run: {run}

{entry}
permissions:
  network: []              # hosts it talks to, shown to whoever installs it
  secrets: []              # names of saved secrets it needs, such as API_TOKEN
"#
    );
    let example = format!("fixtures/{id}.example.json");
    let mut files =
        vec![("extension.yml", manifest), (&example, kind.fixture.into()), ("README.md", readme(name, id, lang))];
    match lang {
        "js" => files.extend([("weir.mjs", MJS.into()), ("main.mjs", kind.js.into())]),
        "python" => files.extend([("weir.py", PY.into()), ("main.py", kind.python.into())]),
        _ => files.push(("main.sh", kind.shell.into())),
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
    /// The part of `extension.yml` that declares the entry.
    entry: &'static str,
    /// The id of that entry, which also names the example input.
    id: &'static str,
    /// The example input that `weir ext check` runs.
    fixture: &'static str,
    js: &'static str,
    python: &'static str,
    shell: &'static str,
}

macro_rules! file {
    ($path:literal) => {
        include_str!(concat!("../../../templates/scaffold/", $path))
    };
}

fn template(kind: &str) -> Result<Template> {
    Ok(match kind {
        "trigger" => Template {
            entry: file!("trigger/entry.yml"),
            id: "item",
            fixture: file!("trigger/fixture.json"),
            js: file!("trigger/main.mjs"),
            python: file!("trigger/main.py"),
            shell: file!("trigger/main.sh"),
        },
        "step" => Template {
            entry: file!("step/entry.yml"),
            id: "greet",
            fixture: file!("step/fixture.json"),
            js: file!("step/main.mjs"),
            python: file!("step/main.py"),
            shell: file!("step/main.sh"),
        },
        "notifier" => Template {
            entry: file!("notifier/entry.yml"),
            id: "send",
            fixture: file!("notifier/fixture.json"),
            js: file!("notifier/main.mjs"),
            python: file!("notifier/main.py"),
            shell: file!("notifier/main.sh"),
        },
        "runner" => Template {
            entry: file!("runner/entry.yml"),
            id: "echo",
            fixture: file!("runner/fixture.json"),
            js: file!("runner/main.mjs"),
            python: file!("runner/main.py"),
            // The shell version only has to answer, so it is the same as the notifier.
            shell: file!("notifier/main.sh"),
        },
        _ => bail!("the kind is trigger, step, notifier or runner"),
    })
}

fn readme(name: &str, id: &str, lang: &str) -> String {
    let main = match lang {
        "js" => "main.mjs",
        "python" => "main.py",
        _ => "main.sh",
    };
    format!(
        "# {name}

1. Change `extension.yml`: what it is called, which settings it needs.
2. Write what it does in `{main}`.
3. Put example input in `fixtures/{id}.<name>.json` and what should come out in `expect` \
(or the number of events in `emits`).
4. Check it: `weir ext check .`
5. Use it in a test run while it is still in this folder, then raise `version` and install it: \
`weir ext install .`
"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn every_new_extension_passes_its_own_check() {
        let d = tempfile::tempdir().unwrap();
        let mut n = 0;
        for lang in ["js", "python", "shell"] {
            for kind in ["trigger", "step", "notifier", "runner"] {
                if lang == "shell" && kind == "runner" {
                    continue;
                }
                let p = create(d.path(), &format!("{kind}-{lang}"), kind, lang).unwrap();
                let f = crate::ext::self_check(&p).await;
                assert!(f.len() >= 3 && f.iter().all(|f| f.ok), "{kind} {lang}: {f:#?}");
                n += 1;
            }
        }
        assert_eq!(n, 11);
    }

    #[tokio::test]
    async fn the_extensions_that_come_with_the_app_pass() {
        for n in ["github", "jira-ticket", "http-notify"] {
            let p = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../extensions").join(n);
            assert_eq!(std::fs::read_to_string(p.join("weir.mjs")).unwrap(), MJS, "{n} has an old copy of the kit");
            let f = crate::ext::self_check(&p).await;
            assert!(f.iter().all(|f| f.ok), "{n}: {f:#?}");
        }
    }
}

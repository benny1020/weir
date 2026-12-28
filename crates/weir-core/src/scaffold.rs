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
    let (entry, method, fixture) = match kind {
        "trigger" => (
            "triggers:\n  - id: item\n    title: New item\n    description: When something new appears\n    mode: poll\n    every: 5m\n    config:                # Weir builds the settings form from this\n      list: { type: string, title: Which list, default: inbox }\n    output:\n      title: { type: string }\n      text:  { type: text }\n",
            "poll:item",
            r#"{ "params": { "config": { "list": "inbox" } }, "emits": 1 }"#,
        ),
        "step" => (
            "steps:\n  - id: greet\n    title: Say hello\n    description: Takes a name and returns a greeting\n    # changes_outside: true   # add this when the step sends, writes or deletes something elsewhere\n    config:                # Weir builds the settings form from this\n      name: { type: string, title: Name, required: true }\n    output:\n      text: { type: string }\n",
            "run:greet",
            r#"{ "params": { "config": { "name": "Weir" } }, "expect": { "output": { "text": "Hello, Weir" } } }"#,
        ),
        "notifier" => (
            "notifiers:\n  - id: send\n    title: Send a message\n    description: Says when someone has to decide, or when a run failed or finished\n    config:\n      to: { type: string, title: To whom, default: team }\n",
            "notify:send",
            r#"{ "params": { "event": { "kind": "waiting", "title": "Example" } }, "expect": {} }"#,
        ),
        "runner" => (
            "runners:                   # experimental: this part of the contract may still change\n  - id: echo\n    title: Echo\n    description: Runs an agent another way\n",
            "agent:echo",
            r#"{ "params": { "prompt": "Say hi" } }"#,
        ),
        _ => bail!("the kind is trigger, step, notifier or runner"),
    };
    let id = method.split(':').nth(1).unwrap();
    let manifest = format!(
        "api: 1\nname: {name}\nversion: 0.1.0\ntitle: {name}\ndescription: What this extension is for, in one line\nrun: {run}\n\n{entry}\npermissions:\n  network: []              # hosts it talks to, shown to whoever installs it\n  secrets: []              # names of saved secrets it needs, such as API_TOKEN\n"
    );
    let mut files = vec![
        ("extension.yml".to_string(), manifest),
        (format!("fixtures/{id}.example.json"), format!("{fixture}\n")),
        ("README.md".into(), readme(name, id, lang)),
    ];
    match lang {
        "js" => {
            files.push(("weir.mjs".into(), MJS.into()));
            files.push(("main.mjs".into(), format!("import {{ extension }} from \"./weir.mjs\";\n\nextension({{\n{}}});\n", match kind {
                "trigger" => "  // Called every few minutes. Emit everything you see: Weir starts one run for each id, once.\n  async \"poll:item\"({ config, secrets, cursor, emit, log }) {\n    log(`Looking at ${config.list}`);\n    emit({ id: \"example-1\", data: { title: \"Example\", text: \"What should be done\" } });\n    return { cursor };   // comes back as `cursor` the next time\n  },\n",
                "step" => "  // Called when it is this step's turn. `dry_run` is true in a test run: change nothing outside then.\n  async \"run:greet\"({ config, dry_run, context, log }) {\n    log(`Run ${context.run_id}, attempt ${context.attempt}`);\n    return { output: { text: `Hello, ${config.name}` } };\n  },\n",
                "notifier" => "  // `event.kind` is waiting, failed or done.\n  async \"notify:send\"({ config, event, log }) {\n    log(`${event.kind} for ${config.to}: ${event.title}`);\n    return {};\n  },\n",
                _ => "  async \"agent:echo\"({ system, prompt, schema, model, dir, write }) {\n    const result = { title: \"Echo\", conclusion: prompt, body: prompt, decisions: [], risks: [], checks: [], files: [], questions: [], findings: [], verdict: \"none\" };\n    return { result, session: null, tokens: 0 };\n  },\n",
            })));
        }
        "python" => {
            files.push(("weir.py".into(), PY.into()));
            files.push(("main.py".into(), match kind {
                "trigger" => "from weir import extension\n\n\ndef poll(config, secrets, cursor, emit, log, **_):\n    \"\"\"Called every few minutes. Emit everything you see: Weir starts one run for each id, once.\"\"\"\n    log(f\"Looking at {config['list']}\")\n    emit(\"example-1\", {\"title\": \"Example\", \"text\": \"What should be done\"})\n    return {\"cursor\": cursor}  # comes back as `cursor` the next time\n\n\nextension({\"poll:item\": poll})\n",
                "step" => "from weir import extension\n\n\ndef greet(config, dry_run, context, log, **_):\n    \"\"\"Called when it is this step's turn. `dry_run` is true in a test run: change nothing outside then.\"\"\"\n    log(f\"Run {context.get('run_id')}\")\n    return {\"output\": {\"text\": f\"Hello, {config['name']}\"}}\n\n\nextension({\"run:greet\": greet})\n",
                "notifier" => "from weir import extension\n\n\ndef send(config, event, log, **_):\n    \"\"\"`event[\"kind\"]` is waiting, failed or done.\"\"\"\n    log(f\"{event['kind']} for {config['to']}: {event['title']}\")\n    return {}\n\n\nextension({\"notify:send\": send})\n",
                _ => "from weir import extension\n\n\ndef echo(prompt, **_):\n    empty = {k: [] for k in (\"decisions\", \"risks\", \"checks\", \"files\", \"questions\", \"findings\")}\n    return {\"result\": {\"title\": \"Echo\", \"conclusion\": prompt, \"body\": prompt, \"verdict\": \"none\", **empty}, \"session\": None, \"tokens\": 0}\n\n\nextension({\"agent:echo\": echo})\n",
            }.into()));
        }
        _ => files.push(("main.sh".into(), format!("#!/bin/sh\n# Weir writes one line of JSON to stdin and reads lines of JSON from stdout.\n# Any language that can do this can be an extension. See docs/extensions.md.\nread -r call\necho '{{\"log\":\"called\"}}'\n{}\n", match kind {
            "trigger" => "echo '{\"emit\":{\"id\":\"example-1\",\"data\":{\"title\":\"Example\",\"text\":\"What should be done\"}}}'\necho '{\"id\":1,\"result\":{}}'",
            "step" => "name=$(printf '%s' \"$call\" | sed -n 's/.*\"name\":\"\\([^\"]*\\)\".*/\\1/p')\necho \"{\\\"id\\\":1,\\\"result\\\":{\\\"output\\\":{\\\"text\\\":\\\"Hello, $name\\\"}}}\"",
            _ => "echo '{\"id\":1,\"result\":{}}'",
        }))),
    }
    for (n, t) in files {
        let p = to.join(n);
        std::fs::create_dir_all(p.parent().unwrap())?;
        std::fs::write(p, t)?;
    }
    Ok(to)
}

fn readme(name: &str, id: &str, lang: &str) -> String {
    let main = match lang {
        "js" => "main.mjs",
        "python" => "main.py",
        _ => "main.sh",
    };
    format!(
        "# {name}\n\n1. Change `extension.yml`: what it is called, which settings it needs.\n2. Write what it does in `{main}`.\n3. Put example input in `fixtures/{id}.<name>.json` and what should come out in `expect` (or the number of events in `emits`).\n4. Check it: `weir ext check .`\n5. Use it in a test run while it is still in this folder, then raise `version` and install it: `weir ext install .`\n"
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

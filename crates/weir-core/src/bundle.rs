//! Moving a pipeline between computers: one `.yml`, or a `.zip` with its agents and rules.
//!
//! Keys never travel, and neither does extension code. An import first says what
//! is missing here and changes nothing until that is settled.

use std::collections::BTreeMap;
use std::io::{Cursor, Read, Write};

use anyhow::{Context as _, Result, bail};
use serde_json::{Value, json};

use crate::check::{parse, valid_id};
use crate::ext::split;
use crate::model::*;
use crate::ws::Workspace;

const MAX: u64 = 5 << 20;

pub fn export(ws: &Workspace, id: &str, all: bool) -> Result<(String, Vec<u8>)> {
    let text = ws.pipeline_text(id)?;
    if !all {
        return Ok((format!("{id}.yml"), text.into_bytes()));
    }
    let (p, _) = ws.resolve(&text);
    let p = p.context("this pipeline has mistakes. Fix them before exporting")?;
    let mut files = BTreeMap::from([("pipeline.yml".to_string(), text)]);
    if let Some((n, Some(v))) = p.extends.as_deref().map(at) {
        files.insert(format!("standards/{n}/{v}.yml"), ws.standard_text(n, v)?);
    }
    let mut docs: Vec<Context> = p.context.clone();
    for u in p.steps.iter().flat_map(|s| &s.agents) {
        let (a, Some(v)) = at(&u.uses) else { continue };
        files.insert(format!("agents/{a}/{v}.yml"), ws.agent_text(a, v)?);
        docs.extend(ws.agent(a, v)?.context.into_iter().chain(u.add.context.clone()));
    }
    for f in docs.iter().filter_map(|c| c.file.as_deref()).filter(|f| f.starts_with("rules/")) {
        if let Some(t) = ws.doc(f) {
            files.insert(f.into(), t);
        }
    }
    let mut z = zip::ZipWriter::new(Cursor::new(vec![]));
    let opt = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    for (n, t) in files {
        z.start_file(n, opt)?;
        z.write_all(t.as_bytes())?;
    }
    Ok((format!("{id}.zip"), z.finish()?.into_inner()))
}

fn open(body: &[u8]) -> Result<BTreeMap<String, String>> {
    if !body.starts_with(b"PK") {
        return Ok(BTreeMap::from([(
            "pipeline.yml".into(),
            String::from_utf8(body.to_vec()).context("this is not a text file")?,
        )]));
    }
    let mut z = zip::ZipArchive::new(Cursor::new(body))?;
    let (mut out, mut left) = (BTreeMap::new(), MAX);
    if z.len() > 500 {
        bail!("too many files")
    }
    for i in 0..z.len() {
        let f = z.by_index(i)?;
        if f.is_dir() {
            continue;
        }
        let name = f.name()?.to_string();
        // Only names this app writes itself. Anything else, such as `../x`, is refused.
        let parts: Vec<&str> = name.split('/').collect();
        let ok = match parts[..] {
            ["pipeline.yml"] => true,
            ["agents" | "standards", n, v] => {
                valid_id(n) && v.strip_suffix(".yml").is_some_and(|v| v.parse::<u32>().is_ok())
            }
            ["rules", n] => n.ends_with(".md") && !n.starts_with('.') && n.len() < 200,
            _ => false,
        };
        if !ok {
            bail!("unexpected file in the bundle: {name}")
        }
        let mut t = String::new();
        let n = f.take(left + 1).read_to_string(&mut t).context("a file in the bundle is not text")? as u64;
        if n > left {
            bail!("the bundle is larger than 5 MB")
        }
        left -= n;
        out.insert(name, t);
    }
    Ok(out)
}

/// What an import would do, and what has to be chosen first.
pub fn preview(ws: &Workspace, body: &[u8]) -> Result<Value> {
    let files = open(body)?;
    let text = files.get("pipeline.yml").context("there is no pipeline.yml in the bundle")?;
    let own: Pipeline = match parse(text) {
        Ok(p) => p,
        Err(i) => return Ok(json!({"ok": false, "error": i})),
    };
    let full: Pipeline = match own.extends.as_deref().map(at) {
        Some((n, Some(v))) => {
            match files.get(&format!("standards/{n}/{v}.yml")).cloned().or_else(|| ws.standard_text(n, v).ok()) {
                Some(b) => {
                    parse::<Pipeline>(&b).map(|b| crate::check::join(own.clone(), b, text).0).unwrap_or(own.clone())
                }
                None => own.clone(),
            }
        }
        _ => own.clone(),
    };
    let known = ws.known();
    let mut agents = vec![];
    for u in full.steps.iter().flat_map(|s| &s.agents) {
        let (a, v) = at(&u.uses);
        let v = v.unwrap_or(0);
        if agents.iter().any(|x: &Value| x["use"] == u.uses.as_str()) {
            continue;
        }
        let brought = files.get(&format!("agents/{a}/{v}.yml"));
        let here = ws.agent_text(a, v).ok();
        let state = match (brought, &here) {
            (Some(b), Some(h)) if b.trim() == h.trim() => "same",
            (Some(_), Some(_)) => "differs",
            (Some(_), None) => "new",
            (None, Some(_)) => "here",
            (None, None) => "missing",
        };
        agents.push(json!({"use": u.uses, "state": state}));
    }
    let mut ext = vec![];
    for n in full
        .triggers
        .iter()
        .map(|t| &t.uses)
        .chain(full.steps.iter().map(|s| &s.uses))
        .chain(full.notify.iter().map(|n| &n.uses))
        .filter(|n| !n.is_empty() && !n.starts_with("core/"))
    {
        let (name, v) = at(n);
        let have = known.entries.get(name).map(|e| e.1);
        if ext.iter().any(|x: &Value| x["use"] == n.as_str()) {
            continue;
        }
        let state = if have.is_none() {
            "missing"
        } else if have == v {
            "here"
        } else {
            "other version"
        };
        ext.push(json!({"use": n, "name": split(n).map(|s| s.0), "state": state}));
    }
    let std = own.extends.clone().map(|e| {
        let (n, v) = at(&e);
        let v = v.unwrap_or(0);
        let state = if files.contains_key(&format!("standards/{n}/{v}.yml")) {
            "new"
        } else if ws.standard_text(n, v).is_ok() {
            "here"
        } else {
            "missing"
        };
        json!({"use": e, "state": state})
    });
    let steps: Vec<Value> = full.steps.iter().map(|s| json!({"id": s.id, "name": s.title(), "use": s.uses})).collect();
    let repository = match &full.repository {
        None => "none",
        Some(r) if r == crate::ws::ANY || ws.repository(r).is_ok() => "here",
        Some(_) => "missing",
    };
    // With the agents that come along, or else the ones that are here.
    let mut reach = ws.reach_with(&full, &|uses| {
        let (a, v) = at(uses);
        let v = v?;
        let brought = files.get(&format!("agents/{a}/{v}.yml")).cloned();
        parse::<Agent>(&brought.or_else(|| ws.agent_text(a, v).ok())?).ok()
    });
    crate::reach::compare(&mut reach, None);
    let rules: Vec<Value> = files
        .keys()
        .filter(|k| k.starts_with("rules/"))
        .map(|k| {
            let state = match ws.doc(k) {
                None => "new",
                Some(t) if t == files[k] => "same",
                _ => "differs",
            };
            json!({"file": k, "state": state})
        })
        .collect();
    Ok(json!({
        "ok": true,
        "name": own.name,
        "steps": steps,
        "agents": agents,
        "extensions": ext,
        "standard": std,
        "repository": {"name": full.repository, "state": repository, "choices": ws.repositories()},
        "rules": rules,
        "reach": reach,
        "taken": ws.pipelines(),
    }))
}

/// Bring it in as a draft. `swap` maps agents to the ones to use here, `repository` replaces the name.
pub fn import(
    ws: &Workspace,
    body: &[u8],
    id: &str,
    swap: &BTreeMap<String, String>,
    repository: Option<&str>,
) -> Result<Value> {
    if !valid_id(id) {
        bail!("`{id}` is not a usable name: use a-z, 0-9, - and _")
    }
    if ws.pipelines().iter().any(|p| p == id) {
        bail!("there is already a pipeline called `{id}`")
    }
    let files = open(body)?;
    let mut swap = swap.clone();
    let mut renamed = vec![];
    for (name, t) in &files {
        let parts: Vec<&str> = name.split('/').collect();
        match parts[..] {
            ["agents", a, v] => {
                let n: u32 = v.trim_end_matches(".yml").parse()?;
                parse::<Agent>(t).map_err(|i| anyhow::anyhow!("{name}: {}", i.message))?;
                // A version that exists here is never replaced. Other content becomes a new version.
                let here = ws.agent_text(a, n).ok();
                let free = ws.agents().iter().find(|x| x.0 == a).is_none_or(|x| !x.1.contains(&n));
                if here.is_some_and(|h| h.trim() == t.trim()) {
                    continue;
                }
                let got = if free {
                    crate::ws::write(&ws.home.join("agents").join(a).join(v), t)?;
                    n
                } else {
                    ws.save_agent(a, t)?
                };
                if got != n && !swap.contains_key(&format!("{a}@{n}")) {
                    swap.insert(format!("{a}@{n}"), format!("{a}@{got}"));
                    renamed.push(json!({"from": format!("{a}@{n}"), "to": format!("{a}@{got}")}))
                }
            }
            ["standards", s, v] => {
                if ws.standard_text(s, v.trim_end_matches(".yml").parse()?).is_err() {
                    crate::ws::write(&ws.home.join("standards").join(s).join(v), t)?
                }
            }
            ["rules", _] if ws.doc(name).is_none() => ws.save_doc(name, t)?,
            _ => {}
        }
    }
    let mut text = files["pipeline.yml"].clone();
    // Whole words only, so `dev@1` does not touch `dev@12`.
    text = replace_words(&text, &swap);
    if let Some(r) = repository {
        let line = format!("repository: {r}");
        text = match text.lines().position(|l| l.starts_with("repository:")) {
            Some(i) => {
                text.lines()
                    .enumerate()
                    .map(|(j, l)| if i == j { line.as_str() } else { l })
                    .collect::<Vec<_>>()
                    .join("\n")
                    + "\n"
            }
            None => {
                let i = text.find("\nname:").map_or(0, |i| i + 1);
                let end = text[i..].find('\n').map_or(text.len(), |e| i + e + 1);
                format!("{}{line}\n{}", &text[..end], &text[end..])
            }
        };
    }
    ws.save_pipeline(id, &text)?;
    Ok(json!({"id": id, "renamed": renamed, "issues": ws.resolve(&text).1}))
}

/// All at once, so `a@1 → a@2` and `a@2 → a@3` do not run into each other.
fn replace_words(text: &str, map: &BTreeMap<String, String>) -> String {
    let (mut out, mut word) = (String::new(), String::new());
    for c in text.chars().chain(['\0']) {
        if c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '@') {
            word.push(c);
            continue;
        }
        out += map.get(&word).unwrap_or(&word);
        word.clear();
        if c != '\0' {
            out.push(c)
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ws() -> (tempfile::TempDir, Workspace) {
        let d = tempfile::tempdir().unwrap();
        let w = Workspace { home: d.path().into() };
        (d, w)
    }
    const P: &str = "\
version: 1
name: Dev # keep this comment
extends: base@1
steps:
  - id: extra
    after: a
    use: core/agent
    agents: [dev@1, { use: dev@12 }]
    run: sequence
";

    #[test]
    fn a_bundle_arrives_the_way_it_left() {
        let ((_a, from), (_b, to)) = (ws(), ws());
        from.save_doc("rules/style.md", "Be brief").unwrap();
        for v in 1..=12 {
            crate::ws::write(
                &from.home.join(format!("agents/dev/{v}.yml")),
                &format!("name: Dev {v}\nrunner: demo\ncontext: [rules/style.md]\n"),
            )
            .unwrap();
        }
        from.save_standard(
            "base",
            "version: 1\nname: base\nsteps:\n  - { id: a, use: core/agent, agents: [dev@1], lock: true }\n",
        )
        .unwrap();
        from.save_pipeline("dev", P).unwrap();
        let (name, zip) = export(&from, "dev", true).unwrap();
        assert_eq!(name, "dev.zip");
        // This computer has another dev@1.
        to.save_agent("dev", "name: Mine\nrunner: demo\n").unwrap();
        let p = preview(&to, &zip).unwrap();
        assert_eq!(p["agents"], json!([{"use": "dev@1", "state": "differs"}, {"use": "dev@12", "state": "new"}]));
        let r = import(&to, &zip, "dev", &BTreeMap::new(), None).unwrap();
        assert_eq!(r["renamed"], json!([{"from": "dev@1", "to": "dev@2"}]), "{r}");
        assert_eq!(to.agent("dev", 1).unwrap().name, "Mine");
        let t = to.pipeline_text("dev").unwrap();
        assert!(t.contains("# keep this comment") && t.contains("[dev@2, { use: dev@12 }]"), "{t}");
        assert_eq!(to.doc("rules/style.md").unwrap(), "Be brief");
        assert!(import(&to, &zip, "dev", &BTreeMap::new(), None).is_err(), "an existing pipeline was replaced");
        assert_eq!(export(&from, "dev", false).unwrap().1, P.as_bytes());
    }

    #[test]
    fn names_that_move_do_not_run_into_each_other() {
        let m = BTreeMap::from([("a@1".to_string(), "a@2".to_string()), ("a@2".into(), "a@3".into())]);
        assert_eq!(replace_words("[a@1, a@2, a@12, xa@1] # a@1", &m), "[a@2, a@3, a@12, xa@1] # a@2");
    }

    #[test]
    fn a_bundle_cannot_write_elsewhere() {
        let (_d, w) = ws();
        for bad in ["../x.yml", "agents/../../x/1.yml", "rules/../weir.yml", "weir.yml", "agents/dev/1.sh"] {
            let mut z = zip::ZipWriter::new(Cursor::new(vec![]));
            for n in ["pipeline.yml", bad] {
                z.start_file(n, zip::write::SimpleFileOptions::default()).unwrap();
                z.write_all(b"version: 1\nname: x\n").unwrap();
            }
            assert!(preview(&w, &z.finish().unwrap().into_inner()).is_err(), "{bad}");
        }
    }
}

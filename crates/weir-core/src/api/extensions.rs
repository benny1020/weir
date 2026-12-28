//! Extensions: the list, installing, making a new one and trying one out.

use std::sync::Arc;

use anyhow::{Context as _, Result};
use serde_json::{Value, json};
use tokio_util::sync::CancellationToken;

use super::P;
use crate::check::{self, with_defaults};
use crate::engine::Core;
use crate::ext::{Call, Extension, call, method, self_check, split};
use crate::model::*;
use crate::sandbox::{expand, tilde};
use crate::scaffold;

impl Core {
    pub(super) fn list_extensions(&self) -> Value {
        let (ok, broken) = self.ws.extensions();
        let extensions: Vec<Value> = ok.iter().map(|x| self.ext_view(x)).collect();
        let broken: Vec<Value> = broken.iter().map(|(d, e)| json!({"dir": d, "error": e})).collect();
        json!({"extensions": extensions, "broken": broken})
    }

    pub(super) async fn check_extension(&self, dir: &str) -> Result<Value> {
        Ok(json!(self_check(&expand(dir)).await))
    }

    /// A folder as an extension, and the version that is installed now.
    pub(super) fn inspect_extension(&self, dir: &str) -> Result<Value> {
        let x = Extension::load(&expand(dir), false)?;
        let extension = self.ext_view(&x);
        let installed = self
            .ws
            .extensions()
            .0
            .iter()
            .find(|y| y.manifest.name == x.manifest.name)
            .map(|y| y.manifest.version.clone());
        Ok(json!({"extension": extension, "installed": installed}))
    }

    pub(super) fn install_extension(&self, dir: &str) -> Result<Value> {
        let x = self.ws.install(&expand(dir))?;
        self.undevelop(&x.manifest.name)?;
        Ok(self.ext_view(&x))
    }

    /// Use an extension straight from its folder while it is being written.
    pub(super) fn develop_extension(&self, dir: &str) -> Result<Value> {
        let d = expand(dir).canonicalize()?;
        Extension::load(&d, true)?;
        let mut s = self.ws.settings()?;
        let d = d.to_string_lossy().into_owned();
        if !s.develop.contains(&d) {
            s.develop.push(d);
            self.ws.save_settings(&s)?;
        }
        Ok(json!({}))
    }

    fn ext_view(&self, x: &Extension) -> Value {
        let names = self.secrets.names();
        let used: Vec<String> = self
            .ws
            .pipelines()
            .into_iter()
            .filter(|p| {
                let Some(p) = self.ws.pipeline_text(p).ok().and_then(|t| check::parse::<Pipeline>(&t).ok()) else {
                    return false;
                };
                let uses = p.triggers.iter().map(|t| &t.uses).chain(p.notify.iter().map(|n| &n.uses));
                uses.chain(p.steps.iter().map(|s| &s.uses)).any(|u| split(u).is_some_and(|s| s.0 == x.manifest.name))
            })
            .collect();
        let language = self.ws.settings().map(|s| s.language).unwrap_or_default();
        let title = Some(x.manifest.title.to(&language)).filter(|t| !t.is_empty()).unwrap_or(&x.manifest.name);
        let secrets: Vec<Value> = x
            .manifest
            .permissions
            .secrets
            .iter()
            .map(|s| {
                let saved = names.contains(&format!("{}/{s}", x.manifest.name)) || names.contains(s);
                json!({"name": s, "saved": saved})
            })
            .collect();
        let entries: Vec<Value> = x
            .entries()
            .map(|(k, e)| {
                let mut v = serde_json::to_value(e).unwrap();
                v["kind"] = json!(k);
                v["use"] = format!("{}/{}@{}", x.manifest.name, e.id, x.major()).into();
                v
            })
            .collect();
        let mut view = json!({
            "name": x.manifest.name,
            "title": title,
            "description": x.manifest.description,
            "version": x.manifest.version,
            "major": x.major(),
            "dev": x.dev,
            "dir": tilde(&x.dir),
            "permissions": x.manifest.permissions,
            "secrets": secrets,
            "entries": entries,
            "used": used,
        });
        in_language(&mut view, &language);
        view
    }

    pub(super) fn new_extension(&self, p: &P) -> Result<Value> {
        let root = match p.o("dir") {
            Some(d) => expand(d),
            // Beside the settings folder, so ~/WeirExtensions unless somebody moved it.
            None => self.ws.home.with_file_name("WeirExtensions"),
        };
        std::fs::create_dir_all(&root)?;
        let dir = scaffold::create(&root, p.s("name")?, p.s("kind")?, p.o("language").unwrap_or("js"))?;
        let mut s = self.ws.settings()?;
        s.develop.push(dir.canonicalize()?.to_string_lossy().into_owned());
        self.ws.save_settings(&s)?;
        Ok(json!({"dir": tilde(&dir)}))
    }

    pub(super) fn undevelop(&self, name: &str) -> Result<()> {
        let mut s = self.ws.settings()?;
        s.develop.retain(|d| Extension::load(&expand(d), true).map_or(true, |x| x.manifest.name != name));
        self.ws.save_settings(&s)
    }

    /// Call one entry with the settings on screen. Nothing outside changes.
    pub(super) async fn try_out(self: &Arc<Self>, p: &P<'_>) -> Result<Value> {
        let uses = p.s("use")?;
        let (name, id) = split(uses).context("which part?")?;
        let x = self.ws.extensions().0.into_iter().find(|x| x.manifest.name == name).context("not installed")?;
        let (kind, e) = x.entry(id).context("no such part")?;
        let cfg = with_defaults(p.0["config"].as_object().unwrap_or(&Obj::new()), &e.config);
        let secrets = self.ext_secrets(&x.manifest, &cfg, &e.config);
        let mut config = Value::Object(cfg);
        for (k, f) in &e.config {
            if f.kind == "secret"
                && let Some(v) = config[k].as_str().and_then(|n| self.secrets.get(n))
            {
                config[k] = v.into()
            }
        }
        let hide = crate::proc::Redact::new(secrets.values().cloned());
        let none = CancellationToken::new();
        let mut said = vec![];
        let params = json!({
            "config": config,
            "cursor": null,
            "dry_run": kind != check::Kind::Trigger,
            "context": {"run_id": null, "step_id": null, "attempt": 1, "idempotency_key": "try"},
            "run": {"title": "Example", "branch": "weir/example", "base": "main"},
            "report": "",
            "event": {"kind": "waiting", "title": "Example", "pipeline": "Example"},
        });
        let r = call(
            &x,
            Call {
                method: format!("{}:{id}", method(kind, e)),
                params,
                secrets,
                limit: std::time::Duration::from_secs(60),
                cancel: &none,
                track: None,
                on: &mut |v| said.push(v),
            },
        )
        .await;
        Ok(match r {
            Ok(r) => {
                let events = hide.value(&json!(r.emits.iter().take(5).collect::<Vec<_>>()));
                json!({
                    "ok": true,
                    "events": events,
                    "count": r.emits.len(),
                    "result": hide.value(&r.result),
                    "log": hide.value(&json!(said)),
                })
            }
            Err(e) => json!({"ok": false, "error": hide.text(&e.message), "log": hide.value(&json!(said))}),
        })
    }
}

/// Puts one text where an extension gives it in several languages.
fn in_language(v: &mut Value, language: &str) {
    match v {
        Value::Array(a) => a.iter_mut().for_each(|x| in_language(x, language)),
        Value::Object(o) => {
            for (k, x) in o {
                // A setting may itself be called `title`, so look for language codes and not only for the name.
                let texts = ["title", "description", "help"].contains(&k.as_str())
                    && x.as_object().is_some_and(|m| !m.is_empty() && m.keys().all(|c| c.len() == 2));
                if texts && let Ok(w) = serde_json::from_value::<Words>(x.clone()) {
                    *x = w.to(language).into();
                    continue;
                }
                in_language(x, language);
            }
        }
        _ => {}
    }
}

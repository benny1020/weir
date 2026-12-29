//! Extensions: the list, installing, making a new one and trying one out.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use anyhow::{Context as _, Result, bail};
use serde_json::{Value, json};
use tokio_util::sync::CancellationToken;

use super::P;
use crate::address;
use crate::check;
use crate::engine::{Core, Ready};
use crate::ext::{Call, Extension, call, method, self_check, split};
use crate::host;
use crate::model::*;
use crate::sandbox::{expand, tilde};
use crate::scaffold;

impl Core {
    pub(super) fn list_extensions(&self) -> Value {
        let (ok, broken) = self.ws.extensions();
        let here = self.here(&ok);
        let extensions: Vec<Value> = ok.iter().map(|x| ext_view(x, &here)).collect();
        let broken: Vec<Value> = broken.iter().map(|(d, e)| json!({"dir": d, "error": e})).collect();
        // The interface of a host is no extension itself, but its steps are what a pipeline is made of.
        let m = host::contract();
        let mut host =
            json!({"name": m.name, "title": m.title, "description": m.description, "entries": entries(m, 1)});
        in_language(&mut host, &here.settings.language);
        json!({"extensions": extensions, "broken": broken, "host": host})
    }

    /// What the pages show about extensions beside their own files, read once for all of them.
    fn here(&self, all: &[Extension]) -> Here {
        let settings = self.ws.settings().unwrap_or_default();
        let mut used: BTreeMap<String, Vec<String>> = BTreeMap::new();
        for id in self.ws.pipelines() {
            let Ok(text) = self.ws.pipeline_text(&id) else { continue };
            let Some(p) = self.ws.resolve(&text).0 else { continue };
            let host = p.repository.as_deref().and_then(|r| self.ws.repository(r).ok());
            let host = host.and_then(|r| host::of(&r, all, &settings)).map(|x| x.manifest.name.as_str());
            let uses = p.triggers.iter().map(|t| &t.uses).chain(p.notify.iter().map(|n| &n.uses));
            let uses = uses.chain(p.steps.iter().map(|s| &s.uses)).filter_map(|u| split(u));
            let names = uses.filter_map(|(name, _)| if name == host::HOST { host } else { Some(name) });
            for name in names.collect::<BTreeSet<_>>() {
                used.entry(name.into()).or_default().push(id.clone())
            }
        }
        Here { settings, used, secrets: self.secrets.names() }
    }

    pub(super) async fn check_extension(&self, dir: &str) -> Result<Value> {
        Ok(json!(self_check(&expand(dir)).await))
    }

    /// A folder as an extension, and the version that is installed now.
    pub(super) fn inspect_extension(&self, dir: &str) -> Result<Value> {
        let x = Extension::load(&expand(dir), false)?;
        let all = self.ws.extensions().0;
        let extension = ext_view(&x, &self.here(&all));
        let installed = all.iter().find(|y| y.manifest.name == x.manifest.name).map(|y| y.manifest.version.clone());
        Ok(json!({"extension": extension, "installed": installed}))
    }

    pub(super) fn install_extension(&self, dir: &str) -> Result<Value> {
        let x = self.ws.install(&expand(dir))?;
        self.undevelop(&x.manifest.name)?;
        Ok(ext_view(&x, &self.here(&[])))
    }

    /// What a person fills in once for an extension. A pipeline that came from somebody else cannot do that.
    pub(super) fn save_extension_settings(&self, p: &P) -> Result<Value> {
        let name = p.s("name")?;
        let x = self.ws.extensions().0.into_iter().find(|x| x.manifest.name == name).context("not installed")?;
        let mut values = Obj::new();
        for (k, f) in x.manifest.settings.iter().filter(|(_, f)| f.kind != "secret") {
            let v = &p.0["values"][k];
            if v.is_null() || v == "" || *v == f.default {
                continue;
            }
            // Its secrets go there. Inside of a company that can be a place without https, if a person says so.
            if k == "url" {
                let at = address::read(v.as_str().unwrap_or("")).map_err(anyhow::Error::msg)?;
                if !at.encrypted && !at.here() && !p.b("plain") {
                    bail!(
                        "what is sent to {} can be read on the way. Use https://, or say that this is all right",
                        at.at
                    )
                }
            }
            values.insert(k.clone(), v.clone());
        }
        let mut s = self.ws.settings()?;
        if values.is_empty() {
            s.extensions.remove(name);
        } else {
            s.extensions.insert(name.into(), values);
        }
        self.ws.save_settings(&s)?;
        Ok(json!({}))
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
        let Ready { config, settings, secrets, hide } =
            self.ready(&x, e, p.0["config"].as_object().unwrap_or(&Obj::new()))?;
        let none = CancellationToken::new();
        let mut said = vec![];
        let params = json!({
            "config": config,
            "settings": settings,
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

struct Here {
    settings: Settings,
    /// The pipelines that use an extension, by its name.
    used: BTreeMap<String, Vec<String>>,
    /// Names of the saved secrets.
    secrets: Vec<String>,
}

fn ext_view(x: &Extension, here: &Here) -> Value {
    let m = &x.manifest;
    let language = &here.settings.language;
    let title = Some(m.title.to(language)).filter(|t| !t.is_empty()).unwrap_or(&m.name);
    let secrets = m.permissions.secrets.iter().map(|s| {
        let saved = here.secrets.contains(&format!("{}/{s}", m.name));
        json!({"name": s, "saved": saved})
    });
    let values = host::values(m, &here.settings);
    // `${{ settings.url }}` is a place that a person has filled in.
    let network = m.permissions.network.iter().map(|n| {
        let named = n.strip_prefix("${{").and_then(|n| n.strip_suffix("}}")).map(str::trim);
        let value = named.and_then(|n| values.get(n.strip_prefix("settings.")?)?.as_str());
        value.map_or_else(|| n.clone(), address::shown)
    });
    let permissions = Permissions { network: network.collect(), ..m.permissions.clone() };
    let mut view = json!({
        "name": m.name,
        "title": title,
        "description": m.description,
        "version": m.version,
        "major": x.major(),
        "dev": x.dev,
        "dir": tilde(&x.dir),
        "run": m.run,
        "permissions": permissions,
        "provides": m.provides,
        "settings": m.settings,
        "values": values,
        "secrets": secrets.collect::<Vec<_>>(),
        "entries": entries(m, x.major()),
        "used": here.used.get(&m.name).cloned().unwrap_or_default(),
    });
    in_language(&mut view, language);
    view
}

/// The entries of a manifest, with what a pipeline writes to use them.
fn entries(m: &Manifest, major: u32) -> Vec<Value> {
    m.entries()
        .map(|(k, e)| {
            let mut v = serde_json::to_value(e).unwrap();
            v["kind"] = json!(k);
            v["use"] = format!("{}/{}@{major}", m.name, e.id).into();
            v
        })
        .collect()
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

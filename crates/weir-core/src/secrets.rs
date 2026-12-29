//! Secret values live in the system keychain. Files and logs only have names.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Mutex;

use anyhow::{Result, bail};

pub trait Secrets: Send + Sync {
    fn get(&self, name: &str) -> Option<String>;
    fn set(&self, name: &str, value: &str) -> Result<()>;
    fn delete(&self, name: &str) -> Result<()>;
    fn names(&self) -> Vec<String>;
}

/// Why whoever asks may not have a secret of this name. The name says whose it is: `connection/…` goes to the model
/// and nowhere else, `<extension>/…` to that extension, and one without a slash to whom a person gives it.
pub fn refused(name: &str, extension: Option<&str>) -> Option<String> {
    if name.contains("${{") {
        return Some("the name of a secret has to be written out, not made from a value".into());
    }
    match name.split_once('/') {
        Some((of, _)) if format!("{of}/") == crate::access::KEYS => {
            Some(format!("`{name}` is the key of a model connection. It goes to the model and nowhere else"))
        }
        Some((of, _)) if extension != Some(of) => Some(format!("`{name}` belongs to the extension `{of}`")),
        _ => None,
    }
}

const SERVICE: &str = "weir";

/// The keychain cannot be listed safely, so the names are kept beside it.
pub struct Keychain {
    pub index: PathBuf,
}
impl Keychain {
    fn save(&self, names: &[String]) -> Result<()> {
        crate::ws::write(&self.index, &serde_json::to_string(names)?)
    }
}
impl Secrets for Keychain {
    fn get(&self, name: &str) -> Option<String> {
        keyring::Entry::new(SERVICE, name).ok()?.get_password().ok()
    }
    fn set(&self, name: &str, value: &str) -> Result<()> {
        if name.is_empty() || name.len() > 100 {
            bail!("a secret needs a short name")
        }
        keyring::Entry::new(SERVICE, name)?.set_password(value)?;
        let mut n = self.names();
        if !n.iter().any(|x| x == name) {
            n.push(name.into());
            n.sort();
            self.save(&n)?;
        }
        Ok(())
    }
    fn delete(&self, name: &str) -> Result<()> {
        if let Ok(e) = keyring::Entry::new(SERVICE, name) {
            let _ = e.delete_credential();
        }
        self.save(&self.names().into_iter().filter(|x| x != name).collect::<Vec<_>>())
    }
    fn names(&self) -> Vec<String> {
        std::fs::read_to_string(&self.index).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
    }
}

/// For tests and the demo: nothing is written anywhere.
#[derive(Default)]
pub struct Memory(pub Mutex<BTreeMap<String, String>>);
impl Secrets for Memory {
    fn get(&self, name: &str) -> Option<String> {
        self.0.lock().unwrap().get(name).cloned()
    }
    fn set(&self, name: &str, value: &str) -> Result<()> {
        self.0.lock().unwrap().insert(name.into(), value.into());
        Ok(())
    }
    fn delete(&self, name: &str) -> Result<()> {
        self.0.lock().unwrap().remove(name);
        Ok(())
    }
    fn names(&self) -> Vec<String> {
        self.0.lock().unwrap().keys().cloned().collect()
    }
}

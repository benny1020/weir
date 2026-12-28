//! How an agent reaches its model.
//!
//! A runner only knows [`Access`]. It asks what a model is called and whether there is an endpoint of its own, and
//! never which of the ways it is. So a way can be exchanged for another one without touching a runner, a step or a
//! pipeline. For one more way that ends in an address and a key, such as a company's vault, write a type that
//! implements [`Access`] and name it in [`of`]. One that signs its requests, as cloud providers do, needs a kind of
//! [`Endpoint`] of its own, and a line in each runner that can use it.

use crate::model::{Agent, Connection, Settings};
use crate::runner::tools;
use crate::secrets::Secrets;

/// The name of the app's own sign-in, wherever a connection could be named.
pub const LOGIN: &str = "login";

/// What a tool is given when it does not use its own sign-in.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Endpoint<'a> {
    pub name: &'a str,
    /// The provider's public one when there is none.
    pub url: Option<&'a str>,
    pub key: &'a str,
}

pub trait Access: Send + Sync {
    /// Costs are counted under this name.
    fn id(&self) -> &str;
    /// What is missing, before anything is started with it.
    fn ready(&self) -> Result<(), String> {
        Ok(())
    }
    /// `None` leaves the tool with the account it is signed in to.
    fn endpoint(&self) -> Option<Endpoint<'_>> {
        None
    }
    /// What a model is called there.
    fn model<'a>(&'a self, name: &'a str) -> &'a str {
        name
    }
    /// The most it may cost in a month.
    fn monthly_usd(&self) -> Option<f64> {
        None
    }
}

/// The account that Claude Code or Codex is signed in to on this computer. Weir never sees its token.
pub struct AppLogin;

impl Access for AppLogin {
    fn id(&self) -> &str {
        LOGIN
    }
}

/// A key from the keychain, for the provider's own API or for an address that speaks the same language.
pub struct ApiKey {
    to: Connection,
    key: Option<String>,
}

impl ApiKey {
    pub fn new(to: Connection, key: Option<String>) -> Self {
        ApiKey { to, key: key.filter(|k| !k.trim().is_empty()) }
    }
    /// With the key that was saved for it.
    pub fn saved(to: &Connection, secrets: &dyn Secrets) -> Self {
        Self::new(to.clone(), secrets.get(&key_name(&to.id)))
    }
}

impl Access for ApiKey {
    fn id(&self) -> &str {
        &self.to.id
    }
    fn ready(&self) -> Result<(), String> {
        if let Some(why) = self.to.address_problem() {
            return Err(why.into());
        }
        // Without one the tool would fall back to its own sign-in, and hand that to the address.
        if self.key.is_none() {
            return Err(format!("the connection `{}` has no key", self.to.name));
        }
        Ok(())
    }
    fn endpoint(&self) -> Option<Endpoint<'_>> {
        let url = Some(self.to.base_url.as_str()).filter(|u| !u.is_empty());
        self.key.as_deref().map(|key| Endpoint { name: &self.to.name, url, key })
    }
    fn model<'a>(&'a self, name: &'a str) -> &'a str {
        self.to.models.get(name).map_or(name, String::as_str)
    }
    fn monthly_usd(&self) -> Option<f64> {
        self.to.monthly_usd
    }
}

/// Where the key of a connection is kept.
pub fn key_name(id: &str) -> String {
    format!("{KEYS}{id}")
}
pub const KEYS: &str = "connection/";

/// The connection an agent uses, or `None` for the tool's own sign-in. What the agent says itself comes first, then
/// what was chosen for its tool.
pub fn choice<'a>(agent: &'a Agent, settings: &'a Settings) -> Option<&'a str> {
    let for_tool = || tools::find(&agent.runner).and_then(|t| settings.access.get(&t.provider));
    agent.connection.as_ref().or_else(for_tool).map(String::as_str).filter(|id| *id != LOGIN)
}

/// The one place where a way is picked.
pub fn of(agent: &Agent, settings: &Settings, secrets: &dyn Secrets) -> Result<Box<dyn Access>, String> {
    let Some(id) = choice(agent, settings) else { return Ok(Box::new(AppLogin)) };
    let Some(c) = settings.connections.iter().find(|c| c.id == id) else {
        return Err(format!("there is no connection called `{id}`"));
    };
    // `weir.yml` can be written by hand. A key never goes to the other company's tool.
    if tools::find(&agent.runner).is_some_and(|t| t.provider != c.provider) {
        return Err(format!("the connection `{}` is for the other provider", c.name));
    }
    Ok(Box::new(ApiKey::saved(c, secrets)))
}

/// What people call the connection of an agent.
pub fn name<'a>(agent: &'a Agent, settings: &'a Settings) -> Option<&'a str> {
    let id = choice(agent, settings)?;
    Some(settings.connections.iter().find(|c| c.id == id).map_or(id, |c| &c.name))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Provider;
    use crate::secrets::Memory;

    fn gate() -> Connection {
        Connection {
            id: "gate".into(),
            name: "Gate".into(),
            base_url: "https://llm.example.com".into(),
            models: [("claude-opus-5-6".into(), "company-opus".into())].into(),
            ..Default::default()
        }
    }

    #[test]
    fn one_choice_moves_every_agent_that_has_not_chosen_itself() {
        let secrets = Memory::default();
        secrets.set(&key_name("gate"), "k").unwrap();
        let mut team = Settings { connections: vec![gate()], ..Default::default() };
        let agent = |runner: &str, connection: Option<&str>| Agent {
            runner: runner.into(),
            connection: connection.map(String::from),
            ..Default::default()
        };
        let goes = |team: &Settings, a: &Agent| of(a, team, &secrets).map(|x| x.id().to_string());
        let (plain, fixed) = (agent("claude-code", None), agent("claude-code", Some(LOGIN)));
        assert_eq!(goes(&team, &plain).unwrap(), LOGIN);

        team.access.insert(Provider::Claude, "gate".into());
        assert_eq!(goes(&team, &plain).unwrap(), "gate");
        assert_eq!(goes(&team, &fixed).unwrap(), LOGIN);
        // The other tool, and those that bring their own way, are left alone.
        assert_eq!(goes(&team, &agent("codex", None)).unwrap(), LOGIN);
        assert_eq!(goes(&team, &agent("acme/run@1", None)).unwrap(), LOGIN);

        team.access.insert(Provider::Openai, "gate".into());
        assert!(goes(&team, &agent("codex", None)).unwrap_err().contains("other provider"));

        team.connections.clear();
        assert!(goes(&team, &plain).unwrap_err().contains("gate"));
    }

    #[test]
    fn a_key_brings_its_address_and_its_names() {
        let a = ApiKey::new(gate(), Some("k".into()));
        assert!(a.ready().is_ok());
        assert_eq!(a.endpoint().unwrap(), Endpoint { name: "Gate", url: Some("https://llm.example.com"), key: "k" });
        assert_eq!((a.model("claude-opus-5-6"), a.model("claude-haiku-5-5")), ("company-opus", "claude-haiku-5-5"));
        assert_eq!((AppLogin.endpoint(), AppLogin.model("x")), (None, "x"));
    }

    #[test]
    fn nothing_starts_without_a_key_or_with_an_unsafe_address() {
        for key in [None, Some(" ".to_string())] {
            assert!(ApiKey::new(gate(), key).ready().unwrap_err().contains("no key"))
        }
        let open = Connection { base_url: "http://llm.example.com".into(), ..gate() };
        assert!(ApiKey::new(open, Some("k".into())).ready().is_err());
    }
}

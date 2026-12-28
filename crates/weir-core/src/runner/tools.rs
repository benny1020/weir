//! The command line tools on this computer: which there are, how to sign in to them and how to update them.

use std::time::Duration;

use serde_json::{Value, json};
use tokio_util::sync::CancellationToken;

use crate::model::Provider;
use crate::proc::{self, End, Job};

pub struct Tool {
    /// The `runner` of an agent.
    pub runner: &'static str,
    pub name: &'static str,
    pub provider: Provider,
    bin: &'static str,
    /// The version this release was tested with. Older ones may lack a flag.
    tested: &'static str,
    status: &'static [&'static str],
    pub sign_in: &'static str,
    /// With the tool's own installer, and with Homebrew.
    update: [&'static str; 2],
}

pub static TOOLS: [Tool; 2] = [
    Tool {
        runner: "claude-code",
        name: "Claude Code",
        provider: Provider::Claude,
        bin: "claude",
        tested: "2.1.358",
        status: &["auth", "status"],
        sign_in: "claude auth login",
        update: ["claude update", "brew upgrade --cask claude-code"],
    },
    Tool {
        runner: "codex",
        name: "Codex",
        provider: Provider::Openai,
        bin: "codex",
        tested: "0.180.0",
        status: &["login", "status"],
        sign_in: "codex login",
        update: ["npm install -g @openai/codex@latest", "brew upgrade --cask codex"],
    },
];

pub fn find(runner: &str) -> Option<&'static Tool> {
    TOOLS.iter().find(|t| t.runner == runner)
}

/// What a person runs in a terminal, by the code of the trouble it is good for.
pub fn fixes(runner: &str) -> Value {
    find(runner).map_or(Value::Null, |t| json!({"sign-in": t.sign_in, "model": t.update_command()}))
}

impl Tool {
    /// How to bring it up to date depends on where it came from.
    fn update_command(&self) -> &'static str {
        let at = proc::which(self.bin).and_then(|p| p.canonicalize().ok());
        let brew = at.is_some_and(|p| p.components().any(|c| c.as_os_str() == "Caskroom"));
        self.update[usize::from(brew)]
    }

    /// Whether it is there and signed in, without spending anything.
    pub async fn probe(&self) -> Value {
        let mut out = json!({
            "runner": self.runner,
            "name": self.name,
            "provider": self.provider,
            "installed": proc::which(self.bin).is_some(),
            "tested": self.tested,
            "sign_in": self.sign_in,
            "update": self.update_command(),
        });
        if out["installed"] == true {
            let ((_, version), (known, status)) = tokio::join!(self.ask(&["--version"]), self.ask(self.status));
            let version = number(&version);
            out["old"] = older(version, self.tested).into();
            out["version"] = version.into();
            out["signed_in"] = (known && !status.contains("\"loggedIn\": false")).into()
        }
        out
    }

    /// Whether it went well, and what it said.
    async fn ask(&self, args: &[&str]) -> (bool, String) {
        let mut out = String::new();
        let argv = [self.bin].iter().chain(args).map(|s| s.to_string()).collect();
        let job = Job { argv, dir: std::env::temp_dir(), limit: Duration::from_secs(15), ..Default::default() };
        let end = proc::run(job, &CancellationToken::new(), |_, line| {
            out += line;
            out.push('\n');
            false
        })
        .await;
        (matches!(end, Ok(End::Exit(0))), out)
    }
}

fn number(said: &str) -> &str {
    said.split(|c: char| !(c.is_ascii_digit() || c == '.')).find(|s| s.contains('.')).unwrap_or("")
}
fn older(a: &str, b: &str) -> bool {
    let n = |s: &str| s.split('.').map(|x| x.parse::<u32>().unwrap_or(0)).collect::<Vec<_>>();
    n(a) < n(b)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_are_read_and_compared_as_numbers() {
        assert_eq!(number("2.1.358 (Claude Code)\n"), "2.1.358");
        assert_eq!(number("codex-cli 0.180.0"), "0.180.0");
        assert!(older("0.99.0", "0.180.0") && !older("2.1.400", "2.1.358") && older("", "1.0"));
    }

    #[test]
    fn every_tool_says_how_to_put_things_right() {
        for t in &TOOLS {
            let f = fixes(t.runner);
            assert!(f["sign-in"].as_str().unwrap().starts_with(t.bin) && f["model"].is_string());
        }
        assert!(fixes("acme/run@1").is_null());
    }
}

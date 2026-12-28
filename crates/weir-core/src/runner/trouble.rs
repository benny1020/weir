//! Why an agent could not finish, told apart by what helps against it.

use super::text::brief;

#[derive(Debug, Clone, PartialEq)]
pub enum Trouble {
    /// The account or the key is not accepted.
    SignIn(String),
    Model(String),
    /// The account has used what it may use for now.
    Quota(String),
    SessionGone,
    /// The conversation does not fit into the model any more.
    TooLong(String),
    Budget,
    Cancelled,
    Timeout,
    Other(String),
}
impl std::fmt::Display for Trouble {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Trouble::SignIn(s) => write!(f, "sign-in needed: {s}"),
            Trouble::Model(s) => write!(f, "this model cannot be used: {s}"),
            Trouble::Quota(s) => write!(f, "the usage limit was reached: {s}"),
            Trouble::SessionGone => f.write_str("the earlier conversation is no longer available"),
            Trouble::TooLong(s) => write!(f, "this is too long for the model: {s}"),
            Trouble::Budget => f.write_str("the cost limit was reached"),
            Trouble::Cancelled => f.write_str("stopped"),
            Trouble::Timeout => f.write_str("the time limit was reached"),
            Trouble::Other(s) => f.write_str(s),
        }
    }
}

impl Trouble {
    /// The same trouble with its words changed, to hide secrets.
    pub fn map(self, f: impl Fn(&str) -> String) -> Trouble {
        match self {
            Trouble::SignIn(s) => Trouble::SignIn(f(&s)),
            Trouble::Model(s) => Trouble::Model(f(&s)),
            Trouble::Quota(s) => Trouble::Quota(f(&s)),
            Trouble::TooLong(s) => Trouble::TooLong(f(&s)),
            Trouble::Other(s) => Trouble::Other(f(&s)),
            t @ (Trouble::SessionGone | Trouble::Budget | Trouble::Cancelled | Trouble::Timeout) => t,
        }
    }
    /// The name that is kept and that the window knows.
    pub fn code(&self) -> &'static str {
        match self {
            Trouble::SignIn(_) => "sign-in",
            Trouble::Model(_) => "model",
            Trouble::Quota(_) => "quota",
            Trouble::Timeout => "timeout",
            _ => "other",
        }
    }
    /// Trying again does not help. A person has to put something right first.
    pub fn needs_person(&self) -> bool {
        matches!(self, Trouble::SignIn(_) | Trouble::Model(_) | Trouble::Quota(_))
    }
}

pub(super) fn other(e: impl std::fmt::Display) -> Trouble {
    Trouble::Other(e.to_string())
}

/// The tools only say it in words.
pub(super) fn classify(message: &str, status: Option<i64>) -> Trouble {
    let m = message.to_lowercase();
    if matches!(status, Some(401 | 403))
        || [
            "failed to authenticate",
            "invalid api key",
            "not logged in",
            "please run /login",
            "authentication_error",
            "401 unauthorized",
            "codex login",
        ]
        .iter()
        .any(|x| m.contains(x))
    {
        return Trouble::SignIn(brief(message, 300));
    }
    if m.contains("no conversation found")
        || m.contains("no rollout found")
        || m.contains("thread not found")
        || m.contains("session not found")
        // A conversation from another account, after the way to the model was changed.
        || m.contains("invalid_encrypted_content")
    {
        return Trouble::SessionGone;
    }
    if m.contains("model_not_found")
        || (m.contains("model")
            && ["not supported", "does not exist", "not found", "may not have access", "not available"]
                .iter()
                .any(|x| m.contains(x)))
    {
        return Trouble::Model(brief(message, 300));
    }
    if m.contains("usage limit") || m.contains("hit your limit") || m.contains("insufficient_quota") {
        return Trouble::Quota(brief(message, 300));
    }
    if ["prompt is too long", "context_length_exceeded", "exceeds the context window"].iter().any(|x| m.contains(x)) {
        return Trouble::TooLong(brief(message, 300));
    }
    if m.contains("max_budget") || m.contains("maximum budget") {
        return Trouble::Budget;
    }
    Trouble::Other(brief(message, 1500))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn troubles_are_told_apart() {
        assert!(matches!(
            classify("Failed to authenticate. API Error: 401 OAuth access token is invalid.", Some(401)),
            Trouble::SignIn(_)
        ));
        assert!(matches!(
            classify("The 'gpt-6.2' model is not supported when using Codex with a ChatGPT account.", None),
            Trouble::Model(_)
        ));
        assert_eq!(classify("No conversation found with session ID: x", None), Trouble::SessionGone);
        let used = "You\u{2019}ve hit your usage limit. Upgrade to Pro or try again at 11:44 AM.";
        assert!(matches!(classify(used, None), Trouble::Quota(m) if m.contains("11:44 AM")));
        assert!(matches!(classify("Prompt is too long", None), Trouble::TooLong(_)));
        assert_eq!(classify("error_max_budget_usd ", None), Trouble::Budget);
        assert!(matches!(classify("boom", None), Trouble::Other(_)));
    }
}

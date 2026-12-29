//! Addresses, read in one place and strictly.
//!
//! Programs disagree about odd ones: `https://good.example\@evil.example/` is `good.example` to some and
//! `evil.example` to curl. What a person is shown has to be where it goes, so anything that could be read in two ways
//! is no address here.

use anyhow::{Result, bail};

/// Where an address leads, and whether what is sent there can be read on the way.
#[derive(Debug, PartialEq)]
pub struct Place<'a> {
    pub at: &'a str,
    pub encrypted: bool,
}
impl Place<'_> {
    /// Without the port.
    pub fn host(&self) -> &str {
        match self.at.rsplit_once(':') {
            Some((host, port)) if !port.contains(']') => host,
            _ => self.at,
        }
    }
    pub fn here(&self) -> bool {
        ["127.0.0.1", "localhost"].contains(&self.host())
    }
}

const ODD: &str = "this is not a usable address";
const FROM_VALUE: &str = "a secret only goes to a place that is written out, not to one that comes from a value";
const OPEN: &str = "the address has to start with https://";

pub fn read(url: &str) -> std::result::Result<Place<'_>, &'static str> {
    let (encrypted, rest) = match (url.strip_prefix("https://"), url.strip_prefix("http://")) {
        (Some(rest), _) => (true, rest),
        (_, Some(rest)) => (false, rest),
        _ => return Err(OPEN),
    };
    // Every reader ends the host at one of these three, and at nothing else.
    let at = rest.split(['/', '?', '#']).next().unwrap_or("");
    if at.contains("${{") {
        return Err(FROM_VALUE);
    }
    // `[::1]:8080`, or a name.
    let numbers = at.strip_prefix('[').and_then(|x| x.split_once(']'));
    let (host, port) = match numbers {
        Some((n, rest)) => (n, rest.strip_prefix(':').or((!rest.is_empty()).then_some("none"))),
        None => at.rsplit_once(':').map_or((at, None), |(h, p)| (h, Some(p))),
    };
    let fits = |c: char| match numbers {
        Some(_) => c.is_ascii_hexdigit() || matches!(c, ':' | '.'),
        None => c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'),
    };
    let sound = !host.is_empty() && host.chars().all(fits) && port.is_none_or(|p| p.parse::<u16>().is_ok());
    if sound && !url.contains(char::is_control) { Ok(Place { at, encrypted }) } else { Err(ODD) }
}

/// Why nothing secret can be sent there. It may only travel encrypted, or stay on this computer.
pub fn unsafe_for_secrets(url: &str) -> Option<&'static str> {
    match read(url) {
        Ok(p) => (!p.encrypted && !p.here()).then_some(OPEN),
        Err(why) => Some(why),
    }
}

/// An address up to its `?` or `#`, as it is written: signs inside of `${{ … }}` do not count.
pub fn path_of(written: &str) -> &str {
    let mut at = 0;
    while let Some(c) = written[at..].chars().next() {
        if written[at..].starts_with("${{") {
            at += written[at..].find("}}").map_or(written.len() - at, |i| i + 2);
        } else if c == '?' || c == '#' {
            break;
        } else {
            at += c.len_utf8()
        }
    }
    &written[..at]
}
/// Fills the gaps of a path. A value goes in as one name, with its slashes and question marks written so that they mean
/// nothing: `weir/1-go` is a branch and not two folders. `../other` would lead to somebody else's place.
pub fn fill_path(written: &str, value: impl Fn(&str) -> Result<String>) -> Result<String> {
    let mut out = String::new();
    let mut rest = written;
    while let Some(at) = rest.find("${{") {
        out += &rest[..at];
        let end = rest[at..].find("}}").map_or(rest.len(), |e| at + e + 2);
        let v = value(&rest[at..end])?;
        let up = |part: &str| [".", ".."].contains(&part.to_lowercase().replace("%2e", ".").as_str());
        if v.split(['/', '\\']).any(up) {
            bail!("a value in this address leads out of the path that was agreed to")
        }
        for b in v.bytes() {
            match b {
                b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => out.push(b as char),
                _ => out += &format!("%{b:02X}"),
            }
        }
        rest = &rest[end..]
    }
    Ok(out + rest)
}

/// How a place is shown to people. What is no address is shown as it is written, so that it looks as odd as it is.
pub fn shown(url: &str) -> String {
    let whole = if url.contains("://") { url.to_string() } else { format!("https://{url}") };
    read(&whole).map_or_else(|_| url.trim().chars().take(160).collect(), |p| p.at.to_string())
}

/// Whether a setting reads like the name of a computer: `jira.example.com`, and not `Ready` or `two words`.
pub fn is_host(s: &str) -> bool {
    let at = s.split('/').next().unwrap_or("");
    let last = at.rsplit_once(':').map_or(at, |x| x.0).rsplit('.').next().unwrap_or("");
    at.contains('.')
        && last.len() > 1
        && last.chars().all(|c| c.is_ascii_alphabetic())
        && at.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_' | ':'))
        || at.split('.').count() == 4 && at.split('.').all(|n| n.parse::<u8>().is_ok())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_can_be_read_in_two_ways_is_no_address() {
        for (url, at) in [
            ("https://jira.example.com/x?y=a@b", "jira.example.com"),
            ("https://jira.example.com?@evil.example", "jira.example.com"),
            ("http://127.0.0.1:8080", "127.0.0.1:8080"),
            ("https://[2001:db8::1]:8443/x", "[2001:db8::1]:8443"),
            // Past the host it is only a sign like any other.
            ("https://good.example/\\@evil.example", "good.example"),
            ("https://good.example/find?q=a\\b", "good.example"),
        ] {
            assert_eq!(read(url).unwrap().at, at, "{url}");
        }
        for odd in [
            "https://good.example\\@evil.example/x",
            "https://[::1]evil.example/",
            "https://[good.example]/",
            "https://[::1",
            "https://good.example@evil.example/",
            "https://good.example%2F@evil.example/",
            "https://good.example\t.evil.example/",
            "https://good.example\n@evil.example/",
            "https://good.example evil.example/",
            "https://good.example:80:90/",
            "https://good.example:x/",
            "https://göod.example/",
            "https:///x",
            "https://",
            "HTTPS://good.example",
            "ftp://good.example",
            "https:\\\\good.example",
            "https://good.example${{ event.x }}/",
        ] {
            assert!(read(odd).is_err(), "{odd}");
            assert!(unsafe_for_secrets(odd).is_some(), "{odd}");
        }
        assert!(unsafe_for_secrets("http://example.com").is_some());
        assert!(unsafe_for_secrets("http://localhost:9/x").is_none());
        assert!(unsafe_for_secrets("http://localhost.evil.example").is_some());
    }

    #[test]
    fn a_value_does_not_lead_out_of_a_path() {
        let written = "https://a.example/repos/${{ x == '?' }}/hook${{ y }}?q=${{ z }}#top";
        let path = path_of(written);
        assert_eq!(path, "https://a.example/repos/${{ x == '?' }}/hook${{ y }}");
        let fill = |x: &str, y: &str| fill_path(path, |e| Ok(if e.contains("x ==") { x.into() } else { y.into() }));
        for (x, y, filled) in [
            ("one", "s", "one/hooks"),
            ("weir/1-go", "", "weir%2F1-go/hook"),
            ("한 글", "?to=me#", "%ED%95%9C%20%EA%B8%80/hook%3Fto%3Dme%23"),
            ("v1.2..3", "", "v1.2..3/hook"),
        ] {
            assert_eq!(fill(x, y).unwrap(), format!("https://a.example/repos/{filled}"));
        }
        for out in ["..", "%2E.", "../two", "one/../../two", "..\\two", "."] {
            assert!(fill(out, "").is_err(), "{out}");
        }
    }

    #[test]
    fn an_odd_address_is_shown_as_it_is() {
        assert_eq!(shown("https://jira.example.com/x"), "jira.example.com");
        assert_eq!(shown("evil.example.com/path"), "evil.example.com");
        assert_eq!(shown("https://good.example\\@evil.example/x"), "https://good.example\\@evil.example/x");
        assert_eq!(shown("https://${{ event.host }}/x"), "https://${{ event.host }}/x");
        for (s, yes) in [
            ("evil.example.com", true),
            ("10.0.0.7", true),
            ("a.example:80/x", true),
            ("Ready", false),
            ("1.2.0", false),
        ] {
            assert_eq!(is_host(s), yes, "{s}");
        }
    }
}

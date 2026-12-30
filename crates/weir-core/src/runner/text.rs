//! Reading what the tools and the models write.

use std::path::Path;

use serde_json::Value;

use crate::work::is_around;

pub(super) fn brief(s: &str, n: usize) -> String {
    let s = s.trim();
    if s.chars().count() > n { s.chars().take(n).collect::<String>() + "…" } else { s.into() }
}
pub(super) fn text_of(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Array(a) => {
            a.iter().map(|x| x["text"].as_str().unwrap_or("").to_string()).collect::<Vec<_>>().join("\n")
        }
        Value::Null => String::new(),
        o => o.to_string(),
    }
}
/// A path as it is written in the checkout. Another repository of the same run lies beside it.
pub(super) fn short(path: &str, tree: &str) -> String {
    let (at, tree) = (Path::new(path), Path::new(tree));
    let beside =
        tree.parent().filter(|d| is_around(d)).and_then(|d| at.strip_prefix(d).ok()).map(|p| Path::new("..").join(p));
    let own = at.strip_prefix(tree).ok().map(Path::to_path_buf);
    own.or(beside).map_or(path.into(), |p| p.to_string_lossy().into_owned())
}
pub(super) fn shell_line(item: &Value) -> String {
    let all = item["command"].as_str().unwrap_or("");
    // Codex wraps every command in a shell, which says nothing to a reader.
    let bare =
        ["/bin/zsh -lc ", "/bin/zsh -c ", "/bin/bash -lc ", "/bin/bash -c "].iter().find_map(|p| all.strip_prefix(p));
    let line = bare.unwrap_or(all);
    let quote = bare.and_then(|b| ["'", "\""].into_iter().find(|q| b.len() > 1 && b.starts_with(q) && b.ends_with(q)));
    format!("$ {}", brief(quote.map_or(line, |_| &line[1..line.len() - 1]), 200))
}
pub(super) fn tool_line(name: &str, input: &Value, tree: &str) -> String {
    let what = ["command", "file_path", "path", "pattern", "url", "query", "description"]
        .iter()
        .find_map(|k| input[*k].as_str())
        .unwrap_or("");
    let what = brief(&short(what, tree), 200);
    if name == "Bash" { format!("$ {what}") } else { format!("{name} {what}") }
}
/// JSON from a model that may have wrapped it in a code fence.
pub(super) fn loose_json(s: &str) -> Option<Value> {
    let t = s.trim().trim_start_matches("```json").trim_start_matches("```").trim_end_matches("```").trim();
    if !t.starts_with('{') {
        return None;
    }
    serde_json::from_str(t).ok()
}

/// The text under `key` in JSON that is still being written, up to the last whole character.
pub(super) fn so_far(json: &str, key: &str) -> Option<String> {
    // Inside a text the quotes are escaped, so this only finds the key itself.
    let rest = json.split_once(&format!("\"{key}\""))?.1.trim_start().strip_prefix(':')?.trim_start();
    let rest = rest.strip_prefix('"')?;
    let (mut end, mut chars) = (0, rest.char_indices());
    while let Some((i, c)) = chars.next() {
        match c {
            '"' => return serde_json::from_str(&format!("\"{}\"", &rest[..i])).ok(),
            '\\' => match chars.next() {
                Some((_, 'u')) => {
                    let Some((j, _)) = chars.nth(3) else { break };
                    end = j + 1
                }
                Some((j, _)) => end = j + 1,
                None => break,
            },
            _ => end = i + c.len_utf8(),
        }
    }
    let whole = |s: &str| serde_json::from_str::<String>(&format!("\"{s}\"")).ok();
    // Half of a character that takes two escapes is left for later.
    whole(&rest[..end]).or_else(|| whole(&rest[..rest[..end].rfind("\\u")?]))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_command_is_shown_without_the_shell_around_it() {
        let line = |c: &str| shell_line(&json!({"command": c}));
        assert_eq!(line("/bin/zsh -lc 'ls -a; cat x'"), "$ ls -a; cat x");
        assert_eq!(line("/bin/zsh -lc \"echo 'a'\""), "$ echo 'a'");
        assert_eq!(line("/bin/zsh -lc ls"), "$ ls");
        assert_eq!(line("'a' and 'b'"), "$ 'a' and 'b'");
    }

    #[test]
    fn a_text_can_be_read_while_it_is_written() {
        let all = r#"{"reply": "첫 줄\n\"둘\" \ud83d\ude00 끝", "edits": [], "task": ""}"#;
        let mut last = String::new();
        for (i, _) in all.char_indices() {
            let Some(t) = so_far(&all[..i], "reply") else { continue };
            assert!(t.starts_with(&last), "{t:?} after {last:?}");
            last = t
        }
        assert_eq!(last, "첫 줄\n\"둘\" 😀 끝");
        assert_eq!(so_far(r#"{"task": "say \"reply\": \"no\"", "reply": "yes"#, "reply").unwrap(), "yes");
        assert!(so_far(r#"{"reply"#, "reply").is_none());
    }

    #[test]
    fn json_is_found_in_a_fence_but_not_in_prose() {
        assert_eq!(loose_json("```json\n{\"a\":1}\n```").unwrap()["a"], 1);
        assert!(loose_json("I will check {this}").is_none());
    }
}

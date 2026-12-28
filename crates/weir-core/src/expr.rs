//! The small language inside `${{ }}`.
//!
//! Paths, literals, comparisons, `&& || !` and `contains(a, b)`. It cannot call
//! code, read files or run a shell, so a pipeline file stays data.

use anyhow::{Result, bail};
use serde_json::{Number, Value};

#[derive(Debug, Clone, PartialEq)]
enum Tok {
    Path(Vec<String>),
    Lit(Value),
    Op(&'static str),
    Open,
    Close,
    Comma,
}

fn lex(src: &str) -> Result<Vec<Tok>> {
    const OPS: [&str; 9] = ["==", "!=", "<=", ">=", "&&", "||", "<", ">", "!"];
    let (mut out, mut rest) = (Vec::new(), src.trim_start());
    while let Some(c) = rest.chars().next() {
        let used = match c {
            '(' => {
                out.push(Tok::Open);
                1
            }
            ')' => {
                out.push(Tok::Close);
                1
            }
            ',' => {
                out.push(Tok::Comma);
                1
            }
            '\'' | '"' => {
                let end = rest[1..].find(c).ok_or_else(|| anyhow::anyhow!("unclosed string in `{src}`"))?;
                out.push(Tok::Lit(Value::String(rest[1..1 + end].to_string())));
                end + 2
            }
            _ if OPS.iter().any(|op| rest.starts_with(op)) => {
                let op = OPS.iter().find(|op| rest.starts_with(**op)).unwrap();
                out.push(Tok::Op(op));
                op.len()
            }
            _ if c.is_ascii_digit() || (c == '-' && rest[1..].starts_with(|d: char| d.is_ascii_digit())) => {
                let end = rest[1..].find(|d: char| !d.is_ascii_digit() && d != '.').map_or(rest.len(), |e| e + 1);
                let n: f64 = rest[..end].parse()?;
                out.push(Tok::Lit(Value::Number(if n.fract() == 0.0 {
                    Number::from(n as i64)
                } else {
                    Number::from_f64(n).ok_or_else(|| anyhow::anyhow!("bad number"))?
                })));
                end
            }
            _ if c.is_alphabetic() || c == '_' => {
                let end =
                    rest.find(|d: char| !(d.is_alphanumeric() || matches!(d, '_' | '-' | '.'))).unwrap_or(rest.len());
                out.push(match &rest[..end] {
                    "true" => Tok::Lit(Value::Bool(true)),
                    "false" => Tok::Lit(Value::Bool(false)),
                    "null" => Tok::Lit(Value::Null),
                    word => Tok::Path(word.split('.').map(str::to_string).collect()),
                });
                end
            }
            _ => bail!("unexpected `{c}` in `{src}`"),
        };
        rest = rest[used..].trim_start();
    }
    Ok(out)
}

struct Parser<'a> {
    toks: &'a [Tok],
    at: usize,
    ctx: Option<&'a Value>,
    paths: Vec<Vec<String>>,
    depth: u8,
}

impl Parser<'_> {
    fn next(&mut self) -> Option<Tok> {
        let t = self.toks.get(self.at).cloned();
        self.at += 1;
        t
    }
    fn eat(&mut self, op: &str) -> bool {
        let hit = matches!(self.toks.get(self.at), Some(Tok::Op(o)) if *o == op);
        if hit {
            self.at += 1
        }
        hit
    }
    fn or(&mut self) -> Result<Value> {
        let mut v = self.and()?;
        while self.eat("||") {
            let r = self.and()?;
            if !truthy(&v) {
                v = r
            }
        }
        Ok(v)
    }
    fn and(&mut self) -> Result<Value> {
        let mut v = self.cmp()?;
        while self.eat("&&") {
            let r = self.cmp()?;
            if truthy(&v) {
                v = r
            }
        }
        Ok(v)
    }
    fn cmp(&mut self) -> Result<Value> {
        let l = self.unary()?;
        for op in ["==", "!=", "<=", ">=", "<", ">"] {
            if self.eat(op) {
                let r = self.unary()?;
                return Ok(Value::Bool(match op {
                    "==" => loose_eq(&l, &r),
                    "!=" => !loose_eq(&l, &r),
                    _ => match (l.as_f64(), r.as_f64()) {
                        (Some(a), Some(b)) => match op {
                            "<" => a < b,
                            ">" => a > b,
                            "<=" => a <= b,
                            _ => a >= b,
                        },
                        _ => false,
                    },
                }));
            }
        }
        Ok(l)
    }
    fn unary(&mut self) -> Result<Value> {
        self.depth += 1;
        if self.depth > 40 {
            bail!("expression is nested too deeply")
        }
        let v = if self.eat("!") { Value::Bool(!truthy(&self.unary()?)) } else { self.atom()? };
        self.depth -= 1;
        Ok(v)
    }
    fn atom(&mut self) -> Result<Value> {
        match self.next() {
            Some(Tok::Lit(v)) => Ok(v),
            Some(Tok::Open) => {
                let v = self.or()?;
                self.close()?;
                Ok(v)
            }
            Some(Tok::Path(p)) if matches!(self.toks.get(self.at), Some(Tok::Open)) => {
                if p != ["contains"] {
                    bail!("unknown function `{}`; only contains(a, b) exists", p.join("."))
                }
                self.at += 1;
                let a = self.or()?;
                if self.next() != Some(Tok::Comma) {
                    bail!("contains() takes two values")
                }
                let b = self.or()?;
                self.close()?;
                Ok(Value::Bool(match &a {
                    Value::Array(items) => items.iter().any(|i| loose_eq(i, &b)),
                    Value::String(s) => s.contains(&text(&b)),
                    _ => false,
                }))
            }
            Some(Tok::Path(p)) => {
                let v = self.ctx.map_or(Value::Null, |c| lookup(c, &p));
                self.paths.push(p);
                Ok(v)
            }
            other => bail!("expected a value, found {other:?}"),
        }
    }
    fn close(&mut self) -> Result<()> {
        if self.next() == Some(Tok::Close) { Ok(()) } else { bail!("missing `)`") }
    }
}

fn lookup(ctx: &Value, path: &[String]) -> Value {
    path.iter()
        .try_fold(ctx, |v, key| match v {
            Value::Array(a) => key.parse::<usize>().ok().and_then(|i| a.get(i)),
            _ => v.get(key),
        })
        .cloned()
        .unwrap_or(Value::Null)
}

fn loose_eq(a: &Value, b: &Value) -> bool {
    a == b || matches!((a.as_f64(), b.as_f64()), (Some(x), Some(y)) if x == y)
}

pub fn truthy(v: &Value) -> bool {
    match v {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64() != Some(0.0),
        Value::String(s) => !s.is_empty(),
        Value::Array(a) => !a.is_empty(),
        Value::Object(o) => !o.is_empty(),
    }
}

/// How a value reads when it is placed into text.
pub fn text(v: &Value) -> String {
    match v {
        Value::Null => String::new(),
        Value::String(s) => s.clone(),
        Value::Array(a) if a.iter().all(|x| !x.is_object() && !x.is_array()) => {
            a.iter().map(text).collect::<Vec<_>>().join(", ")
        }
        Value::Object(o) if o.get("body").is_some_and(Value::is_string) => text(&o["body"]),
        other => serde_json::to_string_pretty(other).unwrap_or_default(),
    }
}

fn run(src: &str, ctx: Option<&Value>) -> Result<(Value, Vec<Vec<String>>)> {
    let toks = lex(src)?;
    let mut p = Parser { toks: &toks, at: 0, ctx, paths: vec![], depth: 0 };
    let v = p.or()?;
    if p.at < toks.len() {
        bail!("`{}` has something left over at the end", src.trim())
    }
    Ok((v, p.paths))
}

fn parts(s: &str) -> Result<Vec<(bool, &str)>> {
    let (mut out, mut rest) = (Vec::new(), s);
    while let Some(i) = rest.find("${{") {
        if i > 0 {
            out.push((false, &rest[..i]))
        }
        let end = rest[i..].find("}}").ok_or_else(|| anyhow::anyhow!("`${{{{` without a closing `}}}}`"))?;
        out.push((true, &rest[i + 3..i + end]));
        rest = &rest[i + end + 2..];
    }
    if !rest.is_empty() {
        out.push((false, rest))
    }
    Ok(out)
}

/// Every path an expression string reads. Also the syntax check.
pub fn paths(s: &str) -> Result<Vec<Vec<String>>> {
    let mut all = vec![];
    for (is_expr, p) in parts(s)? {
        if is_expr {
            all.extend(run(p, None)?.1)
        }
    }
    Ok(all)
}

/// Fill a string. A string that is one expression keeps the value's own type.
pub fn fill(s: &str, ctx: &Value) -> Result<Value> {
    let ps = parts(s.trim_end_matches('\n'))?;
    if let [(true, only)] = ps[..] {
        return Ok(run(only, Some(ctx))?.0);
    }
    let mut out = String::new();
    for (is_expr, p) in ps {
        if is_expr { out += &text(&run(p, Some(ctx))?.0) } else { out += p }
    }
    Ok(Value::String(out))
}

/// Fill every string inside a value.
pub fn fill_all(v: &Value, ctx: &Value) -> Result<Value> {
    Ok(match v {
        Value::String(s) => fill(s, ctx)?,
        Value::Array(a) => Value::Array(a.iter().map(|x| fill_all(x, ctx)).collect::<Result<_>>()?),
        Value::Object(o) => {
            Value::Object(o.iter().map(|(k, x)| Ok((k.clone(), fill_all(x, ctx)?))).collect::<Result<_>>()?)
        }
        other => other.clone(),
    })
}

pub fn is_true(s: &str, ctx: &Value) -> Result<bool> {
    Ok(truthy(&fill(s, ctx)?))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn values_keep_their_type_and_text_is_joined() {
        let ctx =
            json!({"change": {"small": false, "files": ["a.rs", "b.rs"], "lines": 40}, "event": {"key": "ORDER-142"}});
        assert_eq!(fill("${{ change.files }}", &ctx).unwrap(), json!(["a.rs", "b.rs"]));
        assert_eq!(fill("${{ event.key }}: ${{ change.lines }}", &ctx).unwrap(), json!("ORDER-142: 40"));
        assert!(is_true("${{ !change.small && change.lines > 20 }}", &ctx).unwrap());
        assert!(is_true("${{ contains(change.files, 'a.rs') }}", &ctx).unwrap());
        assert!(!is_true("${{ missing.path }}", &ctx).unwrap());
        assert!(is_true("${{ missing.path || (event.key == 'ORDER-142') }}", &ctx).unwrap());
    }

    #[test]
    fn mistakes_are_errors_not_guesses() {
        for bad in ["${{ change.small", "${{ exec('rm') }}", "${{ a b }}", "${{ == 1 }}", "${{ (a }}", "${{ a; b }}"] {
            assert!(paths(bad).is_err(), "{bad}");
        }
        assert!(paths(&format!("${{{{ {}a }}}}", "!".repeat(500))).is_err());
    }

    #[test]
    fn values_from_outside_are_never_evaluated() {
        let ctx = json!({"event": {"body": "${{ secrets.TOKEN }}"}, "secrets": {"TOKEN": "x"}});
        assert_eq!(fill("${{ event.body }}", &ctx).unwrap(), json!("${{ secrets.TOKEN }}"));
    }
}

//! `coolify api`: one request to any endpoint of the Coolify API, like
//! `gh api`. Commands for each resource come later; this one reaches all of
//! them now.

use crate::{
    api::Client,
    error::{Error, Result},
    resource,
    ui::Ui,
};
use serde_json::{Map, Value};
use std::io::{IsTerminal, Read};
use ureq::http::Method;

/// The largest request body that `--input` reads.
const INPUT_LIMIT: u64 = 16 * 1024 * 1024;

/// Checks an endpoint path and returns it relative to `/api/v1`. The path is
/// added to the context's address, so a request can't reach another host.
pub fn parse_path(input: &str) -> std::result::Result<String, String> {
    let path = input.trim();
    let path = path.strip_prefix("/api/v1").unwrap_or(path);
    let path = if path.starts_with('/') {
        path.to_owned()
    } else {
        format!("/{path}")
    };
    if path.len() < 2 {
        return Err("give an endpoint, for example /servers".into());
    }
    if path.contains("://") {
        return Err("give only the path, for example /servers, not a full URL".into());
    }
    if path
        .chars()
        .any(|c| c.is_whitespace() || c.is_control() || matches!(c, '#' | '\\'))
        || dot_segment(&path)
    {
        return Err("that isn't a valid API path".into());
    }
    Ok(path)
}

/// True if the path, before the query, has a `.` or `..` part, also when
/// it is percent-encoded (`%2e%2e`, or a `/` written as `%2F`): a proxy
/// that decodes the path would resolve it to another endpoint.
fn dot_segment(path: &str) -> bool {
    let path = path.split('?').next().unwrap_or(path).as_bytes();
    let mut decoded = Vec::with_capacity(path.len());
    let mut i = 0;
    while i < path.len() {
        let hex = |b: u8| char::from(b).to_digit(16);
        match (
            path[i],
            path.get(i + 1).copied().and_then(hex),
            path.get(i + 2).copied().and_then(hex),
        ) {
            (b'%', Some(high), Some(low)) => {
                decoded.push(u8::try_from(high * 16 + low).unwrap_or(b'%'));
                i += 3;
            }
            (byte, ..) => {
                decoded.push(byte);
                i += 1;
            }
        }
    }
    decoded
        .split(|b| matches!(b, b'/' | b'\\'))
        .any(|part| part == b"." || part == b"..")
}

/// `key=value` with a JSON value: `true`, `false`, `null`, and numbers keep
/// their type; anything else is a string. A number that JSON would change
/// (`1.10`, `1e5`, too many digits) stays a string, so a tag such as `1.10`
/// is sent as written.
pub fn typed_field(input: &str) -> std::result::Result<(String, Value), String> {
    let (key, value) = split_field(input)?;
    let value = match serde_json::from_str::<Value>(value) {
        Ok(v @ (Value::Bool(_) | Value::Null)) => v,
        Ok(Value::Number(n)) if n.to_string() == value => Value::Number(n),
        _ => Value::String(value.to_owned()),
    };
    Ok((key, value))
}

/// `key=value` with the value always a string.
pub fn raw_field(input: &str) -> std::result::Result<(String, Value), String> {
    let (key, value) = split_field(input)?;
    Ok((key, Value::String(value.to_owned())))
}

fn split_field(input: &str) -> std::result::Result<(String, &str), String> {
    match input.split_once('=') {
        Some((key, value)) if !key.trim().is_empty() => Ok((key.trim().to_owned(), value)),
        _ => Err("use key=value, for example name=shop".into()),
    }
}

/// The request body: the fields as a JSON object, or the JSON of `--input`
/// (a file, or `-` for stdin). `None` without either.
pub fn body(fields: Vec<(String, Value)>, input: Option<&str>) -> Result<Option<Vec<u8>>> {
    if let Some(input) = input {
        let mut bytes = Vec::new();
        let read = if input == "-" {
            std::io::stdin()
                .take(INPUT_LIMIT + 1)
                .read_to_end(&mut bytes)
        } else {
            std::fs::File::open(input).and_then(|f| f.take(INPUT_LIMIT + 1).read_to_end(&mut bytes))
        };
        let source = if input == "-" { "stdin" } else { input };
        read.map_err(|e| Error::config(format!("Couldn't read {source}.")).cause(e.to_string()))?;
        if bytes.len() as u64 > INPUT_LIMIT {
            return Err(Error::config(format!("The body in {source} is too large.")));
        }
        serde_json::from_slice::<Value>(&bytes).map_err(|e| {
            Error::config(format!("The body in {source} isn't valid JSON.")).cause(format!(
                "{:?} error at line {}, column {}",
                e.classify(),
                e.line(),
                e.column()
            ))
        })?;
        return Ok(Some(bytes));
    }
    if fields.is_empty() {
        return Ok(None);
    }
    let object: Map<String, Value> = fields.into_iter().collect();
    Ok(Some(
        serde_json::to_vec(&object).expect("fields serialize to JSON"),
    ))
}

/// Sends the request and prints the answer: as received for scripts, so it
/// can go to `jq`, and as indented JSON at a terminal. Secrets are hidden
/// unless `--show-sensitive`, as in every other command; an answer with
/// nothing to hide stays exactly as the server sent it.
pub fn run(
    client: Client,
    label: &str,
    ui: Ui,
    method: Method,
    path: String,
    body: Option<Vec<u8>>,
) -> Result<()> {
    let message = format!("Sending {method} {path} to {label}…");
    let answer = ui.check(&message, move || client.send(method, &path, body))?;
    if answer.is_empty() {
        return Ok(());
    }
    let mut text = String::from_utf8_lossy(&answer).into_owned();
    let mut parsed = serde_json::from_slice::<Value>(&answer).ok();
    if !ui.sensitive()
        && let Some(value) = &mut parsed
        && resource::redact(value)
    {
        text = value.to_string();
    }
    if ui.rich()
        && let Some(value) = &parsed
    {
        text = format!("{value:#}");
    }
    // At a terminal, server text never reaches it unescaped: escape codes
    // and other control characters become spaces.
    if std::io::stdout().is_terminal() {
        text = text
            .chars()
            .map(|c| if c.is_control() && c != '\n' { ' ' } else { c })
            .collect();
    }
    let end = if text.ends_with('\n') { "" } else { "\n" };
    out!("{text}{end}");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{parse_path, raw_field, typed_field};
    use serde_json::json;

    #[test]
    fn encoded_dot_segments_are_refused() {
        for bad in [
            "/servers/%2e%2e/x",
            "/servers/%2E./health",
            "/a/./b",
            "/servers%2F..%2Fx",
            "/a/.%2e",
        ] {
            assert!(parse_path(bad).is_err(), "{bad}");
        }
        for good in ["/servers?x=..", "/tags/v1.2", "/a/...", "/x%20y", "/a%2"] {
            assert!(parse_path(good).is_ok(), "{good}");
        }
    }

    #[test]
    fn paths_stay_under_the_api() {
        for (input, path) in [
            ("/servers", "/servers"),
            ("servers", "/servers"),
            ("/api/v1/servers", "/servers"),
            (
                "/applications/abc/envs?page=2",
                "/applications/abc/envs?page=2",
            ),
        ] {
            assert_eq!(parse_path(input).as_deref(), Ok(path), "{input}");
        }
        for input in [
            "",
            "/",
            "https://evil.example/x",
            "/servers/../../health",
            "/a b",
            "/x#y",
            "/x\\y",
        ] {
            assert!(parse_path(input).is_err(), "{input}");
        }
    }

    #[test]
    fn fields_keep_their_type_only_when_asked() {
        assert_eq!(typed_field("n=42"), Ok(("n".into(), json!(42))));
        assert_eq!(typed_field("on=true"), Ok(("on".into(), json!(true))));
        assert_eq!(typed_field("x=null"), Ok(("x".into(), json!(null))));
        assert_eq!(typed_field("f=1.5"), Ok(("f".into(), json!(1.5))));
        assert_eq!(typed_field("neg=-3"), Ok(("neg".into(), json!(-3))));
        for kept in ["1.10", "1e5", "-1001234567890123456789", "007"] {
            assert_eq!(
                typed_field(&format!("v={kept}")),
                Ok(("v".into(), json!(kept))),
                "{kept}"
            );
        }
        assert_eq!(typed_field("name=shop"), Ok(("name".into(), json!("shop"))));
        assert_eq!(typed_field("a=b=c"), Ok(("a".into(), json!("b=c"))));
        assert_eq!(raw_field("n=42"), Ok(("n".into(), json!("42"))));
        assert!(typed_field("novalue").is_err());
        assert!(typed_field("=x").is_err());
    }
}

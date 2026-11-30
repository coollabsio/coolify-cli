//! The shared parts of the resource commands (servers, applications, …):
//! tables and detail views from API JSON, hidden secrets, results, and the
//! question before a delete. A resource module only names its paths,
//! columns, and fields.

use crate::{
    api::Client,
    error::{Error, Result},
    ui::{
        Face, Ui,
        prompt::Session,
        theme::{Tone, paint},
    },
};
use serde::Serialize;
use serde_json::{Map, Value};

/// What replaces a secret in the output.
const HIDDEN: &str = "********";

/// A column of a table, or a line of a detail view: a header and the key of
/// the value, with dots for nested keys (`settings.is_reachable`).
pub struct Column {
    pub header: &'static str,
    pub key: &'static str,
}

pub const fn col(header: &'static str, key: &'static str) -> Column {
    Column { header, key }
}

/// The singular and plural name of a resource, for messages.
pub struct Noun(pub &'static str, pub &'static str);

/// Checks a UUID before it goes into a request path.
pub fn uuid(input: &str) -> std::result::Result<String, String> {
    let input = input.trim();
    if input.is_empty()
        || !input
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    {
        return Err("a UUID has only letters, digits, dashes, and underscores".into());
    }
    Ok(input.to_owned())
}

/// Adds `value` to a request body under `key` when it is given.
pub fn put(body: &mut Map<String, Value>, key: &str, value: Option<impl Serialize>) {
    if let Some(value) = value {
        body.insert(
            key.to_owned(),
            serde_json::to_value(value).expect("values serialize to JSON"),
        );
    }
}

/// True for keys that hold a secret: passwords, secrets, tokens, and keys,
/// but not the IDs of such things (`secret_manager_uuid`). The API sends
/// secrets only to tokens with the `read:sensitive` permission, and the
/// CLI also hides them unless `--show-sensitive` is set.
fn is_secret(key: &str) -> bool {
    let key = key.to_ascii_lowercase();
    if key.ends_with("_uuid") || key.ends_with("_id") || key.ends_with("_ids") {
        return false;
    }
    key.contains("password")
        || key.contains("secret")
        || key == "token"
        || key.ends_with("_token")
        || key.ends_with("api_key")
        || key.ends_with("license_key")
        || key == "private_key"
}

/// Replaces the value of every secret key, at any depth.
pub fn redact(value: &mut Value) {
    match value {
        Value::Object(map) => {
            for (key, child) in map.iter_mut() {
                if is_secret(key) && !matches!(child, Value::Null | Value::Bool(_)) {
                    *child = Value::String(HIDDEN.to_owned());
                } else {
                    redact(child);
                }
            }
        }
        Value::Array(items) => items.iter_mut().for_each(redact),
        _ => {}
    }
}

fn lookup<'a>(value: &'a Value, key: &str) -> &'a Value {
    key.split('.').fold(value, |value, part| &value[part])
}

/// One table cell. Text is escaped, so a value can't break the table or
/// send control codes to the terminal.
fn cell(value: &Value) -> String {
    match value {
        Value::Null => String::new(),
        Value::String(text) => text.escape_debug().to_string(),
        Value::Array(items) => items.iter().map(cell).collect::<Vec<_>>().join(", "),
        Value::Object(_) => value.to_string().escape_debug().to_string(),
        other => other.to_string(),
    }
}

fn unreadable(label: &str) -> Error {
    Error::api(format!("{label} sent an answer this CLI can't read."))
}

/// Asks the API for `path` with an animation at a terminal, and hides
/// secrets unless the user asked for them.
fn fetch(client: Client, ui: Ui, message: &str, path: String) -> Result<Value> {
    let mut value: Value = ui.check(message, move || client.get(&path))?;
    if !ui.sensitive() {
        redact(&mut value);
    }
    Ok(value)
}

/// Lists the resources at `path`. Scripts get the UUID first; people get
/// the name first and the UUID dim.
pub fn list(
    client: Client,
    label: &str,
    ui: Ui,
    json: bool,
    noun: &Noun,
    path: &str,
    columns: &[Column],
) -> Result<()> {
    let message = format!("Looking up {} on {label}…", noun.1);
    let value = fetch(client, ui, &message, path.to_owned())?;
    let items = value.as_array().ok_or_else(|| unreadable(label))?;
    if json {
        outln!("{value}");
        return Ok(());
    }
    if ui.rich() {
        match items.len() {
            0 => {
                ui.say(Face::Idle, &format!("No {} on {label} yet.", noun.1));
                return Ok(());
            }
            1 => ui.say(Face::Happy, &format!("1 {} on {label}.", noun.0)),
            n => ui.say(Face::Happy, &format!("{n} {} on {label}.", noun.1)),
        }
    }
    let swap = ui.rich() && columns.len() > 1 && columns[0].key == "uuid";
    let mut header: Vec<&str> = columns.iter().map(|c| c.header).collect();
    let rows: Vec<Vec<String>> = items
        .iter()
        .map(|item| {
            let mut row: Vec<String> = columns.iter().map(|c| cell(lookup(item, c.key))).collect();
            if swap {
                row[0] = paint(&row[0], Tone::Dim);
                row.swap(0, 1);
            }
            row
        })
        .collect();
    if swap {
        header.swap(0, 1);
    }
    ui.table(&header, &rows);
    Ok(())
}

/// Shows one resource as a list of fields.
pub fn show(
    client: Client,
    label: &str,
    ui: Ui,
    json: bool,
    noun: &Noun,
    path: &str,
    fields: &[Column],
) -> Result<()> {
    let message = format!("Looking up the {} on {label}…", noun.0);
    let value = fetch(client, ui, &message, path.to_owned())?;
    if !value.is_object() {
        return Err(unreadable(label));
    }
    if json {
        outln!("{value}");
        return Ok(());
    }
    if ui.rich() {
        let name = cell(&value["name"]);
        ui.say(Face::Happy, if name.is_empty() { noun.0 } else { &name });
    }
    let rows: Vec<Vec<String>> = fields
        .iter()
        .map(|f| vec![f.header.to_owned(), cell(lookup(&value, f.key))])
        .collect();
    ui.table(&["FIELD", "VALUE"], &rows);
    Ok(())
}

/// Sends a change and reports it: the API's answer for `--format json`,
/// else `message`.
pub fn change(
    client: Client,
    label: &str,
    ui: Ui,
    json: bool,
    request: (ureq::http::Method, String, Option<Value>),
    message: &str,
) -> Result<Value> {
    let (method, path, body) = request;
    let body = body.map(|b| serde_json::to_vec(&b).expect("bodies serialize to JSON"));
    let answer = ui.check(&format!("Sending the change to {label}…"), move || {
        client.send(method, &path, body)
    })?;
    let mut value: Value = if answer.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&answer).map_err(|_| unreadable(label))?
    };
    if !ui.sensitive() {
        redact(&mut value);
    }
    if json {
        outln!("{value}");
    } else if ui.rich() {
        ui.say(Face::Happy, message);
    } else {
        outln!("{message}");
    }
    Ok(value)
}

/// Asks before a change that can't be undone. `--yes` skips the question;
/// without a terminal it is required (a usage error otherwise), so a script
/// never deletes by accident and never waits for an answer.
pub fn confirm(ui: Ui, yes: bool, command: &str, question: &str) -> Result<()> {
    if yes {
        return Ok(());
    }
    if !ui.can_prompt() {
        crate::missing(command, "--yes");
    }
    let items = [
        ("No".to_owned(), "Keep it".to_owned()),
        ("Yes".to_owned(), "This can't be undone".to_owned()),
    ];
    let mut session = Session::start(ui)?;
    if session.select("sure", question, &items, 0, None)? == 1 {
        Ok(())
    } else {
        Err(Error::cancelled("Okay, nothing changed."))
    }
}

#[cfg(test)]
mod tests {
    use super::{cell, redact, uuid};
    use serde_json::json;

    #[test]
    fn secrets_are_hidden_at_any_depth() {
        let mut value = json!([{
            "name": "main",
            "private_key_uuid": "k1",
            "settings": {
                "sentinel_token": "t",
                "logdrain_axiom_api_key": "a",
                "logdrain_newrelic_license_key": "l",
                "postgres_password": "p",
                "manual_webhook_secret_github": "w",
                "is_secret_enabled": true,
                "secret_manager_uuid": "m1",
                "token": null
            }
        }]);
        redact(&mut value);
        let s = &value[0]["settings"];
        for key in [
            "sentinel_token",
            "logdrain_axiom_api_key",
            "logdrain_newrelic_license_key",
            "postgres_password",
            "manual_webhook_secret_github",
        ] {
            assert_eq!(s[key], "********", "{key}");
        }
        assert_eq!(s["is_secret_enabled"], true);
        assert_eq!(s["secret_manager_uuid"], "m1");
        assert_eq!(s["token"], json!(null));
        assert_eq!(value[0]["private_key_uuid"], "k1");
    }

    #[test]
    fn cells_are_one_safe_line() {
        assert_eq!(cell(&json!("a\tb\x1b")), "a\\tb\\u{1b}");
        assert_eq!(
            cell(&json!(["a.example", "b.example"])),
            "a.example, b.example"
        );
        assert_eq!(cell(&json!(null)), "");
        assert_eq!(cell(&json!(true)), "true");
    }

    #[test]
    fn uuids_cannot_change_the_path() {
        assert_eq!(uuid(" og888os "), Ok("og888os".to_owned()));
        for bad in ["", "a/b", "../x", "a?b", "a b"] {
            assert!(uuid(bad).is_err(), "{bad}");
        }
    }
}

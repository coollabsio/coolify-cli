//! Environment variables of an application, service, or database:
//! `coolify app env`, and later `service env` and `database env`. The
//! commands are the same; only the base path changes.

use crate::{
    ApiArgs,
    api::Client,
    error::{Error, Result},
    resource::{self, Column, Noun, col, put},
    ui::Ui,
};
use clap::{Args, Subcommand};
use serde_json::{Map, Value, json};
use ureq::http::Method;

/// Which resource the variables belong to.
pub struct Owner {
    /// The API path of the resource kind: `applications`.
    pub path: &'static str,
    /// The command prefix, for messages: `app`.
    pub command: &'static str,
}

const NOUN: Noun = Noun("variable", "variables");

const COLUMNS: &[Column] = &[
    col("UUID", "uuid"),
    col("KEY", "key"),
    col("VALUE", "value"),
    col("BUILD", "is_buildtime"),
    col("RUNTIME", "is_runtime"),
    col("PREVIEW", "is_preview"),
    col("LITERAL", "is_literal"),
];

const FIELDS: &[Column] = &[
    col("UUID", "uuid"),
    col("Key", "key"),
    col("Value", "value"),
    col("Build time", "is_buildtime"),
    col("Runtime", "is_runtime"),
    col("Preview", "is_preview"),
    col("Literal", "is_literal"),
    col("Multiline", "is_multiline"),
    col("Shown once", "is_shown_once"),
    col("Comment", "comment"),
];

/// The resource that owns the variables.
#[derive(Args)]
pub struct Target {
    #[arg(value_parser = resource::uuid)]
    uuid: String,
    #[command(flatten)]
    api: ApiArgs,
}

#[derive(Subcommand)]
pub enum Env {
    /// List the variables.
    List {
        #[command(flatten)]
        target: Target,
        /// Only the variables of preview deployments.
        #[arg(long, conflicts_with = "all")]
        preview: bool,
        /// All variables: the normal ones, then those of preview
        /// deployments.
        #[arg(long)]
        all: bool,
    },
    /// Show one variable, by its key or UUID.
    Get {
        #[command(flatten)]
        target: Target,
        /// The key or UUID of the variable.
        key: String,
    },
    /// Add a variable.
    #[command(after_help = "\
A value in an argument shows up in shell history. Pipe it in instead:
  printf '%s' \"$SECRET\" | coolify app env create UUID --key API_KEY --value -")]
    Create {
        #[command(flatten)]
        target: Target,
        #[arg(long)]
        key: String,
        /// The value, or `-` to read it from stdin.
        #[arg(long)]
        value: String,
        #[command(flatten)]
        options: Options,
    },
    /// Change the value or the options of a variable, by its key or UUID.
    Update {
        #[command(flatten)]
        target: Target,
        /// The key or UUID of the variable.
        key: String,
        /// The new value, or `-` to read it from stdin.
        #[arg(long)]
        value: String,
        #[command(flatten)]
        options: Options,
    },
    /// Delete a variable, by its key or UUID. It asks first; --yes skips
    /// the question.
    Delete {
        #[command(flatten)]
        target: Target,
        /// The key or UUID of the variable.
        key: String,
        /// Don't ask. Needed without a terminal.
        #[arg(long, short, alias = "force", short_alias = 'f')]
        yes: bool,
    },
    /// Add or change the variables of a .env file: existing keys change,
    /// new keys are added, and nothing is deleted.
    Sync {
        #[command(flatten)]
        target: Target,
        /// The .env file, or `-` for stdin.
        #[arg(long, short)]
        file: String,
        #[command(flatten)]
        options: Options,
    },
}

/// The options of a variable; one that isn't given keeps its value.
#[derive(Args)]
pub struct Options {
    /// Only for preview deployments (applications only).
    #[arg(long, num_args = 0..=1, default_missing_value = "true", require_equals = true, value_name = "BOOL")]
    preview: Option<bool>,
    /// Use the value as it is, without resolving `$VARIABLES` in it.
    #[arg(long = "is-literal", num_args = 0..=1, default_missing_value = "true", require_equals = true, value_name = "BOOL")]
    literal: Option<bool>,
    /// The value has more than one line.
    #[arg(long = "is-multiline", num_args = 0..=1, default_missing_value = "true", require_equals = true, value_name = "BOOL")]
    multiline: Option<bool>,
    /// Show the value only once, after it is saved.
    #[arg(long = "is-shown-once", num_args = 0..=1, default_missing_value = "true", require_equals = true, value_name = "BOOL")]
    shown_once: Option<bool>,
    /// Available during the build.
    #[arg(long = "build-time", num_args = 0..=1, default_missing_value = "true", require_equals = true, value_name = "BOOL")]
    build_time: Option<bool>,
    /// Available when the container runs.
    #[arg(long, num_args = 0..=1, default_missing_value = "true", require_equals = true, value_name = "BOOL")]
    runtime: Option<bool>,
    /// A comment.
    #[arg(long)]
    comment: Option<String>,
}

impl Options {
    fn put(&self, body: &mut Map<String, Value>) {
        put(body, "is_preview", self.preview);
        put(body, "is_literal", self.literal);
        put(body, "is_multiline", self.multiline);
        put(body, "is_shown_once", self.shown_once);
        put(body, "is_buildtime", self.build_time);
        put(body, "is_runtime", self.runtime);
        put(body, "comment", self.comment.as_ref());
    }
}

/// Hides the values unless the user asked for secrets.
fn hide_values(ui: Ui, value: &mut Value) {
    if ui.sensitive() {
        return;
    }
    let hide = |item: &mut Value| {
        for key in ["value", "real_value"] {
            if item[key].is_string() {
                item[key] = Value::String("********".to_owned());
            }
        }
    };
    match value {
        Value::Array(items) => items.iter_mut().for_each(hide),
        Value::Object(_) => hide(value),
        _ => {}
    }
}

/// All variables of the resource, as the API sends them.
fn fetch(client: &Client, label: &str, ui: Ui, base: &str) -> Result<Vec<Value>> {
    let client = client.clone();
    let path = format!("{base}/envs");
    let value: Value = ui.check(&format!("Looking up variables on {label}…"), move || {
        client.get(&path)
    })?;
    match value {
        Value::Array(items) => Ok(items),
        _ => Err(Error::api(format!(
            "{label} sent an answer this CLI can't read."
        ))),
    }
}

/// The variable with this UUID or key.
fn find(items: Vec<Value>, key: &str, owner: &Owner, uuid: &str) -> Result<Value> {
    items
        .into_iter()
        .find(|item| item["uuid"] == key || item["key"] == key)
        .ok_or_else(|| {
            Error::not_found(format!(
                "There's no variable {key} on {} {uuid}.",
                owner.command
            ))
            .hint(format!(
                "See them with coolify {} env list {uuid}.",
                owner.command
            ))
        })
}

/// A value from a flag, or from stdin for `-`.
fn value(input: String) -> Result<String> {
    if input != "-" {
        return Ok(input);
    }
    let mut text = String::new();
    std::io::Read::read_to_string(
        &mut std::io::Read::take(std::io::stdin(), 1 << 20),
        &mut text,
    )
    .map_err(|e| Error::config("Couldn't read stdin.").cause(e.to_string()))?;
    // A trailing new line from `echo` is not part of the value.
    Ok(text.strip_suffix('\n').unwrap_or(&text).to_owned())
}

pub fn run(owner: &Owner, command: Env, ui: Ui, json: bool) -> Result<()> {
    match command {
        Env::List {
            target,
            preview,
            all,
        } => list(owner, &target, preview, all, ui, json),
        Env::Get { target, key } => get(owner, &target, &key, ui, json),
        Env::Create {
            target,
            key,
            value: text,
            options,
        } => {
            let mut body = Map::new();
            put(&mut body, "key", Some(&key));
            put(&mut body, "value", Some(value(text)?));
            options.put(&mut body);
            let message = format!("Added {key}.");
            send(
                owner,
                &target,
                ui,
                json,
                (Method::POST, "", Some(body)),
                &message,
            )
        }
        Env::Update {
            target,
            key,
            value: text,
            options,
        } => {
            // The API finds the variable by its key, so a UUID becomes a key.
            let (client, label) = crate::client(&target.api)?;
            let base = format!("/{}/{}", owner.path, target.uuid);
            let item = find(
                fetch(&client, &label, ui, &base)?,
                &key,
                owner,
                &target.uuid,
            )?;
            let key = item["key"].as_str().unwrap_or(&key).to_owned();
            let mut body = Map::new();
            put(&mut body, "key", Some(&key));
            put(&mut body, "value", Some(value(text)?));
            options.put(&mut body);
            let message = format!("Updated {key}.");
            send(
                owner,
                &target,
                ui,
                json,
                (Method::PATCH, "", Some(body)),
                &message,
            )
        }
        Env::Delete { target, key, yes } => {
            let (client, label) = crate::client(&target.api)?;
            let base = format!("/{}/{}", owner.path, target.uuid);
            let item = find(
                fetch(&client, &label, ui, &base)?,
                &key,
                owner,
                &target.uuid,
            )?;
            let (Some(uuid), Some(key)) = (item["uuid"].as_str(), item["key"].as_str()) else {
                return Err(Error::api(format!(
                    "{label} sent an answer this CLI can't read."
                )));
            };
            let question = format!("Delete {key} from {} {}?", owner.command, target.uuid);
            resource::confirm(ui, yes, &format!("{} env delete", owner.command), &question)?;
            let message = format!("Deleted {key}.");
            send(
                owner,
                &target,
                ui,
                json,
                (Method::DELETE, &format!("/{uuid}"), None),
                &message,
            )
        }
        Env::Sync {
            target,
            file,
            options,
        } => sync(owner, &target, &file, &options, ui, json),
    }
}

fn list(
    owner: &Owner,
    target: &Target,
    preview: bool,
    all: bool,
    ui: Ui,
    json: bool,
) -> Result<()> {
    let (client, label) = crate::client(&target.api)?;
    let base = format!("/{}/{}", owner.path, target.uuid);
    let mut items = fetch(&client, &label, ui, &base)?;
    let is_preview = |item: &Value| item["is_preview"].as_bool().unwrap_or(false);
    if all {
        items.sort_by_key(is_preview);
    } else {
        items.retain(|item| is_preview(item) == preview);
    }
    let mut value = Value::Array(items);
    hide_values(ui, &mut value);
    if json {
        outln!("{value}");
    } else {
        let items = value.as_array().map(Vec::as_slice).unwrap_or_default();
        resource::table(ui, &label, &NOUN, items, COLUMNS);
    }
    Ok(())
}

fn get(owner: &Owner, target: &Target, key: &str, ui: Ui, json: bool) -> Result<()> {
    let (client, label) = crate::client(&target.api)?;
    let base = format!("/{}/{}", owner.path, target.uuid);
    let mut item = find(fetch(&client, &label, ui, &base)?, key, owner, &target.uuid)?;
    hide_values(ui, &mut item);
    if json {
        outln!("{item}");
    } else {
        let rows: Vec<Vec<String>> = FIELDS
            .iter()
            .map(|f| vec![f.header.to_owned(), cell(&item[f.key])])
            .collect();
        ui.table(&["FIELD", "VALUE"], &rows);
    }
    Ok(())
}

fn cell(value: &Value) -> String {
    match value {
        Value::Null => String::new(),
        Value::String(text) => text.escape_debug().to_string(),
        other => other.to_string(),
    }
}

/// Sends a change to `{base}/envs{suffix}` and reports it.
fn send(
    owner: &Owner,
    target: &Target,
    ui: Ui,
    json: bool,
    request: (Method, &str, Option<Map<String, Value>>),
    message: &str,
) -> Result<()> {
    let (method, suffix, body) = request;
    let (client, label) = crate::client(&target.api)?;
    let path = format!("/{}/{}/envs{suffix}", owner.path, target.uuid);
    resource::change(
        client,
        &label,
        ui,
        json,
        (method, path, body.map(Value::Object)),
        message,
    )?;
    Ok(())
}

/// Changes the existing keys of a .env file in one request, and adds the
/// new ones one by one. Nothing is deleted.
fn sync(
    owner: &Owner,
    target: &Target,
    file: &str,
    options: &Options,
    ui: Ui,
    json: bool,
) -> Result<()> {
    let text = read_file(file)?;
    let pairs = parse_env(&text)?;
    if pairs.is_empty() {
        return Err(Error::config(format!("{file} has no variables.")));
    }
    let (client, label) = crate::client(&target.api)?;
    let base = format!("/{}/{}", owner.path, target.uuid);
    let existing: Vec<String> = fetch(&client, &label, ui, &base)?
        .iter()
        .filter_map(|item| item["key"].as_str().map(str::to_owned))
        .collect();
    let entry = |key: &str, value: &str| {
        let mut body = Map::new();
        put(&mut body, "key", Some(key));
        put(&mut body, "value", Some(value));
        options.put(&mut body);
        if value.contains('\n') {
            body.insert("is_multiline".to_owned(), Value::Bool(true));
        }
        Value::Object(body)
    };
    let (update, create): (Vec<_>, Vec<_>) =
        pairs.iter().partition(|(key, _)| existing.contains(key));
    if !update.is_empty() {
        let data: Vec<Value> = update.iter().map(|(k, v)| entry(k, v)).collect();
        let path = format!("{base}/envs/bulk");
        resource::send(
            client.clone(),
            &label,
            ui,
            (Method::PATCH, path, Some(json!({ "data": data }))),
        )?;
    }
    for (key, value) in &create {
        let path = format!("{base}/envs");
        resource::send(
            client.clone(),
            &label,
            ui,
            (Method::POST, path, Some(entry(key, value))),
        )?;
    }
    let message = format!(
        "Synced {} variables: {} changed, {} added.",
        pairs.len(),
        update.len(),
        create.len()
    );
    let summary = json!({ "changed": update.len(), "added": create.len() });
    resource::report(ui, json, &summary, &message);
    Ok(())
}

fn read_file(path: &str) -> Result<String> {
    use std::io::Read;
    let mut text = String::new();
    let read = if path == "-" {
        std::io::stdin().take(1 << 20).read_to_string(&mut text)
    } else {
        std::fs::File::open(path).and_then(|f| f.take(1 << 20).read_to_string(&mut text))
    };
    read.map_err(|e| Error::config(format!("Couldn't read {path}.")).cause(e.to_string()))?;
    Ok(text)
}

/// Parses a .env file: `KEY=value`, `KEY="value"`, `KEY='value'`, quoted
/// values over more lines, `export KEY=value`, comments, and empty lines.
/// Like the Go CLI, it doesn't expand `$VARIABLES` or escapes.
fn parse_env(text: &str) -> Result<Vec<(String, String)>> {
    let mut out = Vec::new();
    let mut lines = text.lines().enumerate();
    while let Some((number, line)) = lines.next() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let trimmed = trimmed.strip_prefix("export ").unwrap_or(trimmed);
        let Some((key, value)) = trimmed.split_once('=') else {
            return Err(Error::config(format!("Line {} has no `=`.", number + 1)));
        };
        let key = key.trim();
        if key.is_empty() {
            return Err(Error::config(format!("Line {} has no key.", number + 1)));
        }
        let value = value.trim_start();
        let quote = value.chars().next().filter(|c| matches!(c, '"' | '\''));
        let value = match quote {
            Some(q) if value.len() > 1 && value.ends_with(q) => {
                value[1..value.len() - 1].to_owned()
            }
            Some(q) => {
                // A quoted value that goes on until a line ends with the quote.
                let mut value = value[1..].to_owned();
                loop {
                    let Some((_, next)) = lines.next() else {
                        return Err(Error::config(format!(
                            "The value of {key} has no closing {q}."
                        )));
                    };
                    value.push('\n');
                    if let Some(end) = next.strip_suffix(q) {
                        value.push_str(end);
                        break;
                    }
                    value.push_str(next);
                }
                value
            }
            None => value.trim_end().to_owned(),
        };
        out.push((key.to_owned(), value));
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::{COLUMNS, FIELDS, parse_env};
    use serde_json::Value;

    #[test]
    fn env_files_parse_like_the_go_cli() {
        let text =
            "# comment\nA=1\nexport B = \"two words\"\nC='x=y'\n\nD=\"line 1\nline 2\"\nE=\n";
        assert_eq!(
            parse_env(text).unwrap(),
            [
                ("A".into(), "1".into()),
                ("B".into(), "two words".into()),
                ("C".into(), "x=y".into()),
                ("D".into(), "line 1\nline 2".into()),
                ("E".into(), String::new()),
            ]
        );
        assert!(parse_env("NOEQUALS\n").is_err());
        assert!(parse_env("=x\n").is_err());
        assert!(parse_env("A=\"open\n").is_err());
    }

    #[test]
    fn columns_match_openapi() {
        let spec: Value = serde_json::from_str(
            &std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/openapi/coolify.json"))
                .unwrap(),
        )
        .unwrap();
        let env = &spec["components"]["schemas"]["EnvironmentVariable"]["properties"];
        for c in COLUMNS.iter().chain(FIELDS) {
            assert!(
                !env[c.key].is_null(),
                "EnvironmentVariable has no {}",
                c.key
            );
        }
    }
}

//! Environment variables of an application, service, or database:
//! `coolify app env`, `service env`, and `database env`. The
//! commands are the same; only the base path changes.

use crate::{
    api::Client,
    error::{Error, Result},
    resource::{self, Column, Noun, Owner, Target, col, put},
    ui::Ui,
};
use clap::{Args, Subcommand};
use serde_json::{Map, Value, json};
use ureq::http::Method;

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
        #[arg(value_parser = resource::text)]
        key: String,
        /// The variable of preview deployments with this key
        /// (applications only).
        #[arg(long)]
        preview: bool,
    },
    /// Add a variable.
    #[command(after_help = "\
A value in an argument shows up in shell history. Pipe it in instead:
  printf '%s' \"$SECRET\" | coolify app env create UUID --key API_KEY --value -")]
    Create {
        #[command(flatten)]
        target: Target,
        /// The name of the variable, for example `API_KEY`.
        #[arg(long, value_parser = resource::text)]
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
        #[arg(value_parser = resource::text)]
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
        #[arg(value_parser = resource::text)]
        key: String,
        /// The variable of preview deployments with this key
        /// (applications only).
        #[arg(long)]
        preview: bool,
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
    /// Coolify takes `--preview`, `--build-time`, and `--runtime` only for
    /// application variables; services and databases would drop them
    /// without a word.
    fn check(&self, owner: &Owner) {
        let app_only =
            self.preview.is_some() || self.build_time.is_some() || self.runtime.is_some();
        if app_only && owner.path != "applications" {
            crate::conflict(
                &format!("{} env", owner.command),
                &format!(
                    "--preview, --build-time, and --runtime are for application variables; `{} env` doesn't take them",
                    owner.command
                ),
            );
        }
    }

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

/// All variables of the resource, as the API sends them.
fn fetch(client: &Client, label: &str, ui: Ui, base: &str) -> Result<Vec<Value>> {
    let client = client.clone();
    let path = format!("{base}/envs");
    let value: Value = ui.check(&format!("Looking up variables on {label}…"), move || {
        client.get(&path)
    })?;
    match value {
        Value::Array(items) => Ok(items),
        _ => Err(crate::resource::unreadable(label)),
    }
}

/// The variable with this UUID, or with this key. An application can have
/// two variables with one key: the normal one, and the one for preview
/// deployments (Coolify makes that copy of each new variable). A key
/// means the normal one, and the other one with `--preview`.
fn find(items: &[Value], key: &str, preview: bool, owner: &Owner, uuid: &str) -> Result<Value> {
    if let Some(item) = items.iter().find(|item| item["uuid"] == key) {
        return Ok(item.clone());
    }
    let is_preview = |item: &Value| item["is_preview"].as_bool().unwrap_or(false);
    if let Some(item) = items
        .iter()
        .find(|item| item["key"] == key && is_preview(item) == preview)
    {
        only_one(items, key, preview, owner, uuid)?;
        return Ok(item.clone());
    }
    let command = owner.command;
    let hint = if !items.iter().any(|item| item["key"] == key) {
        format!("See them with coolify {command} env list {uuid}.")
    } else if preview {
        format!("{key} is a normal variable: leave out --preview.")
    } else {
        format!("{key} is only a variable of preview deployments: add --preview.")
    };
    let kind = if preview {
        "preview variable"
    } else {
        "variable"
    };
    Err(Error::not_found(format!("There's no {kind} {key} on {command} {uuid}.")).hint(hint))
}

/// Refuses a key that is there more than once. Coolify looks for the key
/// and then adds the variable, without a lock: two clients that add a key
/// at the same moment can both add it (seen with v4.5 and v4.6; the
/// database of v4.7.10 refuses the second one). A command by key would
/// then work on one of them, and the user could not know which.
fn only_one(items: &[Value], key: &str, preview: bool, owner: &Owner, uuid: &str) -> Result<()> {
    let uuids: Vec<&str> = items
        .iter()
        .filter(|item| {
            item["key"] == key && item["is_preview"].as_bool().unwrap_or(false) == preview
        })
        .filter_map(|item| item["uuid"].as_str())
        .collect();
    if uuids.len() < 2 {
        return Ok(());
    }
    let command = owner.command;
    Err(Error::api(format!(
        "{key} is there {} times on {command} {uuid}: {}.",
        uuids.len(),
        uuids.join(", ")
    ))
    .hint(format!(
        "Delete the ones that you don't want by UUID: coolify {command} env delete {uuid} <variable-uuid>."
    )))
}

/// `--preview` is for application variables: services and databases have
/// no preview deployments.
fn no_preview(owner: &Owner, preview: bool) {
    if preview && owner.path != "applications" {
        crate::conflict(
            &format!("{} env", owner.command),
            &format!(
                "--preview is for application variables; `{} env` doesn't take it",
                owner.command
            ),
        );
    }
}

pub fn run(owner: &Owner, command: Env, ui: Ui) -> Result<()> {
    if let Env::Create { options, .. } | Env::Update { options, .. } | Env::Sync { options, .. } =
        &command
    {
        options.check(owner);
    }
    match command {
        Env::List {
            mut target,
            preview,
            all,
        } => list(owner, &mut target, preview, all, ui),
        Env::Get {
            mut target,
            key,
            preview,
        } => {
            no_preview(owner, preview);
            get(owner, &mut target, &key, preview, ui)
        }
        Env::Create {
            mut target,
            key,
            value: text,
            options,
        } => create(owner, &mut target, &key, &text, &options, ui),
        Env::Update {
            mut target,
            key,
            value: text,
            options,
        } => {
            // The API finds the variable by its key, so a UUID becomes a key.
            let (client, label) = target.connect(owner)?;
            let base = format!("/{}/{}", owner.path, target.uuid);
            let items = fetch(&client, &label, ui, &base)?;
            let item = find(
                &items,
                &key,
                options.preview.unwrap_or(false),
                owner,
                &target.uuid,
            )?;
            let key = item["key"].as_str().unwrap_or(&key).to_owned();
            // Also for a UUID: Coolify would change the first variable with
            // this key, which may be another one.
            let kind = item["is_preview"].as_bool().unwrap_or(false);
            only_one(&items, &key, kind, owner, &target.uuid)?;
            let mut body = Map::new();
            put(&mut body, "key", Some(&key));
            put(&mut body, "value", Some(resource::value_or_stdin(&text)?));
            options.put(&mut body);
            // A key can have a normal and a preview variable, and the API
            // takes the normal one unless told otherwise: keep the kind of
            // the variable that was found.
            if owner.path == "applications" && options.preview.is_none() {
                put(&mut body, "is_preview", item["is_preview"].as_bool());
            }
            let message = format!("Updated {key}.");
            send(
                (client, label),
                &base,
                ui,
                (Method::PATCH, "", Some(body)),
                &message,
            )
            .map(drop)
        }
        Env::Delete {
            mut target,
            key,
            preview,
            yes,
        } => {
            no_preview(owner, preview);
            let (client, label) = target.connect(owner)?;
            let base = format!("/{}/{}", owner.path, target.uuid);
            let item = find(
                &fetch(&client, &label, ui, &base)?,
                &key,
                preview,
                owner,
                &target.uuid,
            )?;
            let (Some(uuid), Some(key)) = (item["uuid"].as_str(), item["key"].as_str()) else {
                return Err(crate::resource::unreadable(&label));
            };
            let question = format!("Delete {key} from {} {}?", owner.command, target.uuid);
            resource::confirm(ui, yes, &format!("{} env delete", owner.command), &question)?;
            let message = format!("Deleted {key}.");
            let suffix = format!("/{uuid}");
            send(
                (client, label),
                &base,
                ui,
                (Method::DELETE, &suffix, None),
                &message,
            )
            .map(drop)
        }
        Env::Sync {
            mut target,
            file,
            options,
        } => sync(owner, &mut target, &file, &options, ui),
    }
}

fn list(owner: &Owner, target: &mut Target, preview: bool, all: bool, ui: Ui) -> Result<()> {
    let (client, label) = target.connect(owner)?;
    let base = format!("/{}/{}", owner.path, target.uuid);
    let mut items = fetch(&client, &label, ui, &base)?;
    let is_preview = |item: &Value| item["is_preview"].as_bool().unwrap_or(false);
    if all {
        items.sort_by_key(is_preview);
    } else {
        items.retain(|item| is_preview(item) == preview);
    }
    let mut value = Value::Array(items);
    resource::hide_variables(ui, &mut value);
    if ui.json() {
        outln!("{value}");
    } else {
        let items = value.as_array().map(Vec::as_slice).unwrap_or_default();
        resource::table(ui, &label, &NOUN, items, COLUMNS);
    }
    Ok(())
}

fn get(owner: &Owner, target: &mut Target, key: &str, preview: bool, ui: Ui) -> Result<()> {
    let (client, label) = target.connect(owner)?;
    let base = format!("/{}/{}", owner.path, target.uuid);
    let mut item = find(
        &fetch(&client, &label, ui, &base)?,
        key,
        preview,
        owner,
        &target.uuid,
    )?;
    resource::hide_variables(ui, &mut item);
    if ui.json() {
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
        Value::String(text) => resource::safe(text),
        other => other.to_string(),
    }
}

/// Adds a variable. A key that exists already gets a hint to update it.
fn create(
    owner: &Owner,
    target: &mut Target,
    key: &str,
    text: &str,
    options: &Options,
    ui: Ui,
) -> Result<()> {
    let mut body = Map::new();
    put(&mut body, "key", Some(key));
    put(&mut body, "value", Some(resource::value_or_stdin(text)?));
    options.put(&mut body);
    let message = format!("Added {key}.");
    let answer = send(
        target.connect(owner)?,
        &format!("/{}/{}", owner.path, target.uuid),
        ui,
        (Method::POST, "", Some(body)),
        &message,
    )
    .map_err(|e| {
        // Coolify answers 409 when the key exists (it also makes a
        // preview copy of each new variable by itself).
        if e.raw_cause() == Some("HTTP 409") {
            let command = format!(
                "coolify {} env update {} {key} --value …",
                owner.command, target.uuid
            );
            e.hint(format!("Change it with {command}"))
        } else {
            e
        }
    })?;
    resource::print_uuid(ui, &answer["uuid"], "Its UUID");
    Ok(())
}

/// Sends a change to `{base}/envs{suffix}` with the client of the lookup
/// before it, so both requests share one connection.
fn send(
    (client, label): (Client, String),
    base: &str,
    ui: Ui,
    request: (Method, &str, Option<Map<String, Value>>),
    message: &str,
) -> Result<Value> {
    let (method, suffix, body) = request;
    let path = format!("{base}/envs{suffix}");
    let request = (method, path, body.map(Value::Object));
    let mut value = resource::send(client, &label, ui, request)?;
    resource::hide_variables(ui, &mut value);
    resource::report(ui, &value, message);
    Ok(value)
}

/// Changes the existing keys of a .env file in one request, and adds the
/// new ones one by one. Nothing is deleted.
fn sync(owner: &Owner, target: &mut Target, file: &str, options: &Options, ui: Ui) -> Result<()> {
    let text = read_file(file)?;
    // A key that is in the file twice counts once; the last value wins,
    // as it would for a shell that reads the file.
    let mut pairs: Vec<(String, String)> = Vec::new();
    for (key, value) in parse_env(text.trim_start_matches('\u{feff}'))? {
        match pairs.iter_mut().find(|(k, _)| *k == key) {
            Some(pair) => pair.1 = value,
            None => pairs.push((key, value)),
        }
    }
    if pairs.is_empty() {
        let name = if file == "-" { "Stdin" } else { file };
        return Err(Error::config(format!("{name} has no variables.")));
    }
    let (client, label) = target.connect(owner)?;
    let base = format!("/{}/{}", owner.path, target.uuid);
    // Only variables of the kind being synced count: the bulk request
    // changes a preview variable only with `--preview`.
    let preview = options.preview.unwrap_or(false);
    let items = fetch(&client, &label, ui, &base)?;
    let mut existing = 0;
    for (key, _) in &pairs {
        only_one(&items, key, preview, owner, &target.uuid)?;
        if items.iter().any(|item| {
            item["key"] == key.as_str() && item["is_preview"].as_bool().unwrap_or(false) == preview
        }) {
            existing += 1;
        }
    }
    let data: Vec<Value> = pairs
        .iter()
        .map(|(key, value)| {
            let mut body = Map::new();
            put(&mut body, "key", Some(key));
            put(&mut body, "value", Some(value));
            options.put(&mut body);
            if value.contains('\n') {
                body.insert("is_multiline".to_owned(), Value::Bool(true));
            }
            Value::Object(body)
        })
        .collect();
    // One request for all: the bulk endpoint changes the keys that exist
    // and adds the others (since Coolify 4.0.0).
    let path = format!("{base}/envs/bulk");
    resource::send(
        client,
        &label,
        ui,
        (Method::PATCH, path, Some(json!({ "data": data }))),
    )?;
    let added = pairs.len() - existing;
    let noun = if pairs.len() == 1 {
        "variable"
    } else {
        "variables"
    };
    let message = format!(
        "Synced {} {noun}: {existing} existing, {added} added.",
        pairs.len()
    );
    // Keep the legacy JSON count for scripts. It counts keys present before sync.
    let summary = json!({ "existing": existing, "changed": existing, "added": added });
    resource::report(ui, &summary, &message);
    Ok(())
}

fn read_file(path: &str) -> Result<String> {
    resource::read_text(path, 1 << 20)
}

/// The text before the closing quote `q`: the line ends with it, or a
/// comment follows it (`"value" # note`).
fn closing(text: &str, q: char) -> Option<&str> {
    let text = text.trim_end();
    if let Some(inner) = text.strip_suffix(q) {
        return Some(inner);
    }
    text.match_indices(q)
        .find(|(i, _)| text[i + 1..].trim_start().starts_with('#'))
        .map(|(i, _)| &text[..i])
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
        // Only the start of the line is cut: a space at its end can be part
        // of a quoted value that goes on in the next line.
        let content = line.trim_start();
        let content = content.strip_prefix("export ").unwrap_or(content);
        let Some((key, value)) = content.split_once('=') else {
            return Err(Error::config(format!("Line {} has no `=`.", number + 1)));
        };
        let key = key.trim();
        if key.is_empty() {
            return Err(Error::config(format!("Line {} has no key.", number + 1)));
        }
        // The rule of Coolify for a key. A line that breaks it is mostly not
        // a `KEY=value` line at all, and Coolify would refuse the whole file.
        let is_name = key.chars().enumerate().all(|(index, c)| {
            c == '_' || c.is_ascii_alphabetic() || (index > 0 && (c.is_ascii_digit() || c == '.'))
        });
        if !is_name {
            let shown: String = resource::safe(key).chars().take(40).collect();
            return Err(Error::config(format!(
                "Line {} doesn't start with a variable name: {shown}",
                number + 1
            ))
            .hint("A name has letters, digits, `_`, and `.`, and doesn't start with a digit."));
        }
        let value = value.trim_start();
        let quote = value.chars().next().filter(|c| matches!(c, '"' | '\''));
        let value = match quote {
            Some(q) => {
                if let Some(inner) = closing(&value[1..], q) {
                    out.push((key.to_owned(), inner.to_owned()));
                    continue;
                }
                // A quoted value that goes on until a line closes the quote.
                let mut value = value[1..].to_owned();
                loop {
                    let Some((_, next)) = lines.next() else {
                        return Err(Error::config(format!(
                            "The value of {key} has no closing {q}."
                        )));
                    };
                    value.push('\n');
                    if let Some(end) = closing(next, q) {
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
        let text =
            "A=\"x\" # comment\nB=2\nC='y'  # c\nD=\"a # b\" # c\nE=\"1\n2\" # end\nF=u#frag\n";
        assert_eq!(
            parse_env(text).unwrap(),
            [
                ("A".into(), "x".into()),
                ("B".into(), "2".into()),
                ("C".into(), "y".into()),
                ("D".into(), "a # b".into()),
                ("E".into(), "1\n2".into()),
                ("F".into(), "u#frag".into()),
            ]
        );
        assert!(parse_env("NOEQUALS\n").is_err());
        assert!(parse_env("=x\n").is_err());
        // A key is a variable name, as Coolify checks it.
        for bad in [
            "MY KEY=x",
            "1BAD=x",
            "A-B=x",
            "$A=x",
            "ÜNI=x",
            "\"Q\"=x",
            "A\u{1b}=x",
        ] {
            let error = parse_env(&format!("OK=1\n{bad}\n")).unwrap_err();
            assert!(
                error
                    .message()
                    .starts_with("Line 2 doesn't start with a variable name"),
                "{bad}: {}",
                error.message()
            );
            assert!(!error.message().contains('\u{1b}'), "{bad}");
        }
        assert!(parse_env("_a.b1=x\nexport lower=y\n").is_ok());
        // A quoted value of more lines keeps the spaces at the end of each
        // of its lines; one that ends in its line loses what follows it.
        assert_eq!(
            parse_env("A=\"first \n second \n\"   \nB='x '  # note\nC=plain  \n").unwrap(),
            [
                ("A".into(), "first \n second \n".into()),
                ("B".into(), "x ".into()),
                ("C".into(), "plain".into())
            ]
        );
        // A value in quotes keeps a new line at its start and at its end
        // (Coolify removes them later, from a value of one line only).
        assert_eq!(
            parse_env("A=\"\nfirst\nlast\n\"\nB='\n'\n").unwrap(),
            [
                ("A".into(), "\nfirst\nlast\n".into()),
                ("B".into(), "\n".into())
            ]
        );
        assert!(parse_env("A=\"open\n").is_err());
    }

    #[test]
    fn columns_match_openapi() {
        let spec: Value = crate::openapi();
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

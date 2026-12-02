//! The shared parts of the resource commands (servers, applications, …):
//! tables and detail views from API JSON, hidden secrets, results, and the
//! question before a delete. A resource module only names its paths,
//! columns, and fields.

use crate::{
    api::Client,
    error::{Error, Kind, Result},
    ui::{
        Face, Ui,
        prompt::{Field, Session},
        theme::{Tone, paint},
    },
};
use serde::Serialize;
use serde_json::{Map, Value};
use std::sync::Arc;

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

/// A kind of resource: what a `Target` names, and what a shared
/// sub-command (env, storage, tag, task) works on.
#[derive(Clone, Copy)]
pub struct Owner {
    /// The API path of the resource kind: `applications`.
    pub path: &'static str,
    /// The command prefix, for messages: `app`.
    pub command: &'static str,
}

impl Owner {
    /// `/applications/{uuid}`
    pub fn base(&self, uuid: &str) -> String {
        format!("/{}/{uuid}", self.path)
    }
}

/// A resource by UUID or name, and where to find it. `connect` turns a
/// name into the UUID.
#[derive(clap::Args)]
pub struct Target {
    /// The UUID or the name, from `list`.
    #[arg(value_name = "UUID", value_parser = name_or_uuid)]
    pub uuid: String,
    #[command(flatten)]
    api: crate::ApiArgs,
}

impl Target {
    /// Connects to the instance, so that `uuid` works in request paths
    /// also when it is a name (see `resolve`).
    pub fn connect(&mut self, kind: &Owner) -> Result<(Client, String)> {
        let (client, label) = crate::client(&self.api)?;
        let client = resolve(client, &label, *kind, &mut self.uuid)?;
        Ok((client, label))
    }
}

/// Makes `input`, the UUID or the name of a resource of `kind`, work in
/// request paths. A UUID in the current format goes in as it is. A name
/// with characters that a UUID can't have becomes the UUID now. Other
/// input goes into paths as it is: older UUIDs and names can look the
/// same, so only when Coolify doesn't find it does the client look for a
/// resource with that name, and send the request again.
pub fn resolve(client: Client, label: &str, kind: Owner, input: &mut String) -> Result<Client> {
    if is_uuid(input) {
        return Ok(client);
    }
    if uuid(input).is_err() {
        *input = find(&client, label, kind, input)?;
        return Ok(client);
    }
    let (label, name) = (label.to_owned(), input.clone());
    let prefix = format!("/{}/", kind.path);
    Ok(client.alias(prefix, input.clone(), move |client| {
        find(client, &label, kind, &name)
    }))
}

/// A resource that has no name, such as a deployment: by UUID only.
#[derive(clap::Args)]
pub struct ById {
    /// The UUID, from `list`.
    #[arg(value_parser = uuid)]
    pub uuid: String,
    #[command(flatten)]
    pub api: crate::ApiArgs,
}

/// True for a UUID as Coolify makes it now: 24 lowercase letters and
/// digits. Such input is never looked up as a name.
fn is_uuid(input: &str) -> bool {
    input.len() == 24
        && input
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
}

/// The UUID of the resource of `kind` with the UUID or the name `input`.
fn find(client: &Client, label: &str, kind: Owner, input: &str) -> Result<String> {
    let items: Value = client.get(&format!("/{}", kind.path))?;
    let items = items.as_array().ok_or_else(|| unreadable(label))?;
    if items.iter().any(|item| item["uuid"] == input) {
        return Ok(input.to_owned());
    }
    let found: Vec<&Value> = items.iter().filter(|item| item["name"] == input).collect();
    match found.as_slice() {
        // The UUID goes into request paths, so it must look like one.
        [one] => one["uuid"]
            .as_str()
            .and_then(|found| uuid(found).ok())
            .ok_or_else(|| unreadable(label)),
        [] => Err(Error::not_found(format!(
            "{label} has no {} with the UUID or name {}.",
            kind.command,
            safe(input)
        ))
        .hint(format!("See them with: coolify {} list", kind.command))),
        _ => Err(Error::config(format!(
            "More than one {} is called {}: {}.",
            kind.command,
            safe(input),
            places(client, &found)
        ))
        .hint("Give the UUID instead.")),
    }
}

/// The UUIDs of `resources`, each with its project and environment when
/// the token can read them: `a1b2 (shop / production), c3d4`.
pub fn places(client: &Client, resources: &[&Value]) -> String {
    let names = if resources.iter().any(|r| r["environment_id"].is_u64()) {
        environments(client)
    } else {
        std::collections::HashMap::new()
    };
    resources
        .iter()
        .map(|r| {
            let uuid = safe(r["uuid"].as_str().unwrap_or("?"));
            match r["environment_id"].as_u64().and_then(|id| names.get(&id)) {
                Some(place) => format!("{uuid} ({place})"),
                None => uuid,
            }
        })
        .collect::<Vec<_>>()
        .join(", ")
}

/// `project / environment` for each environment ID. Leaves out what the
/// token can't read.
fn environments(client: &Client) -> std::collections::HashMap<u64, String> {
    let mut names = std::collections::HashMap::new();
    let projects: Value = client.get("/projects").unwrap_or_default();
    for project in projects.as_array().into_iter().flatten() {
        let (Some(uuid), Some(project)) = (project["uuid"].as_str(), project["name"].as_str())
        else {
            continue;
        };
        if uuid.is_empty() || !uuid.chars().all(|c| c.is_ascii_alphanumeric()) {
            continue;
        }
        let list: Value = client
            .get(&format!("/projects/{uuid}/environments"))
            .unwrap_or_default();
        for environment in list.as_array().into_iter().flatten() {
            if let (Some(id), Some(name)) =
                (environment["id"].as_u64(), environment["name"].as_str())
            {
                names.insert(id, format!("{} / {}", safe(project), safe(name)));
            }
        }
    }
    names
}

/// The singular and plural name of a resource, for messages.
pub struct Noun(pub &'static str, pub &'static str);

/// Checks a UUID or a name. `Target::connect` turns a name into a UUID
/// before it goes into a request path.
pub fn name_or_uuid(input: &str) -> std::result::Result<String, String> {
    let input = input.trim();
    if input.is_empty() || input.chars().any(char::is_control) {
        return Err("give a UUID or a name".into());
    }
    Ok(input.to_owned())
}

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

/// A full commit SHA: 40 hex characters, or 64 for SHA-256 repositories.
pub fn sha(input: &str) -> std::result::Result<String, String> {
    if matches!(input.len(), 40 | 64) && input.chars().all(|c| c.is_ascii_hexdigit()) {
        Ok(input.to_ascii_lowercase())
    } else {
        Err("give the full SHA of the commit: 40 hex characters (64 for SHA-256)".to_owned())
    }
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
fn is_secret(input: &str) -> bool {
    // `apiKey`, `api-key`, and `API_KEY` all become `api_key`.
    let mut key = String::with_capacity(input.len() + 4);
    let mut previous = ' ';
    for c in input.chars() {
        if c.is_ascii_uppercase() && (previous.is_ascii_lowercase() || previous.is_ascii_digit()) {
            key.push('_');
        }
        key.push(if c == '-' {
            '_'
        } else {
            c.to_ascii_lowercase()
        });
        previous = c;
    }
    if key.ends_with("_uuid") || key.ends_with("_id") || key.ends_with("_ids") {
        return false;
    }
    key.contains("password")
        || key.contains("secret")
        || key == "token"
        || key.ends_with("_token")
        || key.ends_with("api_key")
        || key.ends_with("license_key")
        || key.ends_with("_db_url")
        || key.ends_with("webhook_url")
        || key.ends_with("_user_key")
        || key == "private_key"
        || key.contains("passphrase")
        || key == "authorization"
}

/// Hides the secrets of environment variables unless the user asked for
/// them: the `value` and `real_value` of each variable, and every secret
/// key.
pub fn hide_variables(ui: Ui, value: &mut Value) {
    if ui.sensitive() {
        return;
    }
    redact(value);
    let hide = |item: &mut Value| {
        for key in ["value", "real_value"] {
            if item[key].is_string() {
                item[key] = Value::String(HIDDEN.to_owned());
            }
        }
    };
    match value {
        Value::Array(items) => items.iter_mut().for_each(hide),
        Value::Object(_) => hide(value),
        _ => {}
    }
}

/// Replaces the value of every secret key, at any depth, and the `value`
/// and `real_value` of every variable (an object with a `key`). Returns
/// true if it changed something.
pub fn redact(value: &mut Value) -> bool {
    match value {
        Value::Object(map) => {
            let variable = map.get("key").is_some_and(Value::is_string);
            let mut changed = false;
            for (key, child) in map.iter_mut() {
                let secret =
                    is_secret(key) || (variable && matches!(key.as_str(), "value" | "real_value"));
                if !secret {
                    changed |= redact(child);
                } else if !matches!(child, Value::Null | Value::Bool(_))
                    && child.as_str() != Some(HIDDEN)
                {
                    *child = Value::String(HIDDEN.to_owned());
                    changed = true;
                }
            }
            changed
        }
        Value::Array(items) => {
            // Every item, also after the first change.
            let mut changed = false;
            for item in items {
                changed |= redact(item);
            }
            changed
        }
        _ => false,
    }
}

fn lookup<'a>(value: &'a Value, key: &str) -> &'a Value {
    key.split('.').fold(value, |value, part| &value[part])
}

pub use crate::ui::safe;

/// One table cell. Text is made `safe`; an object shows its name when it
/// has one (a resource that uses something), else its JSON.
pub fn cell(value: &Value) -> String {
    match value {
        Value::Null => String::new(),
        Value::String(text) => safe(text),
        Value::Array(items) => items.iter().map(cell).collect::<Vec<_>>().join(", "),
        Value::Object(map) => match map.get("name").and_then(Value::as_str) {
            Some(name) => safe(name),
            None => safe(&value.to_string()),
        },
        other => other.to_string(),
    }
}

/// The error for an answer of the wrong shape.
pub fn unreadable(label: &str) -> Error {
    Error::api(format!("{label} sent an answer this CLI can't read."))
}

/// Asks the API for `path` with an animation at a terminal, and hides
/// secrets unless the user asked for them.
pub fn fetch(client: Client, ui: Ui, message: &str, path: String) -> Result<Value> {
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
    noun: &Noun,
    path: &str,
    columns: &[Column],
) -> Result<()> {
    let message = format!("Looking up {} on {label}…", noun.1);
    let value = fetch(client, ui, &message, path.to_owned())?;
    let items = value.as_array().ok_or_else(|| unreadable(label))?;
    if ui.json() {
        outln!("{value}");
        return Ok(());
    }
    table(ui, label, noun, items, columns);
    Ok(())
}

/// Prints `items` as a table, after a count at a terminal.
pub fn table(ui: Ui, label: &str, noun: &Noun, items: &[Value], columns: &[Column]) {
    if ui.rich() {
        match items.len() {
            0 => {
                ui.say(Face::Idle, &format!("No {} on {label} yet.", noun.1));
                return;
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
}

/// Shows one resource as a list of fields.
pub fn show(
    client: Client,
    label: &str,
    ui: Ui,
    noun: &Noun,
    path: &str,
    fields: &[Column],
) -> Result<()> {
    let message = format!("Looking up the {} on {label}…", noun.0);
    let value = fetch(client, ui, &message, path.to_owned())?;
    show_fields(&value, label, ui, noun, fields)
}

pub fn show_fields(
    value: &Value,
    label: &str,
    ui: Ui,
    noun: &Noun,
    fields: &[Column],
) -> Result<()> {
    if !value.is_object() {
        return Err(unreadable(label));
    }
    if ui.json() {
        outln!("{value}");
        return Ok(());
    }
    if ui.rich() {
        let name = cell(&value["name"]);
        ui.say(Face::Happy, if name.is_empty() { noun.0 } else { &name });
    }
    // A field that Coolify did not send has no row: it is hidden for this
    // token (commands and URLs need read:sensitive), or this Coolify
    // version does not have it. An empty row would say that it is empty.
    let rows: Vec<Vec<String>> = fields
        .iter()
        .filter_map(|f| Some(vec![f.header.to_owned(), cell(sent(value, f.key)?)]))
        .collect();
    ui.table(&["FIELD", "VALUE"], &rows);
    Ok(())
}

/// The field at a dotted `key`, or `None` when an object of the answer
/// does not have it. A field below a null is null.
fn sent<'a>(mut value: &'a Value, key: &str) -> Option<&'a Value> {
    for part in key.split('.') {
        match value {
            Value::Object(map) => value = map.get(part)?,
            _ => return Some(&Value::Null),
        }
    }
    Some(value)
}

/// Standard base64 with padding.
pub fn base64(bytes: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let n = chunk
            .iter()
            .enumerate()
            .fold(0u32, |n, (i, b)| n | u32::from(*b) << (16 - 8 * i));
        for i in 0..4 {
            if i <= chunk.len() {
                out.push(char::from(TABLE[(n >> (18 - 6 * i) & 63) as usize]));
            } else {
                out.push('=');
            }
        }
    }
    out
}

/// Percent-encodes a query value.
/// What a delete leaves on the server: the flags of `app delete`, which
/// `service delete` and `database delete` take beside their v1 forms
/// (`--delete-volumes=false`).
#[derive(clap::Args)]
#[allow(clippy::struct_excessive_bools)] // Separate flags of one command.
pub struct Leave {
    /// Keep the volumes.
    #[arg(long, conflicts_with = "delete_volumes")]
    keep_volumes: bool,
    /// Keep the configuration files on the server.
    #[arg(long, conflicts_with = "delete_configurations")]
    keep_configurations: bool,
    /// Keep the Docker networks.
    #[arg(long, conflicts_with = "delete_connected_networks")]
    keep_networks: bool,
    /// Don't run a Docker cleanup afterwards.
    #[arg(long, conflicts_with = "docker_cleanup")]
    no_docker_cleanup: bool,
}

impl Leave {
    /// The query of a delete from its four options (configurations,
    /// volumes, cleanup, networks) and `delete_backups`, and whether the
    /// volumes are deleted. A keep flag sets its option to false.
    pub fn query(&self, options: [Option<bool>; 4], delete_backups: bool) -> (String, bool) {
        let keep = [
            self.keep_configurations,
            self.keep_volumes,
            self.no_docker_cleanup,
            self.keep_networks,
        ];
        let keys = [
            "delete_configurations",
            "delete_volumes",
            "docker_cleanup",
            "delete_connected_networks",
        ];
        let mut parts = Vec::new();
        let mut volumes = true;
        for i in 0..4 {
            let value = if keep[i] { Some(false) } else { options[i] };
            if let Some(value) = value {
                parts.push(format!("{}={value}", keys[i]));
            }
            if keys[i] == "delete_volumes" {
                volumes = value != Some(false);
            }
        }
        if delete_backups {
            parts.push("delete_backups=true".to_owned());
        }
        let query = if parts.is_empty() {
            String::new()
        } else {
            format!("?{}", parts.join("&"))
        };
        (query, volumes)
    }
}

/// A value parser for a name or key that can't be empty.
pub fn text(input: &str) -> std::result::Result<String, String> {
    if input.trim().is_empty() {
        return Err("give a value; it can't be empty".into());
    }
    Ok(input.to_owned())
}

/// One part of an API path: percent-encoded, and never empty, `.`, or
/// `..`, which a proxy could resolve to another resource (`/dns/..` to the
/// application itself).
pub fn segment(value: &str) -> Result<String> {
    if matches!(value, "" | "." | "..") {
        return Err(Error::config(format!(
            "\"{value}\" isn't a valid name here."
        )));
    }
    Ok(encode(value))
}

/// Percent-encodes a value for a query or one part of a path.
pub fn encode(value: &str) -> String {
    value
        .bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                (b as char).to_string()
            }
            _ => format!("%{b:02X}"),
        })
        .collect()
}

/// Prints `items` as a table, without a count line.
pub fn table_only(ui: Ui, items: &[Value], columns: &[Column]) {
    let header: Vec<&str> = columns.iter().map(|c| c.header).collect();
    let rows: Vec<Vec<String>> = items
        .iter()
        .map(|item| columns.iter().map(|c| cell(lookup(item, c.key))).collect())
        .collect();
    ui.table(&header, &rows);
}

/// Prints `items` as a table with columns from the data, for answers that
/// the API doesn't describe: the keys with plain values in the first item,
/// `uuid`, `id`, `slug`, and `name` first, at most seven.
pub fn auto_table(ui: Ui, label: &str, noun: &Noun, items: &[Value]) {
    let mut keys: Vec<&String> = items
        .first()
        .and_then(Value::as_object)
        .map(|first| {
            first
                .iter()
                .filter(|(_, v)| !v.is_object() && !v.is_array())
                .map(|(k, _)| k)
                .collect()
        })
        .unwrap_or_default();
    keys.sort_by_key(|k| match k.as_str() {
        "uuid" => 0,
        "id" => 1,
        "slug" => 2,
        "name" => 3,
        _ => 4,
    });
    keys.truncate(7);
    let header: Vec<String> = keys
        .iter()
        .map(|k| safe(k).replace('_', " ").to_uppercase())
        .collect();
    let header: Vec<&str> = header.iter().map(String::as_str).collect();
    if ui.rich() {
        let count = items.len();
        let name = if count == 1 { noun.0 } else { noun.1 };
        ui.say(Face::Happy, &format!("{count} {name} on {label}."));
    }
    let rows: Vec<Vec<String>> = items
        .iter()
        .map(|item| keys.iter().map(|k| cell(&item[k.as_str()])).collect())
        .collect();
    ui.table(&header, &rows);
}

/// Shows every field of a settings object, for endpoints whose fields are
/// the settings themselves.
pub fn show_all(client: Client, label: &str, ui: Ui, title: &str, path: &str) -> Result<()> {
    let message = format!("Looking up the {title} on {label}…");
    let value = fetch(client, ui, &message, path.to_owned())?;
    let object = value.as_object().ok_or_else(|| unreadable(label))?;
    if ui.json() {
        outln!("{value}");
        return Ok(());
    }
    if ui.rich() {
        let mut title = title.to_owned();
        title[..1].make_ascii_uppercase();
        ui.say(Face::Happy, &format!("{title} on {label}."));
    }
    let rows: Vec<Vec<String>> = object
        .iter()
        .map(|(key, value)| vec![safe(key), cell(value)])
        .collect();
    ui.table(&["FIELD", "VALUE"], &rows);
    Ok(())
}

/// A JSON object from a flag: the JSON text, or `-` to read it from stdin
/// (so secrets in it stay out of shell history).
pub fn json_object(input: &str) -> Result<Map<String, Value>> {
    let text = if input == "-" {
        read_text("-", 1 << 20)?
    } else {
        input.to_owned()
    };
    match serde_json::from_str::<Value>(&text) {
        Ok(Value::Object(map)) if !map.is_empty() => Ok(map),
        _ => Err(
            Error::config("--json needs a JSON object with the fields to change.")
                .hint(r#"For example: --json '{"is_metrics_enabled": true}'"#),
        ),
    }
}

/// A value from a flag, or from stdin for `-` (without the new line at
/// its end).
pub fn value_or_stdin(input: &str) -> Result<String> {
    if input != "-" {
        return Ok(input.to_owned());
    }
    let text = read_text("-", 1 << 20)?;
    // A trailing new line from `echo` (or `\r\n` on Windows) is not part of
    // the value.
    let value = text
        .strip_suffix("\r\n")
        .or_else(|| text.strip_suffix('\n'))
        .unwrap_or(&text);
    Ok(value.to_owned())
}

/// Reads a file, or stdin for `-`, at most `limit` bytes. Longer input is
/// an error, so content is never cut short without a word.
pub fn read_bytes(path: &str, limit: u64) -> Result<Vec<u8>> {
    use std::io::Read;
    let name = if path == "-" { "Stdin" } else { path };
    let mut bytes = Vec::new();
    let read = if path == "-" {
        std::io::stdin().take(limit + 1).read_to_end(&mut bytes)
    } else {
        std::fs::File::open(path).and_then(|f| f.take(limit + 1).read_to_end(&mut bytes))
    };
    read.map_err(|e| {
        Error::config(format!("Couldn't read {}.", name.to_lowercase())).cause(e.to_string())
    })?;
    if bytes.len() as u64 > limit {
        return Err(Error::config(format!(
            "{name} has more than {} KB, the most this CLI reads.",
            limit / 1024
        )));
    }
    Ok(bytes)
}

/// Like `read_bytes`, for text.
pub fn read_text(path: &str, limit: u64) -> Result<String> {
    String::from_utf8(read_bytes(path, limit)?).map_err(|_| {
        let name = if path == "-" { "stdin" } else { path };
        Error::config(format!("Couldn't read {name}: it isn't UTF-8 text."))
    })
}

/// The content of a file, a file path, or `-` for stdin: a path that
/// exists is read, anything else is taken as the content itself.
pub fn file_or_text(input: &str) -> Result<String> {
    if input == "-" {
        return value_or_stdin(input);
    }
    // Key text is never a path: opening it could fail with an error that
    // quotes it.
    if input.contains('\n') || input.trim_start().starts_with("-----BEGIN") {
        return Ok(input.to_owned());
    }
    if std::fs::metadata(input).is_ok_and(|m| m.is_file()) {
        return read_text(input, 1 << 20);
    }
    Ok(input.to_owned())
}

/// A secret such as a password: from stdin when `stdin` is set, else asked
/// for hidden at a terminal. Without either, the command needs `flag`.
pub fn secret(ui: Ui, stdin: bool, command: &str, flag: &str, question: &str) -> Result<String> {
    if stdin {
        let text = read_text("-", 64 * 1024)?.trim().to_owned();
        if text.is_empty() {
            return Err(Error::config("Stdin was empty."));
        }
        return Ok(text);
    }
    if !ui.can_prompt() {
        crate::missing(command, flag);
    }
    let mut session = Session::start(ui)?;
    session.ask(&Field {
        label: "secret",
        question: question.to_owned(),
        link: None,
        placeholder: None,
        initial: None,
        mask: true,
        checking: None,
        check: Arc::new(|input: String| {
            if input.is_empty() {
                Err(Error::config("Type it first, or press Esc to stop.").into())
            } else {
                Ok(input)
            }
        }),
        reaction: None,
    })
}

/// Sends a change and reports it: the API's answer for `--format json`,
/// else `message`.
pub fn change(
    client: Client,
    label: &str,
    ui: Ui,
    request: (ureq::http::Method, String, Option<Value>),
    message: &str,
) -> Result<Value> {
    let value = send(client, label, ui, request)?;
    report(ui, &value, message);
    Ok(value)
}

/// `change` for a command that has no client yet: it makes the client of
/// `api`, sends the request with a JSON object as its body, and reports it.
pub fn change_at(
    api: &crate::ApiArgs,
    ui: Ui,
    request: (ureq::http::Method, String, Option<Map<String, Value>>),
    message: &str,
) -> Result<Value> {
    let (method, path, body) = request;
    let (client, label) = crate::client(api)?;
    let request = (method, path, body.map(Value::Object));
    change(client, &label, ui, request, message)
}

/// Sends a change and returns the API's answer (`{}` when it is empty),
/// without printing it.
pub fn send(
    client: Client,
    label: &str,
    ui: Ui,
    request: (ureq::http::Method, String, Option<Value>),
) -> Result<Value> {
    let (method, path, body) = request;
    let body = body.map(|b| serde_json::to_vec(&b).expect("bodies serialize to JSON"));
    let answer = ui
        .check(&format!("Sending the change to {label}…"), move || {
            client.send(method, &path, body)
        })
        .map_err(|e| {
            // The request may be at the server already.
            if e.kind() == Kind::Cancelled {
                Error::cancelled("Stopped. The change may still go through.")
            } else {
                e
            }
        })?;
    let mut value: Value = if answer.is_empty() {
        Value::Object(Map::new())
    } else {
        serde_json::from_slice(&answer).map_err(|_| unreadable(label))?
    };
    if !ui.sensitive() {
        redact(&mut value);
    }
    Ok(value)
}

/// Reports a change: the API's answer for `--format json`, else `message`.
pub fn report(ui: Ui, value: &Value, message: &str) {
    if ui.json() {
        outln!("{value}");
    } else if ui.rich() {
        ui.say(Face::Happy, message);
    } else {
        crate::ui::line(message);
    }
}

/// The error of a `migrate` request. Coolify has the migrate endpoints
/// only in development mode; elsewhere they answer a bare 404, which reads
/// like a wrong UUID.
pub fn migrate_error(error: Error) -> Error {
    if error.kind() == Kind::NotFound && error.message().ends_with("(404).") {
        Error::not_found("This Coolify doesn't have migrate.")
            .hint("Coolify turns migrate on only in development mode. Use move or clone.")
    } else {
        error
    }
}

/// Prints the UUID of something new: a note for people, the bare UUID on
/// its own line for scripts. JSON output has it in the answer already.
pub fn print_uuid(ui: Ui, uuid: &Value, what: &str) {
    if ui.json() {
        return;
    }
    if let Some(uuid) = uuid.as_str() {
        if ui.rich() {
            ui.note(&format!("{what} is {uuid}."));
        } else {
            crate::ui::line(uuid);
        }
    }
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
                "external_db_url": "postgres://u:p@host/db",
                "discord_webhook_url": "https://discord.com/api/webhooks/1/x",
                "pushover_user_key": "u",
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
            "external_db_url",
            "discord_webhook_url",
            "pushover_user_key",
        ] {
            assert_eq!(s[key], "********", "{key}");
        }
        assert_eq!(s["is_secret_enabled"], true);
        assert_eq!(s["secret_manager_uuid"], "m1");
        assert_eq!(s["token"], json!(null));
        assert_eq!(value[0]["private_key_uuid"], "k1");

        let mut value = json!({"apiKey": "a", "privateKey": "k", "x-api-key": "x",
            "API_KEY": "b", "sshPassphrase": "p", "Authorization": "t", "clientId": "c",
            "keyName": "n"});
        redact(&mut value);
        for key in [
            "apiKey",
            "privateKey",
            "x-api-key",
            "API_KEY",
            "sshPassphrase",
            "Authorization",
        ] {
            assert_eq!(value[key], "********", "{key}");
        }
        assert_eq!(value["clientId"], "c");
        assert_eq!(value["keyName"], "n");
    }

    #[test]
    fn cells_are_one_safe_line() {
        assert_eq!(cell(&json!("a\tb\x1b")), "a\\tb\\u{1b}");
        assert_eq!(
            cell(&json!("localhost's \"key\" C:\\x")),
            "localhost's \"key\" C:\\x"
        );
        assert_eq!(cell(&json!("a\u{202e}b")), "a\\u{202e}b");
        assert_eq!(
            cell(&json!([{"name": "db", "link": "x"}, {"id": 1}])),
            "db, {\"id\":1}"
        );
        assert_eq!(
            cell(&json!(["a.example", "b.example"])),
            "a.example, b.example"
        );
        assert_eq!(cell(&json!(null)), "");
        assert_eq!(cell(&json!(true)), "true");
    }

    #[test]
    fn path_parts_cannot_be_dot_segments() {
        for bad in ["", ".", ".."] {
            assert!(super::segment(bad).is_err(), "{bad:?}");
        }
        assert_eq!(super::segment("...").unwrap(), "...");
        assert_eq!(super::segment("a/../b").unwrap(), "a%2F..%2Fb");
        assert_eq!(super::segment("my env").unwrap(), "my%20env");
    }

    #[test]
    fn uuids_cannot_change_the_path() {
        assert_eq!(uuid(" og888os "), Ok("og888os".to_owned()));
        for bad in ["", "a/b", "../x", "a?b", "a b"] {
            assert!(uuid(bad).is_err(), "{bad}");
        }
    }
}

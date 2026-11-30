//! Moving a server to another Coolify instance, and its SSH host key.

use super::Target;
use crate::{
    api,
    context::normalize_url,
    error::{Error, Result},
    resource::{self, put},
    ui::Ui,
};
use clap::Subcommand;
use serde_json::{Map, Value};
use ureq::http::Method;

#[derive(Subcommand)]
pub enum Transfer {
    /// Show the transfer state of a server: an import here, or a move to
    /// another instance.
    Status(Target),
    /// Recovery step: stop managing a server here when the target instance
    /// already manages it but the move couldn't finish. It asks first.
    Complete {
        #[command(flatten)]
        target: Target,
        /// The export ID of the transfer.
        #[arg(long)]
        export_id: Option<String>,
        /// The address of the instance that manages the server now.
        #[arg(long)]
        target_url: Option<String>,
        /// Don't ask. Needed without a terminal.
        #[arg(long, short)]
        yes: bool,
    },
}

#[derive(Subcommand)]
pub enum HostKey {
    /// Forget the trusted SSH host key of a server, or trust a given key.
    /// Without a key, Coolify trusts the key that the server sends on the
    /// next connection.
    Reset {
        #[command(flatten)]
        target: Target,
        /// The host key to trust: a public key line from the server's
        /// host key file, or a `known_hosts` line.
        #[arg(long, conflicts_with = "key_file")]
        key: Option<String>,
        /// A file with the host key, or `-` for stdin.
        #[arg(long)]
        key_file: Option<String>,
    },
}

/// Moves a server to another Coolify instance in the background.
pub fn migrate(
    target: &Target,
    url: &str,
    token_stdin: bool,
    yes: bool,
    ui: Ui,
    json: bool,
) -> Result<()> {
    // The API needs https; checking it here fails before any question.
    let url = normalize_url(url, false)?;
    let host = api::host_of(&url);
    let (client, label) = crate::client(&target.api)?;
    let question = format!(
        "Move server {} from {label} to {host}? All its secrets go to {host}, and {label} stops managing it.",
        target.uuid
    );
    resource::confirm(ui, yes, "server migrate", &question)?;
    let token = resource::secret(
        ui,
        token_stdin,
        "server migrate",
        "--target-token-stdin",
        &format!("API token for {host}"),
    )?;
    let mut body = Map::new();
    put(&mut body, "target_url", Some(&url));
    put(&mut body, "target_token", Some(token));
    let path = format!("/servers/{}/migrate", target.uuid);
    let message = format!(
        "Started moving server {} to {host}. Follow it with coolify server transfer status {}.",
        target.uuid, target.uuid
    );
    resource::change(
        client,
        &label,
        ui,
        json,
        (Method::POST, path, Some(Value::Object(body))),
        &message,
    )?;
    Ok(())
}

pub fn transfer(command: Transfer, ui: Ui, json: bool) -> Result<()> {
    match command {
        Transfer::Status(target) => {
            let (client, label) = crate::client(&target.api)?;
            let path = format!("/servers/{}/transfer", target.uuid);
            resource::show_all(client, &label, ui, json, "transfer state", &path)
        }
        Transfer::Complete {
            target,
            export_id,
            target_url,
            yes,
        } => {
            let (client, label) = crate::client(&target.api)?;
            let question = format!(
                "Stop managing server {} on {label}? Do this only when the other instance already manages it.",
                target.uuid
            );
            resource::confirm(ui, yes, "server transfer complete", &question)?;
            let mut body = Map::new();
            put(&mut body, "export_id", export_id);
            put(&mut body, "target_instance_url", target_url);
            let path = format!("/servers/{}/transfer/complete", target.uuid);
            let message = format!("Server {} is marked as moved.", target.uuid);
            resource::change(
                client,
                &label,
                ui,
                json,
                (Method::POST, path, Some(Value::Object(body))),
                &message,
            )?;
            Ok(())
        }
    }
}

pub fn host_key(command: HostKey, ui: Ui, json: bool) -> Result<()> {
    let HostKey::Reset {
        target,
        key,
        key_file,
    } = command;
    let key = match (key, key_file) {
        (Some(key), _) => Some(key),
        (None, Some(file)) => Some(read_key(&file)?),
        (None, None) => None,
    };
    let (client, label) = crate::client(&target.api)?;
    let mut body = Map::new();
    put(&mut body, "ssh_host_key", key.as_deref().map(str::trim));
    let path = format!("/servers/{}/host-key/reset", target.uuid);
    let message = if key.is_some() {
        format!("Server {} now trusts the given host key.", target.uuid)
    } else {
        format!(
            "Server {} trusts the host key of its next connection.",
            target.uuid
        )
    };
    let answer = resource::change(
        client,
        &label,
        ui,
        json,
        (Method::POST, path, Some(Value::Object(body))),
        &message,
    )?;
    if !json && let Some(prints) = answer["ssh_host_key_fingerprints"].as_array() {
        for print in prints.iter().filter_map(Value::as_str) {
            ui.note(&print.escape_debug().to_string());
        }
    }
    Ok(())
}

fn read_key(path: &str) -> Result<String> {
    use std::io::Read;
    let mut text = String::new();
    let read = if path == "-" {
        std::io::stdin().take(64 * 1024).read_to_string(&mut text)
    } else {
        std::fs::File::open(path).and_then(|f| f.take(64 * 1024).read_to_string(&mut text))
    };
    read.map_err(|e| Error::config(format!("Couldn't read {path}.")).cause(e.to_string()))?;
    Ok(text)
}

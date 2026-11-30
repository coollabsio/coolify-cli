//! `coolify server registry`: Docker registry logins on servers, so
//! deployments can pull private images.

use super::Target;
use crate::{
    ApiArgs,
    error::{Error, Result},
    resource::{self, Column, Noun, col, put},
    ui::Ui,
};
use clap::Subcommand;
use serde_json::{Map, Value};
use ureq::http::Method;

const COLUMNS: &[Column] = &[
    col("REGISTRY", "registry"),
    col("LOGGED IN", "logged_in"),
    col("SOURCE", "source"),
    col("USERNAME", "username"),
    col("USED BY", "used_by"),
];

#[derive(Subcommand)]
pub enum Registry {
    /// List the registry logins of a server.
    List(Target),
    /// Log in to a Docker registry on one or more servers.
    #[command(after_help = "\
At a terminal it asks for the password, hidden. Elsewhere, pipe it in:
  printf '%s' \"$TOKEN\" | coolify server registry login UUID --registry ghcr.io -u me --password-stdin")]
    Login {
        /// The servers to log in on.
        #[arg(required = true, value_parser = resource::uuid)]
        servers: Vec<String>,
        /// The registry host, with a port if needed: ghcr.io,
        /// registry.example.com:5000, or docker.io for Docker Hub.
        #[arg(long, value_parser = registry)]
        registry: String,
        /// The registry user name.
        #[arg(long, short)]
        username: String,
        /// Read the password or access token from stdin.
        #[arg(long)]
        password_stdin: bool,
        #[command(flatten)]
        api: ApiArgs,
    },
    /// Check that the saved login of a server still works.
    Check {
        #[command(flatten)]
        target: Target,
        #[arg(value_parser = registry)]
        registry: String,
    },
    /// Log out from a registry on a server. It asks first; --yes skips the
    /// question.
    Logout {
        #[command(flatten)]
        target: Target,
        #[arg(value_parser = registry)]
        registry: String,
        /// Don't ask. Needed without a terminal.
        #[arg(long, short, alias = "force", short_alias = 'f')]
        yes: bool,
    },
}

/// Checks a registry host before it goes into a request path.
fn registry(input: &str) -> std::result::Result<String, String> {
    let input = input.trim();
    if input.is_empty()
        || !input
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | ':' | '_'))
    {
        return Err("give a registry host, for example ghcr.io".into());
    }
    Ok(input.to_owned())
}

pub fn run(command: Registry, ui: Ui, json: bool) -> Result<()> {
    match command {
        Registry::List(target) => {
            let (client, label) = crate::client(&target.api)?;
            let message = format!("Looking up the registry logins on {label}…");
            let path = format!("/servers/{}/registries", target.uuid);
            let value = resource::fetch(client, ui, &message, path)?;
            if json {
                outln!("{value}");
                return Ok(());
            }
            let items = value["registries"].as_array().ok_or_else(|| {
                Error::api(format!("{label} sent an answer this CLI can't read."))
            })?;
            if let Some(error) = value["error"].as_str() {
                ui.warn(&Error::api(format!(
                    "Coolify couldn't read all logins: {}",
                    error.escape_debug()
                )));
            }
            let noun = Noun("registry login", "registry logins");
            resource::table(ui, &label, &noun, items, COLUMNS);
            Ok(())
        }
        Registry::Login {
            servers,
            registry,
            username,
            password_stdin,
            api,
        } => {
            let password = resource::secret(
                ui,
                password_stdin,
                "server registry login",
                "--password-stdin",
                &format!("Password or access token for {registry}"),
            )?;
            let (client, label) = crate::client(&api)?;
            let mut body = Map::new();
            put(&mut body, "registry", Some(&registry));
            put(&mut body, "username", Some(&username));
            put(&mut body, "password", Some(&password));
            for server in servers {
                let message = format!("Logged in to {registry} on server {server}.");
                let path = format!("/servers/{server}/registries");
                let request = (Method::POST, path, Some(Value::Object(body.clone())));
                resource::change(client.clone(), &label, ui, json, request, &message)?;
            }
            Ok(())
        }
        Registry::Check { target, registry } => {
            let (client, label) = crate::client(&target.api)?;
            let path = format!("/servers/{}/registries/{registry}/check", target.uuid);
            let message = format!("The login to {registry} on server {} works.", target.uuid);
            resource::change(
                client,
                &label,
                ui,
                json,
                (Method::POST, path, None),
                &message,
            )?;
            Ok(())
        }
        Registry::Logout {
            target,
            registry,
            yes,
        } => {
            let question = format!("Log out from {registry} on server {}?", target.uuid);
            resource::confirm(ui, yes, "server registry logout", &question)?;
            let (client, label) = crate::client(&target.api)?;
            let path = format!("/servers/{}/registries/{registry}", target.uuid);
            let message = format!("Logged out from {registry} on server {}.", target.uuid);
            resource::change(
                client,
                &label,
                ui,
                json,
                (Method::DELETE, path, None),
                &message,
            )?;
            Ok(())
        }
    }
}

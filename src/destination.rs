//! `coolify destination`: the Docker networks on servers that resources
//! deploy into. `coolify server destinations` reaches the same commands
//! for one server.

use crate::{
    ApiArgs,
    error::Result,
    resource::{self, Column, Noun, col, put},
    ui::Ui,
};
use clap::{Args, Subcommand, ValueEnum};
use serde::Serialize;
use serde_json::{Map, Value};
use ureq::http::Method;

const NOUN: Noun = Noun("destination", "destinations");

const COLUMNS: &[Column] = &[
    col("UUID", "uuid"),
    col("NAME", "name"),
    col("NETWORK", "network"),
    col("TYPE", "type"),
    col("SERVER", "server_uuid"),
];

const FIELDS: &[Column] = &[
    col("UUID", "uuid"),
    col("Name", "name"),
    col("Network", "network"),
    col("Type", "type"),
    col("Server", "server_uuid"),
    col("Created", "created_at"),
];

#[derive(Clone, Copy, ValueEnum, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    /// A Docker network on one server.
    Standalone,
    /// A Docker Swarm network.
    Swarm,
}

#[derive(Subcommand)]
pub enum Command {
    /// List destinations.
    List {
        /// Only the destinations on this server.
        #[arg(long, value_parser = resource::uuid)]
        server: Option<String>,
        #[command(flatten)]
        api: ApiArgs,
    },
    /// Show a destination.
    Get {
        #[arg(value_parser = resource::uuid)]
        uuid: String,
        #[command(flatten)]
        api: ApiArgs,
    },
    /// Create a destination: a new Docker network on a server.
    Create {
        /// The server to create it on.
        #[arg(long, value_parser = resource::uuid)]
        server: String,
        #[command(flatten)]
        new: New,
    },
    /// Rename a destination. Its network can't change.
    Update {
        #[arg(value_parser = resource::uuid)]
        uuid: String,
        /// The new name.
        #[arg(long)]
        name: String,
        #[command(flatten)]
        api: ApiArgs,
    },
    /// Delete a destination that no resource uses. It asks first; --yes
    /// skips the question.
    #[command(alias = "remove")]
    Delete {
        #[arg(value_parser = resource::uuid)]
        uuid: String,
        /// Don't ask. Needed without a terminal.
        #[arg(long, short)]
        yes: bool,
        #[command(flatten)]
        api: ApiArgs,
    },
}

/// The values of a new destination.
#[derive(Args)]
pub struct New {
    /// The name of a new Docker network. Not bridge, host, none, or a
    /// network that exists.
    #[arg(long)]
    network: String,
    /// A name for the destination.
    #[arg(long)]
    name: Option<String>,
    /// The kind of network.
    #[arg(long = "type", value_enum)]
    kind: Option<Kind>,
    #[command(flatten)]
    api: ApiArgs,
}

/// `coolify server destinations`: the same commands for one server.
#[derive(Subcommand)]
pub enum ServerCommand {
    /// List the destinations on a server.
    List {
        #[arg(value_parser = resource::uuid)]
        server: String,
        #[command(flatten)]
        api: ApiArgs,
    },
    /// Create a destination on a server.
    Create {
        #[arg(value_parser = resource::uuid)]
        server: String,
        #[command(flatten)]
        new: New,
    },
}

pub fn run_server(command: ServerCommand, ui: Ui, json: bool) -> Result<()> {
    match command {
        ServerCommand::List { server, api } => run(
            Command::List {
                server: Some(server),
                api,
            },
            ui,
            json,
        ),
        ServerCommand::Create { server, new } => run(Command::Create { server, new }, ui, json),
    }
}

pub fn run(command: Command, ui: Ui, json: bool) -> Result<()> {
    match command {
        Command::List { server, api } => {
            let (client, label) = crate::client(&api)?;
            let path = server.map_or_else(
                || "/destinations".to_owned(),
                |server| format!("/servers/{server}/destinations"),
            );
            resource::list(client, &label, ui, json, &NOUN, &path, COLUMNS)
        }
        Command::Get { uuid, api } => {
            let (client, label) = crate::client(&api)?;
            resource::show(
                client,
                &label,
                ui,
                json,
                &NOUN,
                &format!("/destinations/{uuid}"),
                FIELDS,
            )
        }
        Command::Create { server, new } => {
            let (client, label) = crate::client(&new.api)?;
            let mut body = Map::new();
            put(&mut body, "network", Some(&new.network));
            put(&mut body, "name", new.name.as_ref());
            put(&mut body, "type", new.kind);
            let path = format!("/servers/{server}/destinations");
            let message = format!("Created destination {} on server {server}.", new.network);
            let answer = resource::change(
                client,
                &label,
                ui,
                json,
                (Method::POST, path, Some(Value::Object(body))),
                &message,
            )?;
            if !json && let Some(uuid) = answer["uuid"].as_str() {
                if ui.rich() {
                    ui.note(&format!("Its UUID is {uuid}."));
                } else {
                    outln!("{uuid}");
                }
            }
            Ok(())
        }
        Command::Update { uuid, name, api } => {
            let (client, label) = crate::client(&api)?;
            let mut body = Map::new();
            put(&mut body, "name", Some(&name));
            let request = (
                Method::PATCH,
                format!("/destinations/{uuid}"),
                Some(Value::Object(body)),
            );
            resource::change(
                client,
                &label,
                ui,
                json,
                request,
                &format!("Renamed destination {uuid}."),
            )?;
            Ok(())
        }
        Command::Delete { uuid, yes, api } => {
            let (client, label) = crate::client(&api)?;
            resource::confirm(
                ui,
                yes,
                "destination delete",
                &format!("Delete destination {uuid} on {label}?"),
            )?;
            let request = (Method::DELETE, format!("/destinations/{uuid}"), None);
            resource::change(
                client,
                &label,
                ui,
                json,
                request,
                &format!("Deleted destination {uuid}."),
            )?;
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{COLUMNS, FIELDS};
    use serde_json::Value;

    #[test]
    fn columns_match_openapi() {
        let spec: Value = serde_json::from_str(
            &std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/openapi/coolify.json"))
                .unwrap(),
        )
        .unwrap();
        let schema = &spec["paths"]["/destinations"]["get"]["responses"]["200"]["content"]["application/json"]
            ["schema"]["items"];
        let schema = match schema["$ref"].as_str() {
            Some(r) => {
                &spec["components"]["schemas"][r.trim_start_matches("#/components/schemas/")]
            }
            None => schema,
        };
        for c in COLUMNS.iter().chain(FIELDS) {
            assert!(
                !schema["properties"][c.key].is_null(),
                "destination has no {}",
                c.key
            );
        }
    }
}

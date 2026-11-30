//! `coolify resource` and `coolify teams`.

use crate::{
    ApiArgs,
    error::Result,
    resource::{self, Column, Noun, col, put},
    ui::Ui,
};
use clap::Subcommand;
use serde_json::{Map, Value};
use ureq::http::Method;

const RESOURCES: &[Column] = &[
    col("UUID", "uuid"),
    col("NAME", "name"),
    col("TYPE", "type"),
    col("STATUS", "status"),
];

const TEAMS: &[Column] = &[
    col("ID", "id"),
    col("NAME", "name"),
    col("DESCRIPTION", "description"),
    col("PERSONAL", "personal_team"),
];

const TEAM_FIELDS: &[Column] = &[
    col("ID", "id"),
    col("Name", "name"),
    col("Description", "description"),
    col("Personal", "personal_team"),
    col("Build server fallback", "is_build_server_fallback_enabled"),
    col("Scan images on new servers", "scan_images_on_new_servers"),
    col("Server limit", "custom_server_limit"),
];

const MEMBERS: &[Column] = &[col("ID", "id"), col("NAME", "name"), col("EMAIL", "email")];

#[derive(Subcommand)]
pub enum Resource {
    /// List every resource of the team: applications, services, and
    /// databases.
    List(ApiArgs),
}

#[derive(Subcommand)]
pub enum Teams {
    /// List the teams of the token's user.
    List(ApiArgs),
    /// Show a team.
    Get {
        id: u64,
        #[command(flatten)]
        api: ApiArgs,
    },
    /// Show the team of the token.
    Current(ApiArgs),
    /// The members of a team.
    #[command(subcommand, alias = "member")]
    Members(Members),
    /// Change the team of the token.
    #[command(group(clap::ArgGroup::new("change").required(true).multiple(true).args(["build_server_fallback", "scan_images_on_new_servers"])))]
    Update {
        /// Let deployments use the deployment server when no build server
        /// is usable.
        #[arg(long, num_args = 0..=1, default_missing_value = "true", require_equals = true, value_name = "BOOL")]
        build_server_fallback: Option<bool>,
        /// Scan images for vulnerabilities on new servers.
        #[arg(long, num_args = 0..=1, default_missing_value = "true", require_equals = true, value_name = "BOOL")]
        scan_images_on_new_servers: Option<bool>,
        #[command(flatten)]
        api: ApiArgs,
    },
}

#[derive(Subcommand)]
pub enum Members {
    /// List the members of a team: the token's team, or the given one.
    List {
        id: Option<u64>,
        #[command(flatten)]
        api: ApiArgs,
    },
}

pub fn resources(command: Resource, ui: Ui, json: bool) -> Result<()> {
    let Resource::List(api) = command;
    let (client, label) = crate::client(&api)?;
    resource::list(
        client,
        &label,
        ui,
        json,
        &Noun("resource", "resources"),
        "/resources",
        RESOURCES,
    )
}

pub fn teams(command: Teams, ui: Ui, json: bool) -> Result<()> {
    let team = Noun("team", "teams");
    match command {
        Teams::List(api) => {
            let (client, label) = crate::client(&api)?;
            resource::list(client, &label, ui, json, &team, "/teams", TEAMS)
        }
        Teams::Get { id, api } => {
            let (client, label) = crate::client(&api)?;
            resource::show(
                client,
                &label,
                ui,
                json,
                &team,
                &format!("/teams/{id}"),
                TEAM_FIELDS,
            )
        }
        Teams::Current(api) => {
            let (client, label) = crate::client(&api)?;
            resource::show(client, &label, ui, json, &team, "/team", TEAM_FIELDS)
        }
        Teams::Members(Members::List { id, api }) => {
            let (client, label) = crate::client(&api)?;
            let path = id.map_or_else(
                || "/team/members".to_owned(),
                |id| format!("/teams/{id}/members"),
            );
            resource::list(
                client,
                &label,
                ui,
                json,
                &Noun("member", "members"),
                &path,
                MEMBERS,
            )
        }
        Teams::Update {
            build_server_fallback,
            scan_images_on_new_servers,
            api,
        } => {
            let mut body = Map::new();
            put(
                &mut body,
                "is_build_server_fallback_enabled",
                build_server_fallback,
            );
            put(
                &mut body,
                "scan_images_on_new_servers",
                scan_images_on_new_servers,
            );
            let (client, label) = crate::client(&api)?;
            let request = (Method::PATCH, "/team".to_owned(), Some(Value::Object(body)));
            resource::change(client, &label, ui, json, request, "Updated the team.")?;
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{MEMBERS, RESOURCES, TEAM_FIELDS, TEAMS};
    use serde_json::Value;

    #[test]
    fn columns_match_openapi() {
        let spec: Value = serde_json::from_str(
            &std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/openapi/coolify.json"))
                .unwrap(),
        )
        .unwrap();
        let item = |path: &str| {
            let schema = &spec["paths"][path]["get"]["responses"]["200"]["content"]["application/json"]
                ["schema"]["items"];
            match schema["$ref"].as_str() {
                Some(r) => spec["components"]["schemas"]
                    [r.trim_start_matches("#/components/schemas/")]
                .clone(),
                None => schema.clone(),
            }
        };
        for (path, columns) in [
            ("/resources", RESOURCES),
            ("/teams", TEAMS),
            ("/teams", TEAM_FIELDS),
            ("/team/members", MEMBERS),
        ] {
            let schema = item(path);
            for c in columns {
                assert!(
                    !schema["properties"][c.key].is_null(),
                    "{path} has no {}",
                    c.key
                );
            }
        }
    }
}

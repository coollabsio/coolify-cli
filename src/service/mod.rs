//! `coolify service`: one-click services and Docker Compose services.

mod parts;

use crate::{
    ApiArgs,
    app::{flags::Extra, lines, logs, print_uuid},
    error::{Error, Result},
    resource::{self, Column, Noun, Owner, Target, col, put},
    ui::Ui,
};
use clap::{Args, Subcommand};
use serde_json::{Map, Value, json};
use ureq::http::Method;

const NOUN: Noun = Noun("service", "services");

const OWNER: Owner = Owner {
    path: "services",
    command: "service",
};

const COLUMNS: &[Column] = &[
    col("UUID", "uuid"),
    col("NAME", "name"),
    col("TYPE", "service_type"),
    col("DESCRIPTION", "description"),
];

const FIELDS: &[Column] = &[
    col("UUID", "uuid"),
    col("Name", "name"),
    col("Type", "service_type"),
    col("Description", "description"),
    col("Docker network", "connect_to_docker_network"),
    col("Created", "created_at"),
];

#[derive(Subcommand)]
pub enum Command {
    /// List services.
    List(ApiArgs),
    /// Show a service.
    Get(Target),
    /// Create a one-click service by type, or a service from a Docker
    /// Compose file.
    #[command(after_help = "\
The one-click types are listed at https://coolify.io/docs/services/all
(for example ghost, plausible, or gitea-with-postgresql).

Examples:
  coolify service create ghost --server-uuid S --project-uuid P --environment-name production
  coolify service create --docker-compose - --server-uuid S --project-uuid P --environment-name production < compose.yaml")]
    Create(Box<CreateArgs>),
    /// Change a service. Only the given values change.
    Update(Box<UpdateArgs>),
    #[command(flatten)]
    Lifecycle(Lifecycle),
    #[command(flatten)]
    Relocate(Relocate),
    /// The applications (containers) of a service.
    #[command(subcommand, aliases = ["app", "applications", "apps"])]
    Application(parts::Application),
    /// The databases of a service.
    #[command(subcommand, aliases = ["db", "databases"])]
    Database(parts::Database),
    /// The environment variables of a service.
    #[command(subcommand, aliases = ["envs", "environment"])]
    Env(crate::envs::Env),
    /// The storages (volumes and files) of a service, and their backups.
    #[command(subcommand, alias = "storages")]
    Storage(crate::storage::Storage),
    /// Back a volume up now (the same as `storage run-backup`).
    RunStorageBackup {
        #[command(flatten)]
        target: Target,
        #[arg(value_parser = resource::uuid)]
        storage: String,
    },
    /// The tags of a service.
    #[command(subcommand, alias = "tags")]
    Tag(crate::tags::Tag),
    /// The scheduled tasks of a service.
    #[command(subcommand, aliases = ["tasks", "scheduled-task", "scheduled-tasks"])]
    Task(crate::tasks::Task),
    /// The external secret manager of a service.
    #[command(subcommand, alias = "secret-managers")]
    SecretManager(crate::secrets::SecretManager),
}

#[derive(Subcommand)]
pub enum Lifecycle {
    /// Delete a service. It asks first; --yes skips the question.
    Delete {
        #[command(flatten)]
        target: Target,
        /// Delete the configuration files on the server. On by default.
        #[arg(long, num_args = 0..=1, default_missing_value = "true", require_equals = true, value_name = "BOOL")]
        delete_configurations: Option<bool>,
        /// Delete the volumes. On by default.
        #[arg(long, num_args = 0..=1, default_missing_value = "true", require_equals = true, value_name = "BOOL")]
        delete_volumes: Option<bool>,
        /// Run a Docker cleanup afterwards. On by default.
        #[arg(long, num_args = 0..=1, default_missing_value = "true", require_equals = true, value_name = "BOOL")]
        docker_cleanup: Option<bool>,
        /// Delete the Docker networks of the service. On by default.
        #[arg(long, num_args = 0..=1, default_missing_value = "true", require_equals = true, value_name = "BOOL")]
        delete_connected_networks: Option<bool>,
        /// Also delete the storage backups, on the server and on S3.
        #[arg(long)]
        delete_backups: bool,
        /// Don't ask. Needed without a terminal.
        #[arg(long, short, alias = "force", short_alias = 'f')]
        yes: bool,
    },
    /// Start a service.
    #[command(alias = "deploy")]
    Start(Target),
    /// Stop a service.
    Stop {
        #[command(flatten)]
        target: Target,
        /// Don't run a Docker cleanup afterwards.
        #[arg(long)]
        no_docker_cleanup: bool,
    },
    /// Restart a service.
    Restart {
        #[command(flatten)]
        target: Target,
        /// Pull the latest images first.
        #[arg(long)]
        latest: bool,
    },
    /// Show the logs of one container of a service.
    Logs {
        #[command(flatten)]
        target: Target,
        /// The container: a name from `service application list` or
        /// `service database list`.
        #[arg(long)]
        sub_service_name: String,
        /// How many lines from the end, or `all`.
        #[arg(long, short = 'n', default_value = "100", value_parser = lines, allow_hyphen_values = true)]
        lines: String,
        /// Keep showing new lines until Ctrl+C.
        #[arg(long, short)]
        follow: bool,
        /// Add a timestamp to each line.
        #[arg(long)]
        show_timestamps: bool,
    },
}

#[derive(Subcommand)]
pub enum Relocate {
    /// Move a service to another project or environment.
    Move {
        #[command(flatten)]
        target: Target,
        #[arg(long, value_parser = resource::uuid)]
        environment_uuid: String,
    },
    /// Move a service to another destination or server. It stops the
    /// service first, so it asks; --yes skips the question.
    Migrate {
        #[command(flatten)]
        target: Target,
        #[arg(long, value_parser = resource::uuid)]
        destination: String,
        /// Also copy the data of the volumes.
        #[arg(long)]
        migrate_volumes: bool,
        /// Don't ask. Needed without a terminal.
        #[arg(long, short)]
        yes: bool,
    },
    /// Copy a service to a destination.
    Clone {
        #[command(flatten)]
        target: Target,
        #[arg(long, value_parser = resource::uuid)]
        destination: String,
        #[arg(long)]
        name: Option<String>,
        /// Also copy the data of the volumes.
        #[arg(long)]
        clone_volumes: bool,
    },
}

#[derive(Args)]
#[command(group(clap::ArgGroup::new("what").required(true).args(["service_type", "docker_compose"])))]
#[command(group(clap::ArgGroup::new("environment").required(true).args(["environment_name", "environment_uuid"])))]
pub struct CreateArgs {
    /// The one-click service type, for example ghost.
    service_type: Option<String>,
    /// A Docker Compose file instead of a type: the content, or `-` for
    /// stdin.
    #[arg(long)]
    docker_compose: Option<String>,
    #[arg(long, value_parser = resource::uuid)]
    server_uuid: String,
    #[arg(long, value_parser = resource::uuid)]
    project_uuid: String,
    #[arg(long)]
    environment_name: Option<String>,
    #[arg(long, value_parser = resource::uuid)]
    environment_uuid: Option<String>,
    /// The destination, when the server has more than one.
    #[arg(long, value_parser = resource::uuid)]
    destination_uuid: Option<String>,
    #[arg(long)]
    name: Option<String>,
    #[arg(long)]
    description: Option<String>,
    /// Start it right away.
    #[arg(long)]
    instant_deploy: bool,
    #[command(flatten)]
    common: Common,
    /// A tag. Repeat it for more tags.
    #[arg(long)]
    tag: Vec<String>,
    /// Tags, comma-separated.
    #[arg(long, value_delimiter = ',')]
    tags: Vec<String>,
    #[command(flatten)]
    extra: Extra,
    #[command(flatten)]
    api: ApiArgs,
}

#[derive(Args)]
pub struct UpdateArgs {
    #[command(flatten)]
    target: Target,
    #[arg(long)]
    name: Option<String>,
    #[arg(long)]
    description: Option<String>,
    /// A new Docker Compose file: the content, or `-` for stdin.
    #[arg(long)]
    docker_compose: Option<String>,
    /// Deploy the change right away.
    #[arg(long)]
    instant_deploy: bool,
    /// Add the predefined `COOLIFY_*` variables to the environment.
    #[arg(long, num_args = 0..=1, default_missing_value = "true", require_equals = true, value_name = "BOOL")]
    include_coolify_default_variables: Option<bool>,
    #[command(flatten)]
    common: Common,
    #[command(flatten)]
    extra: Extra,
}

/// The fields that create and update share.
#[derive(Args)]
pub struct Common {
    /// The URLs of one container: `SERVICE=URL[,URL]`. Repeat it for more
    /// containers.
    #[arg(long, value_name = "SERVICE=URLS")]
    url: Vec<String>,
    /// Save the URLs even when another resource uses them.
    #[arg(long)]
    force_domain_override: bool,
    /// Connect the service to the predefined Docker network.
    #[arg(long, num_args = 0..=1, default_missing_value = "true", require_equals = true, value_name = "BOOL")]
    connect_to_docker_network: Option<bool>,
}

impl Common {
    fn put(&self, body: &mut Map<String, Value>) -> Result<()> {
        if !self.url.is_empty() {
            let urls = self
                .url
                .iter()
                .map(|value| {
                    let (name, url) = value
                        .split_once('=')
                        .filter(|(name, _)| !name.trim().is_empty())
                        .ok_or_else(|| {
                            Error::config(format!("--url {value} needs SERVICE=URL."))
                        })?;
                    Ok(json!({ "name": name.trim(), "url": url.trim() }))
                })
                .collect::<Result<Vec<_>>>()?;
            body.insert("urls".to_owned(), Value::Array(urls));
        }
        put(
            body,
            "force_domain_override",
            self.force_domain_override.then_some(true),
        );
        put(
            body,
            "connect_to_docker_network",
            self.connect_to_docker_network,
        );
        Ok(())
    }
}

/// A Docker Compose file, from stdin for `-`, base64-encoded as the API
/// wants it.
fn compose(input: &str) -> Result<String> {
    let text = if input == "-" {
        let mut text = String::new();
        std::io::Read::read_to_string(
            &mut std::io::Read::take(std::io::stdin(), 1 << 20),
            &mut text,
        )
        .map_err(|e| Error::config("Couldn't read stdin.").cause(e.to_string()))?;
        text
    } else {
        input.to_owned()
    };
    if text.trim().is_empty() {
        return Err(Error::config("The Docker Compose file is empty."));
    }
    Ok(base64(text.as_bytes()))
}

/// Standard base64 with padding.
fn base64(bytes: &[u8]) -> String {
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

fn send(
    target: &Target,
    ui: Ui,
    json: bool,
    request: (Method, &str, Option<Map<String, Value>>),
    message: &str,
) -> Result<Value> {
    let (method, suffix, body) = request;
    let (client, label) = crate::client(&target.api)?;
    let path = format!("/services/{}{suffix}", target.uuid);
    resource::change(
        client,
        &label,
        ui,
        json,
        (method, path, body.map(Value::Object)),
        message,
    )
}

pub fn run(command: Command, ui: Ui, json: bool) -> Result<()> {
    match command {
        Command::List(api) => {
            let (client, label) = crate::client(&api)?;
            resource::list(client, &label, ui, json, &NOUN, "/services", COLUMNS)
        }
        Command::Get(t) => {
            let (client, label) = crate::client(&t.api)?;
            resource::show(
                client,
                &label,
                ui,
                json,
                &NOUN,
                &format!("/services/{}", t.uuid),
                FIELDS,
            )
        }
        Command::Create(args) => create(&args, ui, json),
        Command::Update(args) => update(&args, ui, json),
        Command::Lifecycle(command) => lifecycle(command, ui, json),
        Command::Relocate(command) => relocate(command, ui, json),
        Command::Application(command) => parts::application(command, ui, json),
        Command::Database(command) => parts::database(command, ui, json),
        Command::Env(command) => crate::envs::run(&OWNER, command, ui, json),
        Command::Storage(command) => crate::storage::run(&OWNER, command, ui, json),
        Command::RunStorageBackup { target, storage } => {
            crate::storage::run_backup(&OWNER, &target, &storage, ui, json)
        }
        Command::Tag(command) => crate::tags::run(&OWNER, command, ui, json),
        Command::Task(command) => crate::tasks::run(&OWNER, command, ui, json),
        Command::SecretManager(command) => crate::secrets::run(&OWNER, command, ui, json),
    }
}

fn lifecycle(command: Lifecycle, ui: Ui, json: bool) -> Result<()> {
    match command {
        Lifecycle::Delete {
            target,
            delete_configurations,
            delete_volumes,
            docker_cleanup,
            delete_connected_networks,
            delete_backups,
            yes,
        } => {
            let mut question = format!("Delete service {}?", target.uuid);
            if delete_volumes != Some(false) {
                question.push_str(" Its volumes are deleted too.");
            }
            resource::confirm(ui, yes, "service delete", &question)?;
            let query: Vec<String> = [
                ("delete_configurations", delete_configurations),
                ("delete_volumes", delete_volumes),
                ("docker_cleanup", docker_cleanup),
                ("delete_connected_networks", delete_connected_networks),
                ("delete_backups", delete_backups.then_some(true)),
            ]
            .into_iter()
            .filter_map(|(key, value)| value.map(|v| format!("{key}={v}")))
            .collect();
            let suffix = if query.is_empty() {
                String::new()
            } else {
                format!("?{}", query.join("&"))
            };
            let message = format!("Deleted service {}.", target.uuid);
            send(&target, ui, json, (Method::DELETE, &suffix, None), &message)?;
            Ok(())
        }
        Lifecycle::Start(target) => {
            let message = format!("Starting service {}.", target.uuid);
            send(&target, ui, json, (Method::POST, "/start", None), &message)?;
            Ok(())
        }
        Lifecycle::Stop {
            target,
            no_docker_cleanup,
        } => {
            let suffix = if no_docker_cleanup {
                "/stop?docker_cleanup=false"
            } else {
                "/stop"
            };
            send(
                &target,
                ui,
                json,
                (Method::POST, suffix, None),
                &format!("Stopping service {}.", target.uuid),
            )?;
            Ok(())
        }
        Lifecycle::Restart { target, latest } => {
            let suffix = if latest {
                "/restart?latest=true"
            } else {
                "/restart"
            };
            send(
                &target,
                ui,
                json,
                (Method::POST, suffix, None),
                &format!("Restarting service {}.", target.uuid),
            )?;
            Ok(())
        }
        Lifecycle::Logs {
            target,
            sub_service_name,
            lines,
            follow,
            show_timestamps,
        } => {
            let (client, label) = crate::client(&target.api)?;
            let mut path = format!(
                "/services/{}/logs?sub_service_name={}&lines={lines}",
                target.uuid,
                resource::encode(&sub_service_name)
            );
            if show_timestamps {
                path.push_str("&show_timestamps=true");
            }
            logs(&client, &label, ui, json, &path, follow)
        }
    }
}

fn relocate(command: Relocate, ui: Ui, json: bool) -> Result<()> {
    match command {
        Relocate::Move {
            target,
            environment_uuid,
        } => {
            let mut body = Map::new();
            put(&mut body, "environment_uuid", Some(&environment_uuid));
            let message = format!(
                "Moved service {} to environment {environment_uuid}.",
                target.uuid
            );
            send(
                &target,
                ui,
                json,
                (Method::POST, "/move", Some(body)),
                &message,
            )?;
            Ok(())
        }
        Relocate::Migrate {
            target,
            destination,
            migrate_volumes,
            yes,
        } => {
            let question = format!(
                "Move service {} to destination {destination}? It stops first.",
                target.uuid
            );
            resource::confirm(ui, yes, "service migrate", &question)?;
            let mut body = Map::new();
            put(&mut body, "destination_uuid", Some(&destination));
            put(
                &mut body,
                "migrate_volumes",
                migrate_volumes.then_some(true),
            );
            let message = format!(
                "Started moving service {} to destination {destination}.",
                target.uuid
            );
            send(
                &target,
                ui,
                json,
                (Method::POST, "/migrate", Some(body)),
                &message,
            )?;
            Ok(())
        }
        Relocate::Clone {
            target,
            destination,
            name,
            clone_volumes,
        } => {
            let mut body = Map::new();
            put(&mut body, "destination_uuid", Some(&destination));
            put(&mut body, "name", name);
            put(&mut body, "clone_volumes", clone_volumes.then_some(true));
            let message = format!("Copied service {}.", target.uuid);
            let answer = send(
                &target,
                ui,
                json,
                (Method::POST, "/clone", Some(body)),
                &message,
            )?;
            print_uuid(ui, json, &answer["uuid"], "The copy");
            Ok(())
        }
    }
}

fn create(args: &CreateArgs, ui: Ui, json: bool) -> Result<()> {
    let mut body = Map::new();
    args.extra.put(&mut body)?;
    put(&mut body, "type", args.service_type.as_ref());
    if let Some(text) = &args.docker_compose {
        put(&mut body, "docker_compose_raw", Some(compose(text)?));
    }
    put(&mut body, "server_uuid", Some(&args.server_uuid));
    put(&mut body, "project_uuid", Some(&args.project_uuid));
    put(
        &mut body,
        "environment_name",
        args.environment_name.as_ref(),
    );
    put(
        &mut body,
        "environment_uuid",
        args.environment_uuid.as_ref(),
    );
    put(
        &mut body,
        "destination_uuid",
        args.destination_uuid.as_ref(),
    );
    put(&mut body, "name", args.name.as_ref());
    put(&mut body, "description", args.description.as_ref());
    put(
        &mut body,
        "instant_deploy",
        args.instant_deploy.then_some(true),
    );
    args.common.put(&mut body)?;
    let tags: Vec<&String> = args.tag.iter().chain(&args.tags).collect();
    put(&mut body, "tags", (!tags.is_empty()).then_some(tags));
    let (client, label) = crate::client(&args.api)?;
    let request = (
        Method::POST,
        "/services".to_owned(),
        Some(Value::Object(body)),
    );
    let answer = resource::change(client, &label, ui, json, request, "Created the service.")?;
    print_uuid(ui, json, &answer["uuid"], "Its UUID");
    Ok(())
}

fn update(args: &UpdateArgs, ui: Ui, json: bool) -> Result<()> {
    let mut body = Map::new();
    args.extra.put(&mut body)?;
    put(&mut body, "name", args.name.as_ref());
    put(&mut body, "description", args.description.as_ref());
    if let Some(text) = &args.docker_compose {
        put(&mut body, "docker_compose_raw", Some(compose(text)?));
    }
    put(
        &mut body,
        "instant_deploy",
        args.instant_deploy.then_some(true),
    );
    put(
        &mut body,
        "include_coolify_default_variables",
        args.include_coolify_default_variables,
    );
    args.common.put(&mut body)?;
    if body.is_empty() {
        crate::missing("service update", "a value to change");
    }
    let message = format!("Updated service {}.", args.target.uuid);
    send(
        &args.target,
        ui,
        json,
        (Method::PATCH, "", Some(body)),
        &message,
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{COLUMNS, FIELDS, base64};
    use serde_json::Value;

    #[test]
    fn base64_matches_the_standard() {
        assert_eq!(base64(b""), "");
        assert_eq!(base64(b"f"), "Zg==");
        assert_eq!(base64(b"fo"), "Zm8=");
        assert_eq!(base64(b"foo"), "Zm9v");
        assert_eq!(
            base64(b"services:\n  web: {}\n"),
            "c2VydmljZXM6CiAgd2ViOiB7fQo="
        );
    }

    #[test]
    fn columns_match_openapi() {
        let spec: Value = serde_json::from_str(
            &std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/openapi/coolify.json"))
                .unwrap(),
        )
        .unwrap();
        let service = &spec["components"]["schemas"]["Service"]["properties"];
        for c in COLUMNS.iter().chain(FIELDS) {
            assert!(!service[c.key].is_null(), "Service has no {}", c.key);
        }
    }
}

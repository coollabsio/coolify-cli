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

const ACTIVITY: Noun = Noun("activity", "activities");

const ACTIVITY_FIELDS: &[Column] = &[
    col("ID", "id"),
    col("Status", "status"),
    col("Exit code", "exit_code"),
    col("Created", "created_at"),
    col("Finished", "finished_at"),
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
    /// Requests to the service from the proxy access log, from Sentinel: the
    /// top paths and the top values of each dimension (country, browser,
    /// status). --format json gives the whole answer with its time series.
    Traffic {
        #[command(flatten)]
        target: Target,
        /// The time range.
        #[arg(long, value_enum, default_value = "24h")]
        range: crate::metrics::Range,
    },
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
    Relocate(crate::relocate::Relocate),
    /// The applications (containers) of a service.
    #[command(subcommand, aliases = ["app", "applications", "apps"])]
    Application(parts::Application),
    /// The databases of a service.
    #[command(subcommand, aliases = ["db", "dbs", "databases"])]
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
        /// The volume, from `storage list`.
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
        #[command(flatten)]
        keep: resource::Leave,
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
    /// Show the status and output of a start or restart (Coolify v4.8).
    /// The output shows only to team admins, with a read:sensitive token.
    /// Exits with 1 when it failed.
    Activity {
        #[command(flatten)]
        target: Target,
        /// The activity ID that `service start` and `restart` print.
        #[arg(value_name = "ID")]
        activity: u64,
        /// Wait until it ends.
        #[arg(long)]
        wait: bool,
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
        #[arg(long, short = 'n', alias = "tail", default_value = "100", value_parser = lines, allow_hyphen_values = true)]
        lines: String,
        /// Keep showing new lines until Ctrl+C.
        #[arg(long, short)]
        follow: bool,
        /// Add a timestamp to each line.
        #[arg(long)]
        show_timestamps: bool,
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
    /// The server to deploy to.
    #[arg(long, value_parser = resource::uuid)]
    server_uuid: String,
    /// The project.
    #[arg(long, value_parser = resource::uuid)]
    project_uuid: String,
    /// The environment, by name.
    #[arg(long)]
    environment_name: Option<String>,
    /// The environment, by UUID.
    #[arg(long, value_parser = resource::uuid)]
    environment_uuid: Option<String>,
    /// The destination, when the server has more than one.
    #[arg(long, value_parser = resource::uuid)]
    destination_uuid: Option<String>,
    /// The name of the service.
    #[arg(long)]
    name: Option<String>,
    /// The description.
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
    /// The new name.
    #[arg(long)]
    name: Option<String>,
    /// The new description.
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
        crate::resource::read_text("-", 1 << 20)?
    } else {
        input.to_owned()
    };
    if text.trim().is_empty() {
        return Err(Error::config("The Docker Compose file is empty."));
    }
    Ok(resource::base64(text.as_bytes()))
}

fn send(
    target: &mut Target,
    ui: Ui,
    request: (Method, &str, Option<Map<String, Value>>),
    message: &str,
) -> Result<Value> {
    let (method, suffix, body) = request;
    let (client, label) = target.connect(&OWNER)?;
    let path = format!("/services/{}{suffix}", target.uuid);
    let request = (method, path, body.map(Value::Object));
    resource::change(client, &label, ui, request, message)
}

pub fn run(command: Command, ui: Ui) -> Result<()> {
    match command {
        Command::List(api) => {
            let (client, label) = crate::client(&api)?;
            resource::list(client, &label, ui, &NOUN, "/services", COLUMNS)
        }
        Command::Traffic { mut target, range } => {
            crate::metrics::traffic(&OWNER, &mut target, range, ui)
        }
        Command::Get(mut t) => {
            let (client, label) = t.connect(&OWNER)?;
            resource::show(
                client,
                &label,
                ui,
                &NOUN,
                &format!("/services/{}", t.uuid),
                FIELDS,
            )
        }
        Command::Create(args) => create(&args, ui),
        Command::Update(mut args) => update(&mut args, ui),
        Command::Lifecycle(command) => lifecycle(command, ui),
        Command::Relocate(command) => crate::relocate::run(&OWNER, command, ui),
        Command::Application(command) => parts::application(command, ui),
        Command::Database(command) => parts::database(command, ui),
        Command::Env(command) => crate::envs::run(&OWNER, command, ui),
        Command::Storage(command) => crate::storage::run(&OWNER, command, ui),
        Command::RunStorageBackup {
            mut target,
            storage,
        } => crate::storage::run_backup(&OWNER, &mut target, &storage, ui),
        Command::Tag(command) => crate::tags::run(&OWNER, command, ui),
        Command::Task(command) => crate::tasks::run(&OWNER, command, ui),
        Command::SecretManager(command) => crate::secrets::run(&OWNER, command, ui),
    }
}

fn lifecycle(command: Lifecycle, ui: Ui) -> Result<()> {
    match command {
        Lifecycle::Delete {
            mut target,
            delete_configurations,
            delete_volumes,
            docker_cleanup,
            delete_connected_networks,
            keep,
            delete_backups,
            yes,
        } => {
            let options = [
                delete_configurations,
                delete_volumes,
                docker_cleanup,
                delete_connected_networks,
            ];
            let (suffix, volumes) = keep.query(options, delete_backups);
            let mut question = format!("Delete service {}?", target.uuid);
            if volumes {
                question.push_str(" Its volumes are deleted too.");
            }
            resource::confirm(ui, yes, "service delete", &question)?;
            let message = format!("Deleted service {}.", target.uuid);
            send(&mut target, ui, (Method::DELETE, &suffix, None), &message)?;
            Ok(())
        }
        Lifecycle::Start(mut target) => {
            let message = format!("Starting service {}.", target.uuid);
            let value = send(&mut target, ui, (Method::POST, "/start", None), &message)?;
            follow_hint(ui, &target.uuid, &value);
            Ok(())
        }
        Lifecycle::Stop {
            mut target,
            no_docker_cleanup,
        } => {
            let suffix = if no_docker_cleanup {
                "/stop?docker_cleanup=false"
            } else {
                "/stop"
            };
            let message = format!("Stopping service {}.", target.uuid);
            send(&mut target, ui, (Method::POST, suffix, None), &message)?;
            Ok(())
        }
        Lifecycle::Restart { mut target, latest } => {
            let suffix = if latest {
                "/restart?latest=true"
            } else {
                "/restart"
            };
            let message = format!("Restarting service {}.", target.uuid);
            let value = send(&mut target, ui, (Method::POST, suffix, None), &message)?;
            follow_hint(ui, &target.uuid, &value);
            Ok(())
        }
        Lifecycle::Activity {
            mut target,
            activity: id,
            wait,
        } => activity(&mut target, id, wait, ui),
        Lifecycle::Logs {
            mut target,
            sub_service_name,
            lines,
            follow,
            show_timestamps,
        } => {
            let (client, label) = target.connect(&OWNER)?;
            let mut path = format!(
                "/services/{}/logs?sub_service_name={}&lines={lines}",
                target.uuid,
                resource::encode(&sub_service_name)
            );
            if show_timestamps {
                path.push_str("&show_timestamps=true");
            }
            logs(&client, &label, ui, &path, follow)
        }
    }
}

/// Coolify v4.8 answers a start or restart with the ID of its activity.
fn follow_hint(ui: Ui, service: &str, value: &Value) {
    let Some(id) = value["activity_id"].as_u64() else {
        return;
    };
    if ui.json() {
        return;
    }
    let hint = format!("Follow it with: coolify service activity {service} {id} --wait");
    if ui.rich() {
        ui.note(&hint);
    } else {
        errln!("{hint}");
    }
}

/// `service activity`: one look, or with `wait`, a look every two seconds
/// until it ends.
fn activity(target: &mut Target, id: u64, wait: bool, ui: Ui) -> Result<()> {
    let (client, label) = target.connect(&OWNER)?;
    let path = format!("/services/{}/activities/{id}", target.uuid);
    let value: Value = loop {
        let (client, path) = (client.clone(), path.clone());
        let message = format!("Looking up activity {id} on {label}…");
        match ui.check(&message, move || client.get::<Value>(&path)) {
            Ok(value)
                if wait && matches!(value["status"].as_str(), Some("queued" | "in_progress")) => {}
            Ok(value) => break value,
            // While it waits, a failed check (a network problem, or Coolify
            // restarting) tries again. A rejected token or Ctrl+C ends it.
            Err(e) if !wait || e.lasts() => return Err(e),
            Err(_) => {}
        }
        std::thread::sleep(std::time::Duration::from_secs(2));
    };
    resource::show_fields(&value, &label, ui, &ACTIVITY, ACTIVITY_FIELDS)?;
    if !ui.json()
        && let Some(output) = value["output"].as_str()
    {
        crate::app::print_logs(output);
    }
    let status = value["status"].as_str().unwrap_or_default();
    let code = value["exit_code"].as_i64().unwrap_or(0);
    if matches!(status, "error" | "killed" | "cancelled") || code != 0 {
        return Err(Error::api(format!(
            "Activity {id} ended as {} with exit code {code}.",
            resource::cell(&value["status"])
        )));
    }
    Ok(())
}

fn create(args: &CreateArgs, ui: Ui) -> Result<()> {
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
    let answer = resource::change(client, &label, ui, request, "Created the service.")?;
    print_uuid(ui, &answer["uuid"], "Its UUID");
    Ok(())
}

fn update(args: &mut UpdateArgs, ui: Ui) -> Result<()> {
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
        crate::needs("service update", "a value to change");
    }
    let message = format!("Updated service {}.", args.target.uuid);
    send(
        &mut args.target,
        ui,
        (Method::PATCH, "", Some(body)),
        &message,
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{COLUMNS, FIELDS};
    use crate::resource::base64;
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
        let spec: Value = crate::openapi();
        let service = &spec["components"]["schemas"]["Service"]["properties"];
        for c in COLUMNS.iter().chain(FIELDS) {
            assert!(!service[c.key].is_null(), "Service has no {}", c.key);
        }
    }
}

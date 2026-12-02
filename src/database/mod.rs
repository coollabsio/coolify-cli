//! `coolify database`: standalone databases.

mod backups;
mod flags;
pub(crate) mod imports;

use crate::{
    ApiArgs,
    app::{flags::Extra, lines, logs, print_uuid},
    error::{Error, Result},
    resource::{self, Column, Noun, Owner, Target, col, put},
    ui::Ui,
};
use clap::{Args, Subcommand, ValueEnum};
use serde_json::{Map, Value};
use ureq::http::Method;

const NOUN: Noun = Noun("database", "databases");

const OWNER: Owner = Owner {
    path: "databases",
    command: "database",
};

const COLUMNS: &[Column] = &[
    col("UUID", "uuid"),
    col("NAME", "name"),
    col("TYPE", "database_type"),
    col("STATUS", "status"),
    col("PUBLIC", "is_public"),
    col("IMAGE", "image"),
];

const FIELDS: &[Column] = &[
    col("UUID", "uuid"),
    col("Name", "name"),
    col("Description", "description"),
    col("Type", "database_type"),
    col("Image", "image"),
    col("Status", "status"),
    col("Public", "is_public"),
    col("Public port", "public_port"),
    col("Internal URL", "internal_db_url"),
    col("External URL", "external_db_url"),
    col("Created", "created_at"),
];

#[derive(Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum Engine {
    Postgresql,
    Clickhouse,
    /// Coolify v4.8.
    Influxdb,
    Dragonfly,
    /// Redis or Valkey.
    Redis,
    Keydb,
    Mariadb,
    Mysql,
    Mongodb,
    Sqlite,
}

impl Engine {
    fn name(self) -> &'static str {
        match self {
            Self::Postgresql => "postgresql",
            Self::Clickhouse => "clickhouse",
            Self::Influxdb => "influxdb",
            Self::Dragonfly => "dragonfly",
            Self::Redis => "redis",
            Self::Keydb => "keydb",
            Self::Mariadb => "mariadb",
            Self::Mysql => "mysql",
            Self::Mongodb => "mongodb",
            Self::Sqlite => "sqlite",
        }
    }
}

#[derive(Subcommand)]
pub enum Command {
    #[command(flatten)]
    Core(Core),
    #[command(flatten)]
    Lifecycle(Lifecycle),
    #[command(flatten)]
    Relocate(crate::relocate::Relocate),
    /// CPU and memory of the database's container, from Sentinel: one row
    /// for each series. --format json gives the `[unix_ms, value]` points.
    Metrics {
        #[command(flatten)]
        target: Target,
        #[command(flatten)]
        window: crate::metrics::Window,
    },
    /// Scheduled backups of a database, and their runs.
    #[command(subcommand, alias = "backups")]
    Backup(backups::Backup),
    /// Restore a backup into a database: from a local file, S3, or a file
    /// on the server.
    #[command(subcommand, alias = "imports")]
    Import(imports::Import),
    /// The environment variables of a database.
    #[command(subcommand, aliases = ["envs", "environment"])]
    Env(crate::envs::Env),
    /// The storages (volumes and files) of a database, and their backups.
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
    /// The tags of a database.
    #[command(subcommand, alias = "tags")]
    Tag(crate::tags::Tag),
    /// The external secret manager of a database.
    #[command(subcommand, alias = "secret-managers")]
    SecretManager(crate::secrets::SecretManager),
}

#[derive(Subcommand)]
pub enum Core {
    /// List databases.
    List(ApiArgs),
    /// Show a database. Passwords and connection URLs show with -s.
    Get(Target),
    /// Create a database. Without password flags, Coolify generates them.
    #[command(after_help = "\
Example:
  coolify database create postgresql --server-uuid S --project-uuid P --environment-name production \\
    --postgres-db shop --is-public --public-port 5433")]
    Create(Box<CreateArgs>),
    /// Change a database. Only the given values change.
    Update(Box<UpdateArgs>),
    /// Delete a database. It asks first; --yes skips the question.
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
        /// Delete the Docker networks of the database. On by default.
        #[arg(long, num_args = 0..=1, default_missing_value = "true", require_equals = true, value_name = "BOOL")]
        delete_connected_networks: Option<bool>,
        #[command(flatten)]
        keep: resource::Leave,
        /// Also delete the backups, on the server and on S3.
        #[arg(long)]
        delete_backups: bool,
        /// Don't ask. Needed without a terminal.
        #[arg(long, short, alias = "force", short_alias = 'f')]
        yes: bool,
    },
}

#[derive(Subcommand)]
pub enum Lifecycle {
    /// Start a database.
    Start(Target),
    /// Stop a database.
    Stop {
        #[command(flatten)]
        target: Target,
        /// Don't run a Docker cleanup afterwards.
        #[arg(long)]
        no_docker_cleanup: bool,
    },
    /// Restart a database.
    Restart(Target),
    /// Show the logs of a database.
    Logs {
        #[command(flatten)]
        target: Target,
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
#[command(group(clap::ArgGroup::new("environment").required(true).args(["environment_name", "environment_uuid"])))]
pub struct CreateArgs {
    /// The database engine.
    #[arg(value_enum)]
    engine: Engine,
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
    /// Start it right away.
    #[arg(long)]
    instant_deploy: bool,
    /// A tag. Repeat it for more tags.
    #[arg(long)]
    tag: Vec<String>,
    /// Tags, comma-separated.
    #[arg(long, value_delimiter = ',')]
    tags: Vec<String>,
    #[command(flatten)]
    fields: flags::CreateFields,
    #[command(flatten)]
    extra: Extra,
    #[command(flatten)]
    api: ApiArgs,
}

#[derive(Args)]
pub struct UpdateArgs {
    #[command(flatten)]
    target: Target,
    /// Apply the change right away.
    #[arg(long)]
    instant_deploy: bool,
    #[command(flatten)]
    fields: flags::UpdateFields,
    #[command(flatten)]
    extra: Extra,
}

fn send(
    target: &mut Target,
    ui: Ui,
    request: (Method, &str, Option<Map<String, Value>>),
    message: &str,
) -> Result<Value> {
    let (method, suffix, body) = request;
    let (client, label) = target.connect(&OWNER)?;
    let path = format!("/databases/{}{suffix}", target.uuid);
    let request = (method, path, body.map(Value::Object));
    resource::change(client, &label, ui, request, message)
}

pub fn run(command: Command, ui: Ui) -> Result<()> {
    match command {
        Command::Core(command) => core(command, ui),
        Command::Metrics { mut target, window } => {
            crate::metrics::container(&OWNER, &mut target, &window, ui)
        }
        Command::Lifecycle(command) => lifecycle(command, ui),
        Command::Relocate(command) => crate::relocate::run(&OWNER, command, ui),
        Command::Backup(command) => backups::run(command, ui),
        Command::Import(command) => imports::run(command, ui),
        Command::Env(command) => crate::envs::run(&OWNER, command, ui),
        Command::Storage(command) => crate::storage::run(&OWNER, command, ui),
        Command::RunStorageBackup {
            mut target,
            storage,
        } => crate::storage::run_backup(&OWNER, &mut target, &storage, ui),
        Command::Tag(command) => crate::tags::run(&OWNER, command, ui),
        Command::SecretManager(command) => crate::secrets::run(&OWNER, command, ui),
    }
}

fn core(command: Core, ui: Ui) -> Result<()> {
    match command {
        Core::List(api) => {
            let (client, label) = crate::client(&api)?;
            resource::list(client, &label, ui, &NOUN, "/databases", COLUMNS)
        }
        Core::Get(mut t) => {
            let (client, label) = t.connect(&OWNER)?;
            resource::show(
                client,
                &label,
                ui,
                &NOUN,
                &format!("/databases/{}", t.uuid),
                FIELDS,
            )
        }
        Core::Create(args) => create(&args, ui),
        Core::Update(mut args) => {
            let mut body = Map::new();
            args.extra.put(&mut body)?;
            args.fields.put(&mut body)?;
            put(
                &mut body,
                "instant_deploy",
                args.instant_deploy.then_some(true),
            );
            if body.is_empty() {
                crate::needs("database update", "a value to change");
            }
            let message = format!("Updated database {}.", args.target.uuid);
            send(
                &mut args.target,
                ui,
                (Method::PATCH, "", Some(body)),
                &message,
            )?;
            Ok(())
        }
        Core::Delete {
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
            let mut question = format!("Delete database {}?", target.uuid);
            if volumes {
                question.push_str(" Its data is deleted too.");
            }
            resource::confirm(ui, yes, "database delete", &question)?;
            let message = format!("Deleted database {}.", target.uuid);
            send(&mut target, ui, (Method::DELETE, &suffix, None), &message)?;
            Ok(())
        }
    }
}

fn create(args: &CreateArgs, ui: Ui) -> Result<()> {
    let mut fields = Map::new();
    args.fields.put(&mut fields)?;
    let engine = args.engine.name();
    for key in fields.keys() {
        if let Some(owner) = flags::engine_of(key)
            && owner != engine
        {
            let flag = key.replace('_', "-").replace("mongo-initdb-", "mongo-");
            return Err(Error::config(format!(
                "--{flag} is for {owner} databases, not {engine}."
            )));
        }
        if args.engine == Engine::Sqlite && (key == "is_public" || key.starts_with("public_port")) {
            return Err(Error::config("A SQLite database can't be public."));
        }
    }
    // Without a port, Coolify saves the database as private, without an error.
    if fields.get("is_public") == Some(&Value::Bool(true)) && !fields.contains_key("public_port") {
        crate::needs("database create", "--public-port with --is-public");
    }
    let mut body = Map::new();
    args.extra.put(&mut body)?;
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
    put(
        &mut body,
        "instant_deploy",
        args.instant_deploy.then_some(true),
    );
    let tags: Vec<&String> = args.tag.iter().chain(&args.tags).collect();
    put(&mut body, "tags", (!tags.is_empty()).then_some(tags));
    body.extend(fields);
    let (client, label) = crate::client(&args.api)?;
    let request = (
        Method::POST,
        format!("/databases/{engine}"),
        Some(Value::Object(body)),
    );
    let answer = resource::change(
        client,
        &label,
        ui,
        request,
        &format!("Created the {engine} database."),
    )?;
    print_uuid(ui, &answer["uuid"], "Its UUID");
    Ok(())
}

fn lifecycle(command: Lifecycle, ui: Ui) -> Result<()> {
    match command {
        Lifecycle::Start(mut target) => {
            let message = format!("Starting database {}.", target.uuid);
            send(&mut target, ui, (Method::POST, "/start", None), &message)?;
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
            let message = format!("Stopping database {}.", target.uuid);
            send(&mut target, ui, (Method::POST, suffix, None), &message)?;
        }
        Lifecycle::Restart(mut target) => {
            let message = format!("Restarting database {}.", target.uuid);
            send(&mut target, ui, (Method::POST, "/restart", None), &message)?;
        }
        Lifecycle::Logs {
            mut target,
            lines,
            follow,
            show_timestamps,
        } => {
            let (client, label) = target.connect(&OWNER)?;
            let mut path = format!("/databases/{}/logs?lines={lines}", target.uuid);
            if show_timestamps {
                path.push_str("&show_timestamps=true");
            }
            logs(&client, &label, ui, &path, follow)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{COLUMNS, FIELDS};
    use serde_json::Value;

    #[test]
    fn columns_match_openapi() {
        let spec: Value = crate::openapi();
        let database = &spec["components"]["schemas"]["Database"]["properties"];
        for c in COLUMNS.iter().chain(FIELDS) {
            assert!(!database[c.key].is_null(), "Database has no {}", c.key);
        }
    }
}

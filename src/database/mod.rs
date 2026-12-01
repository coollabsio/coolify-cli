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
    Relocate(Relocate),
    /// Scheduled backups of a database, and their runs.
    #[command(subcommand, alias = "backups")]
    Backup(backups::Backup),
    /// Restore a backup into a database: from a local file, S3, or a file
    /// on the server.
    #[command(subcommand)]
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
    /// Move a database to another project or environment.
    Move {
        #[command(flatten)]
        target: Target,
        #[arg(long, value_parser = resource::uuid)]
        environment_uuid: String,
    },
    /// Move a database to another destination or server. It stops the
    /// database first, so it asks; --yes skips the question.
    /// Coolify has this only in development mode for now.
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
    /// Copy a database to a destination.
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
#[command(group(clap::ArgGroup::new("environment").required(true).args(["environment_name", "environment_uuid"])))]
pub struct CreateArgs {
    /// The database engine.
    #[arg(value_enum)]
    engine: Engine,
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
    target: &Target,
    ui: Ui,
    json: bool,
    request: (Method, &str, Option<Map<String, Value>>),
    message: &str,
) -> Result<Value> {
    let (method, suffix, body) = request;
    let (client, label) = crate::client(&target.api)?;
    let path = format!("/databases/{}{suffix}", target.uuid);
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
        Command::Core(command) => core(command, ui, json),
        Command::Lifecycle(command) => lifecycle(command, ui, json),
        Command::Relocate(command) => relocate(command, ui, json),
        Command::Backup(command) => backups::run(command, ui, json),
        Command::Import(command) => imports::run(command, ui, json),
        Command::Env(command) => crate::envs::run(&OWNER, command, ui, json),
        Command::Storage(command) => crate::storage::run(&OWNER, command, ui, json),
        Command::RunStorageBackup { target, storage } => {
            crate::storage::run_backup(&OWNER, &target, &storage, ui, json)
        }
        Command::Tag(command) => crate::tags::run(&OWNER, command, ui, json),
        Command::SecretManager(command) => crate::secrets::run(&OWNER, command, ui, json),
    }
}

fn core(command: Core, ui: Ui, json: bool) -> Result<()> {
    match command {
        Core::List(api) => {
            let (client, label) = crate::client(&api)?;
            resource::list(client, &label, ui, json, &NOUN, "/databases", COLUMNS)
        }
        Core::Get(t) => {
            let (client, label) = crate::client(&t.api)?;
            resource::show(
                client,
                &label,
                ui,
                json,
                &NOUN,
                &format!("/databases/{}", t.uuid),
                FIELDS,
            )
        }
        Core::Create(args) => create(&args, ui, json),
        Core::Update(args) => {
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
                &args.target,
                ui,
                json,
                (Method::PATCH, "", Some(body)),
                &message,
            )?;
            Ok(())
        }
        Core::Delete {
            target,
            delete_configurations,
            delete_volumes,
            docker_cleanup,
            delete_connected_networks,
            delete_backups,
            yes,
        } => {
            let mut question = format!("Delete database {}?", target.uuid);
            if delete_volumes != Some(false) {
                question.push_str(" Its data is deleted too.");
            }
            resource::confirm(ui, yes, "database delete", &question)?;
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
            send(
                &target,
                ui,
                json,
                (Method::DELETE, &suffix, None),
                &format!("Deleted database {}.", target.uuid),
            )?;
            Ok(())
        }
    }
}

fn create(args: &CreateArgs, ui: Ui, json: bool) -> Result<()> {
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
        json,
        request,
        &format!("Created the {engine} database."),
    )?;
    print_uuid(ui, json, &answer["uuid"], "Its UUID");
    Ok(())
}

fn lifecycle(command: Lifecycle, ui: Ui, json: bool) -> Result<()> {
    match command {
        Lifecycle::Start(target) => {
            send(
                &target,
                ui,
                json,
                (Method::POST, "/start", None),
                &format!("Starting database {}.", target.uuid),
            )?;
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
                &format!("Stopping database {}.", target.uuid),
            )?;
        }
        Lifecycle::Restart(target) => {
            send(
                &target,
                ui,
                json,
                (Method::POST, "/restart", None),
                &format!("Restarting database {}.", target.uuid),
            )?;
        }
        Lifecycle::Logs {
            target,
            lines,
            follow,
            show_timestamps,
        } => {
            let (client, label) = crate::client(&target.api)?;
            let mut path = format!("/databases/{}/logs?lines={lines}", target.uuid);
            if show_timestamps {
                path.push_str("&show_timestamps=true");
            }
            logs(&client, &label, ui, json, &path, follow)?;
        }
    }
    Ok(())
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
                "Moved database {} to environment {environment_uuid}.",
                target.uuid
            );
            send(
                &target,
                ui,
                json,
                (Method::POST, "/move", Some(body)),
                &message,
            )?;
        }
        Relocate::Migrate {
            target,
            destination,
            migrate_volumes,
            yes,
        } => {
            let question = format!(
                "Move database {} to destination {destination}? It stops first.",
                target.uuid
            );
            resource::confirm(ui, yes, "database migrate", &question)?;
            let mut body = Map::new();
            put(&mut body, "destination_uuid", Some(&destination));
            put(
                &mut body,
                "migrate_volumes",
                // Always sent: without it, Coolify copies the volumes.
                Some(migrate_volumes),
            );
            let message = format!(
                "Started moving database {} to destination {destination}.",
                target.uuid
            );
            send(
                &target,
                ui,
                json,
                (Method::POST, "/migrate", Some(body)),
                &message,
            )
            .map_err(resource::migrate_error)?;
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
            let answer = send(
                &target,
                ui,
                json,
                (Method::POST, "/clone", Some(body)),
                &format!("Copied database {}.", target.uuid),
            )?;
            print_uuid(ui, json, &answer["uuid"], "The copy");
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
        let spec: Value = serde_json::from_str(
            &std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/openapi/coolify.json"))
                .unwrap(),
        )
        .unwrap();
        let database = &spec["components"]["schemas"]["Database"]["properties"];
        for c in COLUMNS.iter().chain(FIELDS) {
            assert!(!database[c.key].is_null(), "Database has no {}", c.key);
        }
    }
}

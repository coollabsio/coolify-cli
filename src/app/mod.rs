//! `coolify app`: applications.

mod create;
pub(crate) mod flags;
mod previews;

use crate::{
    ApiArgs,
    api::Client,
    error::{Error, Result},
    resource::{self, Column, Noun, col, put},
    ui::Ui,
};
use clap::{Args, Subcommand};
use serde_json::{Map, Value};
use std::{io::IsTerminal, time::Duration};
use ureq::http::Method;

const NOUN: Noun = Noun("application", "applications");

const OWNER: resource::Owner = resource::Owner {
    path: "applications",
    command: "app",
};

const COLUMNS: &[Column] = &[
    col("UUID", "uuid"),
    col("NAME", "name"),
    col("STATUS", "status"),
    col("BUILD PACK", "build_pack"),
    col("DOMAINS", "fqdn"),
];

const FIELDS: &[Column] = &[
    col("UUID", "uuid"),
    col("Name", "name"),
    col("Description", "description"),
    col("Status", "status"),
    col("Build pack", "build_pack"),
    col("Domains", "fqdn"),
    col("Git repository", "git_repository"),
    col("Git branch", "git_branch"),
    col("Git commit", "git_commit_sha"),
    col("Docker image", "docker_registry_image_name"),
    col("Docker tag", "docker_registry_image_tag"),
    col("Ports", "ports_exposes"),
    col("Port mappings", "ports_mappings"),
    col("Base directory", "base_directory"),
    col("Build command", "build_command"),
    col("Start command", "start_command"),
    col("Health check", "health_check_enabled"),
    col("Created", "created_at"),
];

const ROLLBACK_COLUMNS: &[Column] = &[
    col("TAG", "tag"),
    col("SOURCE", "source"),
    col("CURRENT", "is_current"),
    col("CREATED", "created_at"),
];

/// An application: its UUID, and where to find it.
#[derive(Args)]
pub struct Target {
    #[arg(value_parser = resource::uuid)]
    pub uuid: String,
    #[command(flatten)]
    pub api: ApiArgs,
}

#[derive(Subcommand)]
pub enum Command {
    /// List applications.
    List {
        /// Only the applications with this tag.
        #[arg(long)]
        tag: Option<String>,
        #[command(flatten)]
        api: ApiArgs,
    },
    /// Show an application.
    Get(Target),
    /// Create an application from Git, a Dockerfile, or a Docker image.
    #[command(subcommand)]
    Create(create::Create),
    /// Change an application. Only the given values change.
    #[command(after_help = "\
Examples:
  coolify app update UUID --domains https://shop.example.com --health-check-enabled
  coolify app update UUID --is-gzip-enabled=false
  coolify app update UUID --set limits_memory=512m --set health_check_retries=5")]
    Update(Box<Update>),
    /// Delete an application. It asks first; --yes skips the question.
    Delete {
        #[command(flatten)]
        target: Target,
        /// Keep the configuration files on the server.
        #[arg(long)]
        keep_configurations: bool,
        /// Keep the volumes.
        #[arg(long)]
        keep_volumes: bool,
        /// Keep the Docker networks that the application connects to.
        #[arg(long)]
        keep_networks: bool,
        /// Don't run a Docker cleanup afterwards.
        #[arg(long)]
        no_docker_cleanup: bool,
        /// Also delete the storage backups, on the server and on S3.
        #[arg(long)]
        delete_backups: bool,
        /// Don't ask. Needed without a terminal.
        #[arg(long, short, alias = "force", short_alias = 'f')]
        yes: bool,
    },
    #[command(flatten)]
    Lifecycle(Lifecycle),
    #[command(flatten)]
    Relocate(Relocate),
    /// The environment variables of an application.
    #[command(subcommand, aliases = ["envs", "environment"])]
    Env(crate::envs::Env),
    /// The storages (volumes and files) of an application, and their
    /// backups.
    #[command(subcommand, alias = "storages")]
    Storage(crate::storage::Storage),
    /// The tags of an application.
    #[command(subcommand, alias = "tags")]
    Tag(crate::tags::Tag),
    /// The scheduled tasks of an application.
    #[command(subcommand, aliases = ["tasks", "scheduled-task", "scheduled-tasks"])]
    Task(crate::tasks::Task),
    /// Back a volume up now (the same as `storage run-backup`).
    RunStorageBackup {
        #[command(flatten)]
        target: resource::Target,
        #[arg(value_parser = resource::uuid)]
        storage: String,
    },
    /// Preview deployments of pull requests.
    #[command(subcommand, alias = "preview")]
    Previews(previews::Previews),
    /// The deployments of an application, and their build logs.
    #[command(subcommand, alias = "deployment")]
    Deployments(crate::deploy::AppDeployments),
    /// The external secret manager (Doppler, Infisical, Vault) of an
    /// application.
    #[command(subcommand, alias = "secret-managers")]
    SecretManager(crate::secrets::SecretManager),
    /// Go back to an earlier image.
    #[command(subcommand)]
    Rollback(Rollback),
    /// The additional destinations of an application.
    #[command(subcommand, alias = "destination")]
    Destinations(Destinations),
}

#[derive(Subcommand)]
pub enum Lifecycle {
    /// Deploy an application.
    #[command(alias = "deploy")]
    Start {
        #[command(flatten)]
        target: Target,
        /// Rebuild without the build cache.
        #[arg(long)]
        force: bool,
        /// Deploy now instead of waiting in the queue.
        #[arg(long)]
        instant_deploy: bool,
    },
    /// Stop an application.
    Stop {
        #[command(flatten)]
        target: Target,
        /// Don't run a Docker cleanup afterwards.
        #[arg(long)]
        no_docker_cleanup: bool,
    },
    /// Restart an application.
    Restart(Target),
    /// Show the logs of an application.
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
        /// Only the container of this Docker Compose service.
        #[arg(long)]
        service: Option<String>,
    },
}

#[derive(Subcommand)]
pub enum Relocate {
    /// Move an application to another project or environment. Running
    /// containers don't change.
    Move {
        #[command(flatten)]
        target: Target,
        /// The environment to move to.
        #[arg(long, value_parser = resource::uuid)]
        environment_uuid: String,
    },
    /// Move an application to another destination or server. It stops the
    /// application first, so it asks; --yes skips the question.
    Migrate {
        #[command(flatten)]
        target: Target,
        /// The destination to move to.
        #[arg(long, value_parser = resource::uuid)]
        destination: String,
        /// Also copy the data of the persistent volumes.
        #[arg(long)]
        migrate_volumes: bool,
        /// Don't ask. Needed without a terminal.
        #[arg(long, short)]
        yes: bool,
    },
    /// Copy an application to a destination.
    Clone {
        #[command(flatten)]
        target: Target,
        /// The destination of the copy.
        #[arg(long, value_parser = resource::uuid)]
        destination: String,
        /// A name for the copy.
        #[arg(long)]
        name: Option<String>,
        /// Also copy the data of the volumes.
        #[arg(long)]
        clone_volumes: bool,
    },
}

#[derive(Args)]
pub struct Update {
    #[command(flatten)]
    target: Target,
    #[command(flatten)]
    fields: flags::Fields,
    #[command(flatten)]
    compose: flags::ComposeDomains,
    #[command(flatten)]
    settings: flags::Settings,
    #[command(flatten)]
    extra: flags::Extra,
}

#[derive(Subcommand)]
pub enum Rollback {
    /// List the images you can go back to.
    Images(Target),
    /// Deploy an earlier image.
    Run {
        #[command(flatten)]
        target: Target,
        /// The commit or tag of the image, from `rollback images`.
        #[arg(long)]
        commit: String,
    },
}

#[derive(Subcommand)]
pub enum Destinations {
    /// List the destinations of an application.
    List(Target),
    /// Also deploy the application to another destination.
    Add {
        #[command(flatten)]
        target: Target,
        #[arg(long, value_parser = resource::uuid)]
        destination: String,
    },
    /// Stop deploying to a destination and remove the application there.
    /// It asks first; --yes skips the question.
    Remove {
        #[command(flatten)]
        target: Target,
        #[arg(value_parser = resource::uuid)]
        destination: String,
        /// Don't ask. Needed without a terminal.
        #[arg(long, short)]
        yes: bool,
    },
}

/// A line count for logs: a number, `all`, or -1 (also all).
pub(crate) fn lines(input: &str) -> std::result::Result<String, String> {
    if input == "all" || input == "-1" || input.parse::<u32>().is_ok() {
        Ok(input.to_owned())
    } else {
        Err("give a number of lines or `all`".into())
    }
}

/// `?a=true&b=true` for the flags that are set.
fn query(flags: &[(&str, bool)]) -> String {
    let set: Vec<String> = flags
        .iter()
        .filter(|(_, on)| *on)
        .map(|(name, _)| (*name).to_owned())
        .collect();
    if set.is_empty() {
        String::new()
    } else {
        format!("?{}", set.join("&"))
    }
}

impl Target {
    /// Sends `method` to `/applications/{uuid}{suffix}` and reports it with
    /// `message`.
    fn send(
        &self,
        ui: Ui,
        json: bool,
        request: (Method, &str, Option<Map<String, Value>>),
        message: &str,
    ) -> Result<Value> {
        let (method, suffix, body) = request;
        let (client, label) = crate::client(&self.api)?;
        let path = format!("/applications/{}{suffix}", self.uuid);
        resource::change(
            client,
            &label,
            ui,
            json,
            (method, path, body.map(Value::Object)),
            message,
        )
    }
}

pub fn run(command: Command, ui: Ui, json: bool) -> Result<()> {
    match command {
        Command::List { tag, api } => {
            let (client, label) = crate::client(&api)?;
            let path = tag.map_or_else(
                || "/applications".to_owned(),
                |tag| format!("/applications?tag={}", resource::encode(&tag)),
            );
            resource::list(client, &label, ui, json, &NOUN, &path, COLUMNS)
        }
        Command::Get(t) => {
            let (client, label) = crate::client(&t.api)?;
            let path = format!("/applications/{}", t.uuid);
            resource::show(client, &label, ui, json, &NOUN, &path, FIELDS)
        }
        Command::Update(update) => {
            let Update {
                target,
                fields,
                compose,
                settings,
                extra,
            } = *update;
            let mut map = Map::new();
            extra.put(&mut map)?;
            compose.put(&mut map)?;
            fields.put(&mut map);
            settings.put(&mut map);
            if map.is_empty() {
                crate::missing("app update", "a value to change");
            }
            let message = format!("Updated application {}.", target.uuid);
            target.send(ui, json, (Method::PATCH, "", Some(map)), &message)?;
            Ok(())
        }
        Command::Delete {
            target,
            keep_configurations,
            keep_volumes,
            keep_networks,
            no_docker_cleanup,
            delete_backups,
            yes,
        } => {
            let mut question = format!("Delete application {}?", target.uuid);
            if !keep_volumes {
                question.push_str(" Its volumes are deleted too.");
            }
            resource::confirm(ui, yes, "app delete", &question)?;
            let suffix = query(&[
                ("delete_configurations=false", keep_configurations),
                ("delete_volumes=false", keep_volumes),
                ("delete_connected_networks=false", keep_networks),
                ("docker_cleanup=false", no_docker_cleanup),
                ("delete_backups=true", delete_backups),
            ]);
            let message = format!("Deleted application {}.", target.uuid);
            target.send(ui, json, (Method::DELETE, &suffix, None), &message)?;
            Ok(())
        }
        Command::Create(command) => create::run(command, ui, json),
        Command::Lifecycle(command) => lifecycle(command, ui, json),
        Command::Relocate(command) => relocate(command, ui, json),
        Command::Env(command) => crate::envs::run(&OWNER, command, ui, json),
        Command::Storage(command) => crate::storage::run(&OWNER, command, ui, json),
        Command::Tag(command) => crate::tags::run(&OWNER, command, ui, json),
        Command::Task(command) => crate::tasks::run(&OWNER, command, ui, json),
        Command::RunStorageBackup { target, storage } => {
            crate::storage::run_backup(&OWNER, &target, &storage, ui, json)
        }
        Command::Previews(command) => previews::run(command, ui, json),
        Command::Deployments(command) => crate::deploy::run_app(command, ui, json),
        Command::SecretManager(command) => crate::secrets::run(&OWNER, command, ui, json),
        Command::Rollback(command) => rollback(command, ui, json),
        Command::Destinations(command) => destinations(command, ui, json),
    }
}

fn lifecycle(command: Lifecycle, ui: Ui, json: bool) -> Result<()> {
    match command {
        Lifecycle::Start {
            target,
            force,
            instant_deploy,
        } => {
            let suffix = format!(
                "/start{}",
                query(&[
                    ("force=true", force),
                    ("instant_deploy=true", instant_deploy)
                ])
            );
            let message = format!("Deploying application {}.", target.uuid);
            let answer = target.send(ui, json, (Method::POST, &suffix, None), &message)?;
            print_uuid(ui, json, &answer["deployment_uuid"], "The deployment");
            Ok(())
        }
        Lifecycle::Stop {
            target,
            no_docker_cleanup,
        } => {
            let suffix = format!(
                "/stop{}",
                query(&[("docker_cleanup=false", no_docker_cleanup)])
            );
            let message = format!("Stopping application {}.", target.uuid);
            target.send(ui, json, (Method::POST, &suffix, None), &message)?;
            Ok(())
        }
        Lifecycle::Restart(target) => {
            let message = format!("Restarting application {}.", target.uuid);
            let answer = target.send(ui, json, (Method::POST, "/restart", None), &message)?;
            print_uuid(ui, json, &answer["deployment_uuid"], "The deployment");
            Ok(())
        }
        Lifecycle::Logs {
            target,
            lines,
            follow,
            show_timestamps,
            service,
        } => {
            let (client, label) = crate::client(&target.api)?;
            let mut path = format!("/applications/{}/logs?lines={lines}", target.uuid);
            if show_timestamps {
                path.push_str("&show_timestamps=true");
            }
            if let Some(service) = service {
                path = format!("{path}&service_name={}", resource::encode(&service));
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
            let mut map = Map::new();
            put(&mut map, "environment_uuid", Some(&environment_uuid));
            let message = format!(
                "Moved application {} to environment {environment_uuid}.",
                target.uuid
            );
            target.send(ui, json, (Method::POST, "/move", Some(map)), &message)?;
            Ok(())
        }
        Relocate::Migrate {
            target,
            destination,
            migrate_volumes,
            yes,
        } => {
            let question = format!(
                "Move application {} to destination {destination}? It stops first.",
                target.uuid
            );
            resource::confirm(ui, yes, "app migrate", &question)?;
            let mut map = Map::new();
            put(&mut map, "destination_uuid", Some(&destination));
            put(&mut map, "migrate_volumes", migrate_volumes.then_some(true));
            let message = format!(
                "Started moving application {} to destination {destination}.",
                target.uuid
            );
            target.send(ui, json, (Method::POST, "/migrate", Some(map)), &message)?;
            Ok(())
        }
        Relocate::Clone {
            target,
            destination,
            name,
            clone_volumes,
        } => {
            let mut map = Map::new();
            put(&mut map, "destination_uuid", Some(&destination));
            put(&mut map, "name", name);
            put(&mut map, "clone_volumes", clone_volumes.then_some(true));
            let message = format!("Copied application {}.", target.uuid);
            let answer = target.send(ui, json, (Method::POST, "/clone", Some(map)), &message)?;
            print_uuid(ui, json, &answer["uuid"], "The copy");
            Ok(())
        }
    }
}

fn rollback(command: Rollback, ui: Ui, json: bool) -> Result<()> {
    match command {
        Rollback::Images(t) => {
            let (client, label) = crate::client(&t.api)?;
            let message = format!("Looking up images on {label}…");
            let path = format!("/applications/{}/rollback-images", t.uuid);
            let value = resource::fetch(client, ui, &message, path)?;
            if json {
                outln!("{value}");
                return Ok(());
            }
            let images = value["images"].as_array().ok_or_else(|| {
                Error::api(format!("{label} sent an answer this CLI can't read."))
            })?;
            resource::table(
                ui,
                &label,
                &Noun("image", "images"),
                images,
                ROLLBACK_COLUMNS,
            );
            Ok(())
        }
        Rollback::Run { target, commit } => {
            let mut map = Map::new();
            put(&mut map, "commit", Some(&commit));
            let message = format!("Rolling application {} back to {commit}.", target.uuid);
            let answer = target.send(ui, json, (Method::POST, "/rollback", Some(map)), &message)?;
            print_uuid(ui, json, &answer["deployment_uuid"], "The deployment");
            Ok(())
        }
    }
}

fn destinations(command: Destinations, ui: Ui, json: bool) -> Result<()> {
    match command {
        Destinations::List(t) => {
            let (client, label) = crate::client(&t.api)?;
            let message = format!("Looking up destinations on {label}…");
            let path = format!("/applications/{}/destinations", t.uuid);
            let value = resource::fetch(client, ui, &message, path)?;
            if json {
                outln!("{value}");
                return Ok(());
            }
            let items = value.as_array().ok_or_else(|| {
                Error::api(format!("{label} sent an answer this CLI can't read."))
            })?;
            resource::auto_table(ui, &label, &Noun("destination", "destinations"), items);
            Ok(())
        }
        Destinations::Add {
            target,
            destination,
        } => {
            let mut map = Map::new();
            put(&mut map, "destination_uuid", Some(&destination));
            let message = format!(
                "Application {} also deploys to destination {destination} now.",
                target.uuid
            );
            target.send(
                ui,
                json,
                (Method::POST, "/destinations", Some(map)),
                &message,
            )?;
            Ok(())
        }
        Destinations::Remove {
            target,
            destination,
            yes,
        } => {
            let question = format!(
                "Remove application {} from destination {destination}?",
                target.uuid
            );
            resource::confirm(ui, yes, "app destinations remove", &question)?;
            let suffix = format!("/destinations/{destination}");
            let message = format!(
                "Removed application {} from destination {destination}.",
                target.uuid
            );
            target.send(ui, json, (Method::DELETE, &suffix, None), &message)?;
            Ok(())
        }
    }
}

/// Prints a UUID from an answer: as a note at a terminal, alone on a line
/// for scripts.
pub(crate) fn print_uuid(ui: Ui, json: bool, uuid: &Value, what: &str) {
    if json {
        return;
    }
    if let Some(uuid) = uuid.as_str() {
        if ui.rich() {
            ui.note(&format!("{what} is {uuid}."));
        } else {
            outln!("{uuid}");
        }
    }
}

/// Prints the logs at `path`, and with `follow`, the new lines every two
/// seconds until Ctrl+C.
pub(crate) fn logs(
    client: &Client,
    label: &str,
    ui: Ui,
    json: bool,
    path: &str,
    follow: bool,
) -> Result<()> {
    let fetch = |client: Client| -> Result<String> {
        let path = path.to_owned();
        let value: Value = ui.check(&format!("Reading the logs on {label}…"), move || {
            client.get(&path)
        })?;
        if json && !follow {
            outln!("{value}");
            return Ok(String::new());
        }
        value["logs"]
            .as_str()
            .map(str::to_owned)
            .ok_or_else(|| Error::api(format!("{label} sent an answer this CLI can't read.")))
    };
    let mut last = fetch(client.clone())?;
    if json && !follow {
        return Ok(());
    }
    print_logs(&last);
    if !follow {
        return Ok(());
    }
    loop {
        std::thread::sleep(Duration::from_secs(2));
        // A failed poll (a network problem, or Coolify restarting) tries
        // again next time. A rejected token or a deleted resource ends it.
        let now = match fetch(client.clone()) {
            Ok(now) => now,
            Err(e) if e.lasts() => return Err(e),
            Err(_) => continue,
        };
        print_logs(&new_lines(&last, &now));
        last = now;
    }
}

/// The lines of `now` after the part that `before` already showed. The
/// logs are a window of the last lines, so the old end is found in the new
/// text instead of comparing from the start.
pub(crate) fn new_lines(before: &str, now: &str) -> String {
    let old: Vec<&str> = before.lines().collect();
    let new: Vec<&str> = now.lines().collect();
    let overlap = (0..=new.len().min(old.len()))
        .rev()
        .find(|&k| old[old.len() - k..] == new[..k])
        .unwrap_or(0);
    let mut out = new[overlap..].join("\n");
    if !out.is_empty() {
        out.push('\n');
    }
    out
}

/// Prints log text. At a terminal, control characters other than new
/// lines and tabs are dropped, so a log line can't control the terminal.
pub(crate) fn print_logs(text: &str) {
    if text.is_empty() {
        return;
    }
    if std::io::stdout().is_terminal() {
        let clean: String = text
            .chars()
            .filter(|c| !c.is_control() || matches!(c, '\n' | '\t'))
            .collect();
        crate::ui::write_text(&clean);
    } else {
        crate::ui::write_text(text);
    }
    if !text.ends_with('\n') {
        crate::ui::write_text("\n");
    }
}

#[cfg(test)]
mod tests {
    use super::{COLUMNS, FIELDS, new_lines};
    use crate::resource::encode;
    use serde_json::Value;

    #[test]
    fn follow_prints_only_new_lines() {
        assert_eq!(new_lines("a\nb\nc\n", "b\nc\nd\ne\n"), "d\ne\n");
        assert_eq!(new_lines("a\nb\n", "a\nb\n"), "");
        assert_eq!(new_lines("a\nb\n", "x\ny\n"), "x\ny\n");
        assert_eq!(new_lines("", "a\n"), "a\n");
    }

    #[test]
    fn query_values_are_encoded() {
        assert_eq!(encode("web & api"), "web%20%26%20api");
        assert_eq!(encode("prod-1"), "prod-1");
    }

    #[test]
    fn columns_match_openapi() {
        let spec: Value = serde_json::from_str(
            &std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/openapi/coolify.json"))
                .unwrap(),
        )
        .unwrap();
        let app = &spec["components"]["schemas"]["Application"]["properties"];
        for c in COLUMNS.iter().chain(FIELDS) {
            assert!(!app[c.key].is_null(), "Application has no {}", c.key);
        }
    }
}

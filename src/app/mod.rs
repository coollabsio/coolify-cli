//! `coolify app`: applications.

mod create;
pub(crate) mod flags;
mod previews;

use crate::{
    ApiArgs,
    api::Client,
    error::Result,
    resource::{self, Column, Noun, col, put},
    ui::Ui,
};
use clap::{Args, Subcommand};
use serde_json::{Map, Value};
use std::time::Duration;
use ureq::http::Method;

const NOUN: Noun = Noun("application", "applications");

pub(crate) const OWNER: resource::Owner = resource::Owner {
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

/// The UUID of the resource, and where to find it.
pub use crate::resource::Target;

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
    /// CPU and memory of the application's container, from Sentinel: one row
    /// for each series. --format json gives the `[unix_ms, value]` points.
    Metrics {
        #[command(flatten)]
        target: Target,
        #[command(flatten)]
        window: crate::metrics::Window,
    },
    /// Requests to the application from the proxy access log, from Sentinel: the
    /// top paths and the top values of each dimension (country, browser,
    /// status). --format json gives the whole answer with its time series.
    Traffic {
        #[command(flatten)]
        target: Target,
        /// The time range.
        #[arg(long, value_enum, default_value = "24h")]
        range: crate::metrics::Range,
    },
    /// Run one shell command in the application's container, without
    /// input, for at most 10 seconds. The CLI ends with its exit code. The
    /// server needs terminal access on.
    #[command(after_help = "\
Examples:
  coolify app exec shop -- php artisan migrate:status
  coolify app exec shop --container web-1 'ls -la /app | head'")]
    Exec {
        #[command(flatten)]
        target: Target,
        #[command(flatten)]
        place: crate::exec::Place,
        #[command(flatten)]
        command: crate::exec::Command,
    },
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
    Relocate(crate::relocate::Relocate),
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
        /// The volume, from `storage list`.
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
        #[command(flatten)]
        wait: crate::deploy::Wait,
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
    Restart {
        #[command(flatten)]
        target: Target,
        #[command(flatten)]
        wait: crate::deploy::Wait,
    },
    /// Show the logs of an application.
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
        /// Only the container of this Docker Compose service.
        #[arg(long)]
        service: Option<String>,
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
        /// The destination, from `coolify destination list`.
        #[arg(long, value_parser = resource::uuid)]
        destination: String,
    },
    /// Deploy the application to one of its destinations only; the others
    /// keep running what they run.
    Deploy {
        #[command(flatten)]
        target: Target,
        /// The destination, from `app destinations list`.
        #[arg(value_parser = resource::uuid)]
        destination: String,
        /// Build without the build cache.
        #[arg(long)]
        force: bool,
        #[command(flatten)]
        wait: crate::deploy::Wait,
    },
    /// Stop deploying to a destination and remove the application there.
    /// It asks first; --yes skips the question.
    Remove {
        #[command(flatten)]
        target: Target,
        /// The destination, from `app destinations list`.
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
        &mut self,
        ui: Ui,
        request: (Method, &str, Option<Map<String, Value>>),
        message: &str,
    ) -> Result<Value> {
        let (method, suffix, body) = request;
        let (client, label) = self.connect(&OWNER)?;
        let path = format!("/applications/{}{suffix}", self.uuid);
        let request = (method, path, body.map(Value::Object));
        resource::change(client, &label, ui, request, message)
    }
}

pub fn run(command: Command, ui: Ui) -> Result<()> {
    match command {
        Command::List { tag, api } => {
            let (client, label) = crate::client(&api)?;
            let path = tag.map_or_else(
                || "/applications".to_owned(),
                |tag| format!("/applications?tag={}", resource::encode(&tag)),
            );
            resource::list(client, &label, ui, &NOUN, &path, COLUMNS)
        }
        Command::Metrics { mut target, window } => {
            crate::metrics::container(&OWNER, &mut target, &window, ui)
        }
        Command::Traffic { mut target, range } => {
            crate::metrics::traffic(&OWNER, &mut target, range, ui)
        }
        Command::Exec {
            mut target,
            place,
            command,
        } => crate::exec::run(&OWNER, &mut target, &command, place.fields(), ui),
        Command::Get(mut t) => {
            let (client, label) = t.connect(&OWNER)?;
            let path = format!("/applications/{}", t.uuid);
            resource::show(client, &label, ui, &NOUN, &path, FIELDS)
        }
        Command::Update(update) => {
            let Update {
                mut target,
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
                crate::needs("app update", "a value to change");
            }
            let message = format!("Updated application {}.", target.uuid);
            target.send(ui, (Method::PATCH, "", Some(map)), &message)?;
            Ok(())
        }
        Command::Delete {
            mut target,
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
            target.send(ui, (Method::DELETE, &suffix, None), &message)?;
            Ok(())
        }
        Command::Create(command) => create::run(command, ui),
        Command::Lifecycle(command) => lifecycle(command, ui),
        Command::Relocate(command) => crate::relocate::run(&OWNER, command, ui),
        Command::Env(command) => crate::envs::run(&OWNER, command, ui),
        Command::Storage(command) => crate::storage::run(&OWNER, command, ui),
        Command::Tag(command) => crate::tags::run(&OWNER, command, ui),
        Command::Task(command) => crate::tasks::run(&OWNER, command, ui),
        Command::RunStorageBackup {
            mut target,
            storage,
        } => crate::storage::run_backup(&OWNER, &mut target, &storage, ui),
        Command::Previews(command) => previews::run(command, ui),
        Command::Deployments(command) => crate::deploy::run_app(command, ui),
        Command::SecretManager(command) => crate::secrets::run(&OWNER, command, ui),
        Command::Rollback(command) => rollback(command, ui),
        Command::Destinations(command) => destinations(command, ui),
    }
}

fn lifecycle(command: Lifecycle, ui: Ui) -> Result<()> {
    match command {
        Lifecycle::Start {
            mut target,
            force,
            instant_deploy,
            wait,
        } => {
            let suffix = format!(
                "/start{}",
                query(&[
                    ("force=true", force),
                    ("instant_deploy=true", instant_deploy)
                ])
            );
            let message = format!("Deploying application {}.", target.uuid);
            let answer = target.send(ui, (Method::POST, &suffix, None), &message)?;
            print_uuid(ui, &answer["deployment_uuid"], "The deployment");
            wait_for(&mut target, ui, &answer, &wait)
        }
        Lifecycle::Stop {
            mut target,
            no_docker_cleanup,
        } => {
            let suffix = format!(
                "/stop{}",
                query(&[("docker_cleanup=false", no_docker_cleanup)])
            );
            let message = format!("Stopping application {}.", target.uuid);
            target.send(ui, (Method::POST, &suffix, None), &message)?;
            Ok(())
        }
        Lifecycle::Restart { mut target, wait } => {
            let message = format!("Restarting application {}.", target.uuid);
            let answer = target.send(ui, (Method::POST, "/restart", None), &message)?;
            print_uuid(ui, &answer["deployment_uuid"], "The deployment");
            wait_for(&mut target, ui, &answer, &wait)
        }
        Lifecycle::Logs {
            mut target,
            lines,
            follow,
            show_timestamps,
            service,
        } => {
            let (client, label) = target.connect(&OWNER)?;
            let mut path = format!("/applications/{}/logs?lines={lines}", target.uuid);
            if show_timestamps {
                path.push_str("&show_timestamps=true");
            }
            if let Some(service) = service {
                path = format!("{path}&service_name={}", resource::encode(&service));
            }
            logs(&client, &label, ui, &path, follow).map_err(|e| {
                // A failed build is the usual reason, and its log is elsewhere.
                if e.next_step() != Some("Application is not running.") {
                    return e;
                }
                crate::error::Error::api(e.message()).hint(format!(
                    "The application isn't running. See its last build log with: coolify app deployments logs {}",
                    target.uuid
                ))
            })
        }
    }
}

/// `--wait` of `app start` and `app restart`: the deployment in `answer`.
fn wait_for(target: &mut Target, ui: Ui, answer: &Value, wait: &crate::deploy::Wait) -> Result<()> {
    let Some(deployment) = answer["deployment_uuid"].as_str() else {
        return Ok(());
    };
    let (client, label) = target.connect(&OWNER)?;
    let deployments = [(deployment.to_owned(), target.uuid.clone())];
    wait.run(&client, &label, ui, &deployments)
}

fn rollback(command: Rollback, ui: Ui) -> Result<()> {
    match command {
        Rollback::Images(mut t) => {
            let (client, label) = t.connect(&OWNER)?;
            let message = format!("Looking up images on {label}…");
            let path = format!("/applications/{}/rollback-images", t.uuid);
            let value = resource::fetch(client, ui, &message, path)?;
            if ui.json() {
                outln!("{value}");
                return Ok(());
            }
            let images = value["images"]
                .as_array()
                .ok_or_else(|| crate::resource::unreadable(&label))?;
            resource::table(
                ui,
                &label,
                &Noun("image", "images"),
                images,
                ROLLBACK_COLUMNS,
            );
            Ok(())
        }
        Rollback::Run { mut target, commit } => {
            let mut map = Map::new();
            put(&mut map, "commit", Some(&commit));
            let message = format!("Rolling application {} back to {commit}.", target.uuid);
            let answer = target.send(ui, (Method::POST, "/rollback", Some(map)), &message)?;
            print_uuid(ui, &answer["deployment_uuid"], "The deployment");
            Ok(())
        }
    }
}

fn destinations(command: Destinations, ui: Ui) -> Result<()> {
    match command {
        Destinations::List(mut t) => {
            let (client, label) = t.connect(&OWNER)?;
            let message = format!("Looking up destinations on {label}…");
            let path = format!("/applications/{}/destinations", t.uuid);
            let value = resource::fetch(client, ui, &message, path)?;
            if ui.json() {
                outln!("{value}");
                return Ok(());
            }
            let items = value
                .as_array()
                .ok_or_else(|| crate::resource::unreadable(&label))?;
            resource::auto_table(ui, &label, &Noun("destination", "destinations"), items);
            Ok(())
        }
        Destinations::Add {
            mut target,
            destination,
        } => {
            let mut map = Map::new();
            put(&mut map, "destination_uuid", Some(&destination));
            let message = format!(
                "Application {} also deploys to destination {destination} now.",
                target.uuid
            );
            target.send(ui, (Method::POST, "/destinations", Some(map)), &message)?;
            Ok(())
        }
        Destinations::Deploy {
            mut target,
            destination,
            force,
            wait,
        } => {
            let suffix = format!(
                "/destinations/{destination}/deploy{}",
                query(&[("force=true", force)])
            );
            let message = format!(
                "Deploying application {} to destination {destination}.",
                target.uuid
            );
            let answer = target.send(ui, (Method::POST, &suffix, None), &message)?;
            print_uuid(ui, &answer["deployment_uuid"], "The deployment");
            wait_for(&mut target, ui, &answer, &wait)
        }
        Destinations::Remove {
            mut target,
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
            target.send(ui, (Method::DELETE, &suffix, None), &message)?;
            Ok(())
        }
    }
}

pub(crate) use crate::resource::print_uuid;

/// Prints the logs at `path`, and with `follow`, the new lines every two
/// seconds until Ctrl+C.
pub(crate) fn logs(client: &Client, label: &str, ui: Ui, path: &str, follow: bool) -> Result<()> {
    let fetch = |client: Client| -> Result<String> {
        let path = path.to_owned();
        let value: Value = ui.check(&format!("Reading the logs on {label}…"), move || {
            client.get(&path)
        })?;
        if ui.json() && !follow {
            outln!("{value}");
            return Ok(String::new());
        }
        value["logs"]
            .as_str()
            .map(str::to_owned)
            .ok_or_else(|| crate::resource::unreadable(label))
    };
    let mut last = fetch(client.clone())?;
    if ui.json() && !follow {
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

/// Prints log text without what can control a terminal: see `clean`. The
/// output of a pipe often ends at a terminal too (`… | grep error`), so
/// this is the same on a pipe. `--format json` has the text as it is.
pub(crate) fn print_logs(text: &str) {
    if text.is_empty() {
        return;
    }
    crate::ui::write_text(&clean(text));
    if !text.ends_with('\n') {
        crate::ui::write_text("\n");
    }
}

/// Log text without escape sequences (colors, cursor moves) and without
/// any other control character, except new lines and tabs.
///
/// A sequence is the escape character and `[` (or the 8-bit form), its
/// parameters, and one last character. Only those are taken out as a
/// whole, so `\x1b[31m` leaves nothing behind. Of every other control
/// character only the character goes: no text of a log line is hidden.
pub(crate) fn clean(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        let sequence = c == '\u{9b}' || (c == '\u{1b}' && chars.next_if_eq(&'[').is_some());
        if sequence {
            while chars.next_if(|c| matches!(c, ' '..='?')).is_some() {}
            chars.next_if(|c| matches!(c, '@'..='~'));
        } else if !c.is_control() || matches!(c, '\n' | '\t') {
            out.push(c);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::{COLUMNS, FIELDS, clean, new_lines};
    use crate::resource::encode;
    use serde_json::Value;

    #[test]
    fn log_text_loses_what_controls_a_terminal() {
        // Colors and cursor moves go as a whole, in both forms.
        assert_eq!(
            clean("\u{1b}[31mred\u{1b}[0m and \u{1b}[1;32mgreen"),
            "red and green"
        );
        assert_eq!(clean("a\u{1b}[2Jb\u{1b}[?25lc\u{9b}31md"), "abcd");
        // Other control characters go alone: the text after them stays.
        assert_eq!(clean("\u{1b}]0;title\u{7}x\u{90}y\rz\u{7f}"), "]0;titlexyz");
        // A sequence that is cut off takes nothing that is not its own.
        assert_eq!(clean("end\u{1b}["), "end");
        assert_eq!(clean("\u{1b}[31\nnext"), "\nnext");
        assert_eq!(clean("\u{1b}"), "");
        // New lines, tabs, and every other text stay.
        assert_eq!(
            clean("a\tb\n[31m] ünï 😀 \u{2029}\n"),
            "a\tb\n[31m] ünï 😀 \u{2029}\n"
        );
    }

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
        let spec: Value = crate::openapi();
        let app = &spec["components"]["schemas"]["Application"]["properties"];
        for c in COLUMNS.iter().chain(FIELDS) {
            assert!(!app[c.key].is_null(), "Application has no {}", c.key);
        }
    }
}

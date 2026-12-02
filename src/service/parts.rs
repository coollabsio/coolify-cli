//! The applications (containers) and databases inside a service:
//! `coolify service application` and `coolify service database`.

use crate::{
    app::{flags::Extra, lines, logs},
    error::Result,
    resource::{self, Column, Noun, Target, col, put},
    ui::Ui,
};
use clap::{Args, Subcommand, ValueEnum};
use serde::Serialize;
use serde_json::{Map, Value};
use ureq::http::Method;

/// Which part of a service.
pub struct Kind {
    path: &'static str,
    noun: Noun,
    command: &'static str,
    /// The columns of `list`; `--format json` has all fields.
    columns: &'static [Column],
    /// The fields of `get`.
    fields: &'static [Column],
}

pub const APPLICATIONS: &Kind = &Kind {
    path: "applications",
    noun: Noun("application", "applications"),
    command: "service application",
    columns: &[
        col("UUID", "uuid"),
        col("NAME", "name"),
        col("IMAGE", "image"),
        col("STATUS", "status"),
        col("DOMAINS", "fqdn"),
    ],
    fields: &[
        col("UUID", "uuid"),
        col("Name", "name"),
        col("Description", "description"),
        col("Image", "image"),
        col("Status", "status"),
        col("Domains", "fqdn"),
        col("Ports", "ports"),
        col("Created", "created_at"),
    ],
};

pub const DATABASES: &Kind = &Kind {
    path: "databases",
    noun: Noun("database", "databases"),
    command: "service database",
    columns: &[
        col("UUID", "uuid"),
        col("NAME", "name"),
        col("IMAGE", "image"),
        col("STATUS", "status"),
        col("PUBLIC", "is_public"),
    ],
    fields: &[
        col("UUID", "uuid"),
        col("Name", "name"),
        col("Description", "description"),
        col("Image", "image"),
        col("Status", "status"),
        col("Public", "is_public"),
        col("Public port", "public_port"),
        col("Created", "created_at"),
    ],
};

/// The commands that applications and databases of a service share.
#[derive(Subcommand)]
pub enum Part {
    /// List them.
    List(Target),
    /// Show one.
    Get {
        #[command(flatten)]
        target: Target,
        /// The application or database of the service, from `list`.
        #[arg(value_parser = resource::uuid)]
        part: String,
    },
    /// Show the logs of one.
    Logs {
        #[command(flatten)]
        target: Target,
        /// The application or database of the service, from `list`.
        #[arg(value_parser = resource::uuid)]
        part: String,
        /// How many lines from the end, or `all`.
        #[arg(long, short = 'n', alias = "tail", default_value = "100", value_parser = lines, allow_hyphen_values = true)]
        lines: String,
        /// Keep showing new lines until Ctrl+C.
        #[arg(long, short)]
        follow: bool,
    },
    /// Start or redeploy one.
    Start {
        #[command(flatten)]
        target: Target,
        /// The application or database of the service, from `list`.
        #[arg(value_parser = resource::uuid)]
        part: String,
        /// Rebuild it.
        #[arg(long)]
        force: bool,
        /// Pull the latest image first.
        #[arg(long)]
        latest: bool,
    },
    /// Restart one.
    Restart {
        #[command(flatten)]
        target: Target,
        /// The application or database of the service, from `list`.
        #[arg(value_parser = resource::uuid)]
        part: String,
    },
    /// Stop one.
    Stop {
        #[command(flatten)]
        target: Target,
        /// The application or database of the service, from `list`.
        #[arg(value_parser = resource::uuid)]
        part: String,
    },
}

#[derive(Subcommand)]
pub enum Application {
    #[command(flatten)]
    Common(Part),
    /// Change an application of a service. Only the given values change.
    Update(Box<ApplicationUpdate>),
}

#[derive(Subcommand)]
pub enum Database {
    #[command(flatten)]
    Common(Part),
    /// Change a database of a service. Only the given values change.
    Update(Box<DatabaseUpdate>),
    /// Restore a backup into a database of a service.
    #[command(subcommand)]
    Import(crate::database::imports::ServiceImport),
}

#[derive(Clone, Copy, ValueEnum, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Redirect {
    /// Keep both.
    Both,
    /// Send non-www to www.
    Www,
    /// Send www to non-www.
    NonWww,
}

#[derive(Args)]
pub struct ApplicationUpdate {
    #[command(flatten)]
    target: Target,
    /// The application or database of the service, from `list`.
    #[arg(value_parser = resource::uuid)]
    part: String,
    /// The public URLs, comma-separated.
    #[arg(long)]
    url: Option<String>,
    /// The name that Coolify shows.
    #[arg(long)]
    human_name: Option<String>,
    /// The new description.
    #[arg(long)]
    description: Option<String>,
    /// The container image.
    #[arg(long)]
    image: Option<String>,
    /// Leave it out of the service status.
    #[arg(long, num_args = 0..=1, default_missing_value = "true", require_equals = true, value_name = "BOOL")]
    exclude_from_status: Option<bool>,
    /// The log drain.
    #[arg(long, num_args = 0..=1, default_missing_value = "true", require_equals = true, value_name = "BOOL")]
    log_drain_enabled: Option<bool>,
    /// Gzip compression.
    #[arg(long, num_args = 0..=1, default_missing_value = "true", require_equals = true, value_name = "BOOL")]
    gzip_enabled: Option<bool>,
    /// Strip the path prefix.
    #[arg(long, num_args = 0..=1, default_missing_value = "true", require_equals = true, value_name = "BOOL")]
    stripprefix_enabled: Option<bool>,
    /// Redirect HTTP to HTTPS.
    #[arg(long, num_args = 0..=1, default_missing_value = "true", require_equals = true, value_name = "BOOL")]
    force_https_enabled: Option<bool>,
    /// How to treat www and non-www domains.
    #[arg(long, value_enum)]
    redirect: Option<Redirect>,
    /// How often a crashed container restarts (0: no limit).
    #[arg(long)]
    max_restart_count: Option<u32>,
    /// Save the URLs even when another resource uses them.
    #[arg(long)]
    force_domain_override: bool,
    #[command(flatten)]
    extra: Extra,
}

#[derive(Args)]
pub struct DatabaseUpdate {
    #[command(flatten)]
    target: Target,
    /// The application or database of the service, from `list`.
    #[arg(value_parser = resource::uuid)]
    part: String,
    /// The name that Coolify shows.
    #[arg(long)]
    human_name: Option<String>,
    /// The new description.
    #[arg(long)]
    description: Option<String>,
    /// The container image.
    #[arg(long)]
    image: Option<String>,
    /// Leave it out of the service status.
    #[arg(long, num_args = 0..=1, default_missing_value = "true", require_equals = true, value_name = "BOOL")]
    exclude_from_status: Option<bool>,
    /// The log drain.
    #[arg(long, num_args = 0..=1, default_missing_value = "true", require_equals = true, value_name = "BOOL")]
    log_drain_enabled: Option<bool>,
    /// Reach the database from the internet.
    #[arg(long, num_args = 0..=1, default_missing_value = "true", require_equals = true, value_name = "BOOL")]
    public: Option<bool>,
    /// The public port.
    #[arg(long)]
    public_port: Option<u16>,
    /// The timeout of the public proxy, in seconds.
    #[arg(long)]
    public_port_timeout: Option<u32>,
    #[command(flatten)]
    extra: Extra,
}

pub fn application(command: Application, ui: Ui) -> Result<()> {
    match command {
        Application::Common(part) => run(APPLICATIONS, part, ui),
        Application::Update(mut args) => {
            let mut body = Map::new();
            args.extra.put(&mut body)?;
            put(&mut body, "url", args.url.as_ref());
            put(&mut body, "human_name", args.human_name.as_ref());
            put(&mut body, "description", args.description.as_ref());
            put(&mut body, "image", args.image.as_ref());
            put(&mut body, "exclude_from_status", args.exclude_from_status);
            put(&mut body, "is_log_drain_enabled", args.log_drain_enabled);
            put(&mut body, "is_gzip_enabled", args.gzip_enabled);
            put(
                &mut body,
                "is_stripprefix_enabled",
                args.stripprefix_enabled,
            );
            put(
                &mut body,
                "is_force_https_enabled",
                args.force_https_enabled,
            );
            put(&mut body, "redirect", args.redirect);
            put(&mut body, "max_restart_count", args.max_restart_count);
            let query = if args.force_domain_override {
                "?force_domain_override=true"
            } else {
                ""
            };
            update(APPLICATIONS, &mut args.target, &args.part, body, query, ui)
        }
    }
}

pub fn database(command: Database, ui: Ui) -> Result<()> {
    match command {
        Database::Common(part) => run(DATABASES, part, ui),
        Database::Import(command) => crate::database::imports::run_service(command, ui),
        Database::Update(mut args) => {
            let mut body = Map::new();
            args.extra.put(&mut body)?;
            put(&mut body, "human_name", args.human_name.as_ref());
            put(&mut body, "description", args.description.as_ref());
            put(&mut body, "image", args.image.as_ref());
            put(&mut body, "exclude_from_status", args.exclude_from_status);
            put(&mut body, "is_log_drain_enabled", args.log_drain_enabled);
            put(&mut body, "is_public", args.public);
            put(&mut body, "public_port", args.public_port);
            put(&mut body, "public_port_timeout", args.public_port_timeout);
            update(DATABASES, &mut args.target, &args.part, body, "", ui)
        }
    }
}

fn update(
    kind: &Kind,
    target: &mut Target,
    part: &str,
    body: Map<String, Value>,
    query: &str,
    ui: Ui,
) -> Result<()> {
    if body.is_empty() {
        crate::needs(&format!("{} update", kind.command), "a value to change");
    }
    let (client, label) = target.connect(&super::OWNER)?;
    let path = format!("/services/{}/{}/{part}{query}", target.uuid, kind.path);
    let message = format!("Updated {} {part}.", kind.noun.0);
    let request = (Method::PATCH, path, Some(Value::Object(body)));
    resource::change(client, &label, ui, request, &message)?;
    Ok(())
}

fn run(kind: &Kind, command: Part, ui: Ui) -> Result<()> {
    let base = |target: &Target| format!("/services/{}/{}", target.uuid, kind.path);
    let action = |target: &mut Target, part: &str, suffix: &str, verb: &str| -> Result<()> {
        let (client, label) = target.connect(&super::OWNER)?;
        let path = format!("{}/{part}/{suffix}", base(target));
        let message = format!("{verb} {} {part}.", kind.noun.0);
        resource::change(client, &label, ui, (Method::POST, path, None), &message)?;
        Ok(())
    };
    match command {
        Part::List(mut target) => {
            let (client, label) = target.connect(&super::OWNER)?;
            let path = base(&target);
            resource::list(client, &label, ui, &kind.noun, &path, kind.columns)
        }
        Part::Get { mut target, part } => {
            let (client, label) = target.connect(&super::OWNER)?;
            let path = format!("{}/{part}", base(&target));
            resource::show(client, &label, ui, &kind.noun, &path, kind.fields)
        }
        Part::Logs {
            mut target,
            part,
            lines,
            follow,
        } => {
            let (client, label) = target.connect(&super::OWNER)?;
            let path = format!("{}/{part}/logs?lines={lines}", base(&target));
            logs(&client, &label, ui, &path, follow)
        }
        Part::Start {
            mut target,
            part,
            force,
            latest,
        } => {
            let query: Vec<&str> = [
                force.then_some("force=true"),
                latest.then_some("latest=true"),
            ]
            .into_iter()
            .flatten()
            .collect();
            let suffix = if query.is_empty() {
                "start".to_owned()
            } else {
                format!("start?{}", query.join("&"))
            };
            action(&mut target, &part, &suffix, "Starting")
        }
        Part::Restart { mut target, part } => action(&mut target, &part, "restart", "Restarting"),
        Part::Stop { mut target, part } => action(&mut target, &part, "stop", "Stopping"),
    }
}

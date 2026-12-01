//! The smaller areas: `notification`, `settings`, `audit`, `mcp`,
//! `vulnerabilities`, and `dns`.

use crate::{
    ApiArgs,
    error::{Error, Result},
    resource::{self, Column, Noun, col, put},
    ui::Ui,
};
use clap::{Args, Subcommand, ValueEnum};
use serde_json::{Map, Value};
use ureq::http::Method;

#[derive(Clone, Copy, ValueEnum)]
pub enum Channel {
    Email,
    Discord,
    Slack,
    Telegram,
    Pushover,
    Webhook,
}

impl Channel {
    fn name(self) -> &'static str {
        match self {
            Self::Email => "email",
            Self::Discord => "discord",
            Self::Slack => "slack",
            Self::Telegram => "telegram",
            Self::Pushover => "pushover",
            Self::Webhook => "webhook",
        }
    }
}

/// A resource kind, for commands that work on all three.
#[derive(Clone, Copy, ValueEnum)]
pub enum Kind {
    #[value(alias = "application")]
    App,
    Service,
    #[value(alias = "db")]
    Database,
}

impl Kind {
    fn path(self) -> &'static str {
        match self {
            Self::App => "applications",
            Self::Service => "services",
            Self::Database => "databases",
        }
    }
}

/// The columns of the audit log; `--format json` has all fields.
const AUDIT_COLUMNS: &[Column] = &[
    col("ID", "id"),
    col("TIME", "created_at"),
    col("EVENT", "event"),
    col("ACTOR", "actor_name"),
    col("RESOURCE", "resource_name"),
    col("DESCRIPTION", "description"),
];

/// Prints `value[key]` as a table: with `columns`, or with columns from
/// the data.
fn print_items(
    value: &Value,
    key: &str,
    (ui, label, json): (Ui, &str, bool),
    noun: &Noun,
    columns: Option<&[Column]>,
) -> Result<()> {
    if json {
        outln!("{value}");
        return Ok(());
    }
    let items = value[key]
        .as_array()
        .ok_or_else(|| Error::api(format!("{label} sent an answer this CLI can't read.")))?;
    match columns {
        Some(columns) => resource::table(ui, label, noun, items, columns),
        None => resource::auto_table(ui, label, noun, items),
    }
    Ok(())
}

fn patch_json(
    api: &ApiArgs,
    path: String,
    fields: &str,
    message: &str,
    ui: Ui,
    json: bool,
) -> Result<()> {
    let body = resource::json_object(fields)?;
    let (client, label) = crate::client(api)?;
    resource::change(
        client,
        &label,
        ui,
        json,
        (Method::PATCH, path, Some(Value::Object(body))),
        message,
    )?;
    Ok(())
}

// Notifications and settings ---------------------------------------------

#[derive(Subcommand)]
pub enum Notification {
    /// Show the settings of a notification channel. Secrets show with -s.
    Get {
        #[arg(value_enum)]
        channel: Channel,
        #[command(flatten)]
        api: ApiArgs,
    },
    /// Change the settings of a notification channel with a JSON object of
    /// the fields to change.
    #[command(after_help = "\
Example:
  coolify notification update discord --json '{\"discord_enabled\": true}'
Pass `--json -` and pipe the JSON in when it holds a secret.")]
    Update {
        #[arg(value_enum)]
        channel: Channel,
        /// The fields to change, or `-` to read them from stdin.
        #[arg(long)]
        json: String,
        #[command(flatten)]
        api: ApiArgs,
    },
}

pub fn notification(command: Notification, ui: Ui, json: bool) -> Result<()> {
    match command {
        Notification::Get { channel, api } => {
            let (client, label) = crate::client(&api)?;
            let title = format!("{} notification settings", channel.name());
            resource::show_all(
                client,
                &label,
                ui,
                json,
                &title,
                &format!("/notifications/{}", channel.name()),
            )
        }
        Notification::Update {
            channel,
            json: fields,
            api,
        } => {
            let message = format!("Updated the {} notification settings.", channel.name());
            patch_json(
                &api,
                format!("/notifications/{}", channel.name()),
                &fields,
                &message,
                ui,
                json,
            )
        }
    }
}

#[derive(Subcommand)]
pub enum Settings {
    /// The instance's email settings (SMTP and Resend).
    #[command(subcommand)]
    Email(Email),
}

#[derive(Subcommand)]
pub enum Email {
    /// Show the email settings. Secrets show with -s.
    Get(ApiArgs),
    /// Change the email settings with a JSON object of the fields to change.
    Update {
        /// The fields to change, or `-` to read them from stdin.
        #[arg(long)]
        json: String,
        #[command(flatten)]
        api: ApiArgs,
    },
}

pub fn settings(command: Settings, ui: Ui, json: bool) -> Result<()> {
    let Settings::Email(command) = command;
    match command {
        Email::Get(api) => {
            let (client, label) = crate::client(&api)?;
            resource::show_all(
                client,
                &label,
                ui,
                json,
                "email settings",
                "/settings/email",
            )
        }
        Email::Update { json: fields, api } => patch_json(
            &api,
            "/settings/email".to_owned(),
            &fields,
            "Updated the email settings.",
            ui,
            json,
        ),
    }
}

// Audit, MCP -------------------------------------------------------------

#[derive(Clone, Copy, ValueEnum)]
pub enum Source {
    All,
    Ui,
    Api,
    Mcp,
    Webhook,
    System,
    Scheduler,
}

#[derive(Subcommand)]
pub enum Audit {
    /// List the team's audit events, newest first.
    List {
        /// Events per page (1 to 100).
        #[arg(long)]
        per_page: Option<u32>,
        #[arg(long)]
        page: Option<u32>,
        /// Search text.
        #[arg(long)]
        search: Option<String>,
        /// Only this action, for example created or deleted.
        #[arg(long)]
        action: Option<String>,
        /// Only events from this source.
        #[arg(long, value_enum)]
        source: Option<Source>,
        #[command(flatten)]
        api: ApiArgs,
    },
}

pub fn audit(command: Audit, ui: Ui, json: bool) -> Result<()> {
    let Audit::List {
        per_page,
        page,
        search,
        action,
        source,
        api,
    } = command;
    let source = source
        .and_then(|s| s.to_possible_value())
        .map(|v| v.get_name().to_owned());
    let query: Vec<String> = [
        per_page.map(|n| format!("per_page={n}")),
        page.map(|n| format!("page={n}")),
        search.map(|s| format!("search={}", resource::encode(&s))),
        action.map(|s| format!("action={}", resource::encode(&s))),
        source.map(|s| format!("source={s}")),
    ]
    .into_iter()
    .flatten()
    .collect();
    let path = if query.is_empty() {
        "/audit-events".to_owned()
    } else {
        format!("/audit-events?{}", query.join("&"))
    };
    let (client, label) = crate::client(&api)?;
    let value = resource::fetch(
        client,
        ui,
        &format!("Looking up audit events on {label}…"),
        path,
    )?;
    let noun = Noun("event", "events");
    print_items(
        &value,
        "data",
        (ui, &label, json),
        &noun,
        Some(AUDIT_COLUMNS),
    )?;
    if !json
        && ui.rich()
        && let (Some(page), Some(last)) =
            (value["current_page"].as_u64(), value["last_page"].as_u64())
    {
        ui.note(&format!("Page {page} of {last}."));
    }
    Ok(())
}

#[derive(Subcommand)]
pub enum Mcp {
    /// Turn on the MCP server of the instance (at /mcp).
    Enable(ApiArgs),
    /// Turn off the MCP server of the instance.
    Disable(ApiArgs),
}

pub fn mcp(command: Mcp, ui: Ui, json: bool) -> Result<()> {
    let (api, path, message) = match command {
        Mcp::Enable(api) => (api, "/mcp/enable", "Turned on the MCP server."),
        Mcp::Disable(api) => (api, "/mcp/disable", "Turned off the MCP server."),
    };
    let (client, label) = crate::client(&api)?;
    resource::change(
        client,
        &label,
        ui,
        json,
        (Method::POST, path.to_owned(), None),
        message,
    )?;
    Ok(())
}

// Vulnerabilities --------------------------------------------------------

#[derive(Subcommand)]
pub enum Vulnerabilities {
    /// List the security status of every resource from image scanning.
    List {
        /// Only resources with this status.
        #[arg(long)]
        status: Option<String>,
        #[command(flatten)]
        api: ApiArgs,
    },
    /// Show the vulnerabilities of an application, service, or database.
    Show {
        #[arg(value_enum)]
        kind: Kind,
        #[arg(value_parser = resource::uuid)]
        uuid: String,
        /// Only findings in this state.
        #[arg(long)]
        state: Option<String>,
        /// Only findings of this severity, for example critical.
        #[arg(long)]
        severity: Option<String>,
        /// Only findings in this image.
        #[arg(long)]
        image: Option<String>,
        #[arg(long)]
        search: Option<String>,
        #[arg(long)]
        page: Option<u32>,
        #[arg(long)]
        per_page: Option<u32>,
        #[command(flatten)]
        api: ApiArgs,
    },
}

pub fn vulnerabilities(command: Vulnerabilities, ui: Ui, json: bool) -> Result<()> {
    match command {
        Vulnerabilities::List { status, api } => {
            let path = status.map_or_else(
                || "/vulnerabilities".to_owned(),
                |s| format!("/vulnerabilities?status={}", resource::encode(&s)),
            );
            let (client, label) = crate::client(&api)?;
            let value = resource::fetch(
                client,
                ui,
                &format!("Looking up security status on {label}…"),
                path,
            )?;
            let noun = Noun("resource", "resources");
            print_items(&value, "resources", (ui, &label, json), &noun, None)
        }
        Vulnerabilities::Show {
            kind,
            uuid,
            state,
            severity,
            image,
            search,
            page,
            per_page,
            api,
        } => {
            let query: Vec<String> = [
                state.map(|s| format!("state={}", resource::encode(&s))),
                severity.map(|s| format!("severity={}", resource::encode(&s))),
                image.map(|s| format!("image={}", resource::encode(&s))),
                search.map(|s| format!("search={}", resource::encode(&s))),
                page.map(|n| format!("page={n}")),
                per_page.map(|n| format!("per_page={n}")),
            ]
            .into_iter()
            .flatten()
            .collect();
            let mut path = format!("/{}/{uuid}/vulnerabilities", kind.path());
            if !query.is_empty() {
                path = format!("{path}?{}", query.join("&"));
            }
            let (client, label) = crate::client(&api)?;
            let value = resource::fetch(
                client,
                ui,
                &format!("Looking up vulnerabilities on {label}…"),
                path,
            )?;
            let noun = Noun("finding", "findings");
            print_items(&value, "findings", (ui, &label, json), &noun, None)
        }
    }
}

// DNS --------------------------------------------------------------------

#[derive(Clone, Copy, ValueEnum)]
pub enum Owner {
    #[value(alias = "application")]
    App,
    Service,
}

impl Owner {
    fn path(self) -> &'static str {
        match self {
            Self::App => "applications",
            Self::Service => "services",
        }
    }
}

/// A DNS record of a domain of an application or service.
#[derive(Args)]
pub struct Record {
    #[arg(value_enum)]
    owner: Owner,
    #[arg(value_parser = resource::uuid)]
    uuid: String,
    #[arg(long)]
    hostname: String,
    /// The Cloudflare integration token to use.
    #[arg(long, value_parser = resource::uuid)]
    integration_token: Option<String>,
    /// The address to point to, instead of the server's.
    #[arg(long)]
    address: Option<String>,
    #[command(flatten)]
    api: ApiArgs,
}

impl Record {
    fn body(&self) -> Map<String, Value> {
        let mut body = Map::new();
        put(&mut body, "hostname", Some(&self.hostname));
        put(
            &mut body,
            "integration_token_uuid",
            self.integration_token.as_ref(),
        );
        put(&mut body, "address", self.address.as_ref());
        body
    }
}

#[derive(Subcommand)]
pub enum Dns {
    /// List the DNS zones that the team's Cloudflare tokens can reach.
    Zones(ApiArgs),
    /// Show the DNS records of the domains of an application or service.
    Get {
        #[arg(value_enum)]
        owner: Owner,
        #[arg(value_parser = resource::uuid)]
        uuid: String,
        #[command(flatten)]
        api: ApiArgs,
    },
    /// Create a DNS record at Cloudflare that points a domain to the
    /// server.
    Create(Record),
    /// Point a conflicting record (from a refused create) to the server.
    Replace {
        #[command(flatten)]
        record: Record,
        /// The ID of the record to replace.
        #[arg(long)]
        record_id: String,
        /// The record's current address.
        #[arg(long)]
        current: String,
    },
    /// Release the DNS record of a hostname that is no longer used. It asks
    /// first; --yes skips the question.
    Release {
        #[arg(value_enum)]
        owner: Owner,
        #[arg(value_parser = resource::uuid)]
        uuid: String,
        hostname: String,
        /// Also delete the record at Cloudflare (only if Coolify made it).
        #[arg(long)]
        delete_record: bool,
        /// Don't ask. Needed without a terminal.
        #[arg(long, short)]
        yes: bool,
        #[command(flatten)]
        api: ApiArgs,
    },
}

fn send(
    api: &ApiArgs,
    request: (Method, String, Option<Map<String, Value>>),
    message: &str,
    ui: Ui,
    json: bool,
) -> Result<()> {
    let (method, path, body) = request;
    let (client, label) = crate::client(api)?;
    resource::change(
        client,
        &label,
        ui,
        json,
        (method, path, body.map(Value::Object)),
        message,
    )?;
    Ok(())
}

pub fn dns(command: Dns, ui: Ui, json: bool) -> Result<()> {
    match command {
        Dns::Zones(api) => {
            let (client, label) = crate::client(&api)?;
            let value = resource::fetch(
                client,
                ui,
                &format!("Looking up DNS zones on {label}…"),
                "/dns/zones".into(),
            )?;
            if json {
                outln!("{value}");
                return Ok(());
            }
            let items = value.as_array().map(Vec::as_slice).unwrap_or_default();
            resource::auto_table(ui, &label, &Noun("zone", "zones"), items);
            Ok(())
        }
        Dns::Get { owner, uuid, api } => {
            let (client, label) = crate::client(&api)?;
            resource::show_all(
                client,
                &label,
                ui,
                json,
                "DNS records",
                &format!("/{}/{uuid}/dns", owner.path()),
            )
        }
        Dns::Create(record) => {
            let path = format!("/{}/{}/dns", record.owner.path(), record.uuid);
            let message = format!("Created the DNS record of {}.", record.hostname);
            send(
                &record.api,
                (Method::POST, path, Some(record.body())),
                &message,
                ui,
                json,
            )
        }
        Dns::Replace {
            record,
            record_id,
            current,
        } => {
            let mut body = record.body();
            put(&mut body, "record_id", Some(&record_id));
            put(&mut body, "current", Some(&current));
            let path = format!("/{}/{}/dns/replace", record.owner.path(), record.uuid);
            let message = format!("Replaced the DNS record of {}.", record.hostname);
            send(
                &record.api,
                (Method::POST, path, Some(body)),
                &message,
                ui,
                json,
            )
        }
        Dns::Release {
            owner,
            uuid,
            hostname,
            delete_record,
            yes,
            api,
        } => {
            resource::confirm(
                ui,
                yes,
                "dns release",
                &format!("Release the DNS record of {hostname}?"),
            )?;
            let query = if delete_record {
                "?delete_record=true"
            } else {
                ""
            };
            let path = format!(
                "/{}/{uuid}/dns/{}{query}",
                owner.path(),
                resource::segment(&hostname)?
            );
            send(
                &api,
                (Method::DELETE, path, None),
                &format!("Released the DNS record of {hostname}."),
                ui,
                json,
            )
        }
    }
}

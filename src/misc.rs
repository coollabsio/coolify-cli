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
    /// Coolify v4.8.
    Ntfy,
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
            Self::Ntfy => "ntfy",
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

/// The instance email settings that Coolify saves (the `FIELDS` of its
/// `InstanceEmailSettingsController`).
const EMAIL_FIELDS: &[&str] = &[
    "smtp_enabled",
    "smtp_from_address",
    "smtp_from_name",
    "notification_from_address",
    "notification_from_name",
    "smtp_host",
    "smtp_port",
    "smtp_encryption",
    "smtp_username",
    "smtp_password",
    "smtp_timeout",
    "smtp_ehlo_domain",
    "resend_enabled",
    "resend_api_key",
    "resend_from_address",
    "resend_from_name",
];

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
/// the data. Coolify v4.8 sends the list itself, without the object around
/// it.
fn print_items(
    value: &Value,
    key: &str,
    (ui, label): (Ui, &str),
    noun: &Noun,
    columns: Option<&[Column]>,
) -> Result<()> {
    if ui.json() {
        outln!("{value}");
        return Ok(());
    }
    let items = value
        .as_array()
        .or_else(|| value[key].as_array())
        .ok_or_else(|| crate::resource::unreadable(label))?;
    match columns {
        Some(columns) => resource::table(ui, label, noun, items, columns),
        None => resource::auto_table(ui, label, noun, items),
    }
    Ok(())
}

fn patch_json(api: &ApiArgs, path: String, fields: &str, message: &str, ui: Ui) -> Result<()> {
    let body = resource::json_object(fields)?;
    let (client, label) = crate::client(api)?;
    resource::change(
        client,
        &label,
        ui,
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
        /// The notification channel.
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
        /// The notification channel.
        #[arg(value_enum)]
        channel: Channel,
        /// The fields to change, or `-` to read them from stdin.
        #[arg(long)]
        json: String,
        #[command(flatten)]
        api: ApiArgs,
    },
}

pub fn notification(command: Notification, ui: Ui) -> Result<()> {
    match command {
        Notification::Get { channel, api } => {
            let (client, label) = crate::client(&api)?;
            let title = format!("{} notification settings", channel.name());
            resource::show_all(
                client,
                &label,
                ui,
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

pub fn settings(command: Settings, ui: Ui) -> Result<()> {
    let Settings::Email(command) = command;
    match command {
        Email::Get(api) => {
            let (client, label) = crate::client(&api)?;
            resource::show_all(client, &label, ui, "email settings", "/settings/email")
        }
        Email::Update { json: fields, api } => {
            // Coolify drops a field it doesn't know and still answers 200,
            // so a typing error would look like a saved setting.
            let body = resource::json_object(&fields)?;
            if let Some(unknown) = body.keys().find(|k| !EMAIL_FIELDS.contains(&k.as_str())) {
                return Err(Error::config(format!("{unknown} isn't an email setting."))
                    .hint(format!("The settings are: {}.", EMAIL_FIELDS.join(", "))));
            }
            let (client, label) = crate::client(&api)?;
            let request = (
                Method::PATCH,
                "/settings/email".to_owned(),
                Some(Value::Object(body)),
            );
            resource::change(client, &label, ui, request, "Updated the email settings.")?;
            Ok(())
        }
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
        /// The page, from 1.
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

pub fn audit(command: Audit, ui: Ui) -> Result<()> {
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
    print_items(&value, "data", (ui, &label), &noun, Some(AUDIT_COLUMNS))?;
    if !ui.json()
        && ui.rich()
        && let (Some(page), Some(last)) =
            (value["current_page"].as_u64(), value["last_page"].as_u64())
    {
        ui.note(&format!("Page {page} of {last}."));
    }
    // Coolify v4.8 sends one page of 25 events, without the page count.
    if !ui.json()
        && let Some(events) = value.as_array()
        && events.len() >= per_page.map_or(25, |n| n as usize)
    {
        ui.note(&format!(
            "Page {}; --page {} shows more.",
            page.unwrap_or(1),
            page.unwrap_or(1) + 1
        ));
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

pub fn mcp(command: Mcp, ui: Ui) -> Result<()> {
    let (api, path, message) = match command {
        Mcp::Enable(api) => (api, "/mcp/enable", "Turned on the MCP server."),
        Mcp::Disable(api) => (api, "/mcp/disable", "Turned off the MCP server."),
    };
    let (client, label) = crate::client(&api)?;
    resource::change(
        client,
        &label,
        ui,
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
        /// The kind of resource.
        #[arg(value_enum)]
        kind: Kind,
        /// The UUID of the resource.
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
        /// Search text.
        #[arg(long)]
        search: Option<String>,
        /// The page, from 1.
        #[arg(long)]
        page: Option<u32>,
        /// Findings per page.
        #[arg(long)]
        per_page: Option<u32>,
        #[command(flatten)]
        api: ApiArgs,
    },
}

pub fn vulnerabilities(command: Vulnerabilities, ui: Ui) -> Result<()> {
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
            let columns = &[
                col("UUID", "uuid"),
                col("NAME", "name"),
                col("TYPE", "type"),
                col("STATUS", "security.label"),
                col("PROBLEMS", "security.problem_count"),
                col("NEXT STEP", "security.action"),
            ];
            print_items(&value, "resources", (ui, &label), &noun, Some(columns))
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
            let columns = &[
                col("ID", "display_id"),
                col("SEVERITY", "severity"),
                col("PACKAGE", "package"),
                col("VERSION", "version"),
                col("FIXED IN", "fixed_in"),
                col("STATE", "state"),
                col("TITLE", "title"),
            ];
            print_items(&value, "findings", (ui, &label), &noun, Some(columns))?;
            // The list is one page of all findings.
            let page = &value["pagination"];
            if let (false, true, Some(total)) = (ui.json(), ui.rich(), page["total"].as_u64()) {
                ui.note(&format!(
                    "Page {} of {total} findings; --page shows more.",
                    page["page"].as_u64().unwrap_or(1)
                ));
            }
            Ok(())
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
    /// The kind of resource that has the domain.
    #[arg(value_enum)]
    owner: Owner,
    /// The UUID of the application or service.
    #[arg(value_parser = resource::uuid)]
    uuid: String,
    /// The host name of the record, one of the resource's domains, for
    /// example shop.example.com.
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
        /// The kind of resource that has the domain.
        #[arg(value_enum)]
        owner: Owner,
        /// The UUID of the application or service.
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
        /// The kind of resource that has the domain.
        #[arg(value_enum)]
        owner: Owner,
        /// The UUID of the application or service.
        #[arg(value_parser = resource::uuid)]
        uuid: String,
        /// The host name that is no longer used, for example
        /// old.example.com.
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
) -> Result<()> {
    let (method, path, body) = request;
    resource::change_at(api, ui, (method, path, body), message)?;
    Ok(())
}

/// `dns get`: the domains of a resource with their DNS providers and the
/// records that Coolify made.
fn dns_status(owner: &str, uuid: &str, api: &ApiArgs, ui: Ui) -> Result<()> {
    let (client, label) = crate::client(api)?;
    let value = resource::fetch(
        client,
        ui,
        &format!("Looking up the DNS records on {label}…"),
        format!("/{owner}/{uuid}/dns"),
    )?;
    if ui.json() {
        outln!("{value}");
        return Ok(());
    }
    // One row for each domain: who manages its zone, and the
    // records that Coolify made for it.
    let list = |items: &Value, text: &dyn Fn(&Value) -> String| {
        let items = items.as_array().map(Vec::as_slice).unwrap_or_default();
        items.iter().map(text).collect::<Vec<_>>().join(", ")
    };
    let text = |value: &Value| resource::safe(value.as_str().unwrap_or_default());
    let rows: Vec<Vec<String>> = value["hostnames"]
        .as_array()
        .ok_or_else(|| crate::resource::unreadable(&label))?
        .iter()
        .map(|host| {
            vec![
                text(&host["hostname"]),
                list(&host["providers"], &|p| {
                    format!(
                        "{} ({})",
                        text(&p["integration_token_name"]),
                        text(&p["zone"])
                    )
                }),
                list(&host["records"], &|r| {
                    format!("{} {}", text(&r["type"]), text(&r["address"]))
                }),
            ]
        })
        .collect();
    if ui.rich() {
        ui.say(
            crate::ui::Face::Happy,
            &format!("DNS of {owner} {uuid} on {label}."),
        );
    }
    ui.table(&["HOSTNAME", "PROVIDER", "RECORDS"], &rows);
    if let (true, Some(address)) = (ui.rich(), value["default_address"].as_str()) {
        ui.note(&format!("New records point to {address}."));
    }
    Ok(())
}

pub fn dns(command: Dns, ui: Ui) -> Result<()> {
    match command {
        Dns::Zones(api) => {
            let (client, label) = crate::client(&api)?;
            let value = resource::fetch(
                client,
                ui,
                &format!("Looking up DNS zones on {label}…"),
                "/dns/zones".into(),
            )?;
            if ui.json() {
                outln!("{value}");
                return Ok(());
            }
            let items = value.as_array().map(Vec::as_slice).unwrap_or_default();
            resource::auto_table(ui, &label, &Noun("zone", "zones"), items);
            Ok(())
        }
        Dns::Get { owner, uuid, api } => dns_status(owner.path(), &uuid, &api, ui),
        Dns::Create(record) => {
            let path = format!("/{}/{}/dns", record.owner.path(), record.uuid);
            let message = format!("Created the DNS record of {}.", record.hostname);
            send(
                &record.api,
                (Method::POST, path, Some(record.body())),
                &message,
                ui,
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
            send(&record.api, (Method::POST, path, Some(body)), &message, ui)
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
            // Always sent: without it, Coolify deletes the record.
            let query = if delete_record {
                "?delete_record=true"
            } else {
                "?delete_record=false"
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
            )
        }
    }
}

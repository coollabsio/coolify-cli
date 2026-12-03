//! `coolify server`: the servers that Coolify deploys to.

use crate::{
    ApiArgs,
    api::Client,
    error::Result,
    resource::{self, Column, Noun, col, put},
    ui::Ui,
};
use clap::{Args, Subcommand, ValueEnum};
use serde::Serialize;
use serde_json::{Map, Value};
use ureq::http::Method;

const NOUN: Noun = Noun("server", "servers");
pub(crate) const OWNER: resource::Owner = resource::Owner {
    path: "servers",
    command: "server",
};

const COLUMNS: &[Column] = &[
    col("UUID", "uuid"),
    col("NAME", "name"),
    col("IP", "ip"),
    col("USER", "user"),
    col("PORT", "port"),
    col("REACHABLE", "settings.is_reachable"),
    col("USABLE", "settings.is_usable"),
];

const FIELDS: &[Column] = &[
    col("UUID", "uuid"),
    col("Name", "name"),
    col("Description", "description"),
    col("IP", "ip"),
    col("User", "user"),
    col("Port", "port"),
    col("Role", "settings.server_role"),
    col("Proxy", "proxy.type"),
    col("Reachable", "settings.is_reachable"),
    col("Usable", "settings.is_usable"),
    col("Docker", "settings.docker_version"),
    col("Wildcard domain", "settings.wildcard_domain"),
    col("Concurrent builds", "settings.concurrent_builds"),
    col("Deployment timeout", "settings.dynamic_timeout"),
];

const RESOURCE_COLUMNS: &[Column] = &[
    col("UUID", "uuid"),
    col("NAME", "name"),
    col("TYPE", "type"),
    col("STATUS", "status"),
];

const DOMAIN_COLUMNS: &[Column] = &[col("IP", "ip"), col("DOMAINS", "domains")];

#[derive(Clone, Copy, ValueEnum, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    /// Runs deployments.
    Deployment,
    /// Only builds images.
    Build,
    /// Builds and runs deployments.
    Both,
}

#[derive(Clone, Copy, ValueEnum, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Proxy {
    Traefik,
    Caddy,
    None,
}

mod provider;
mod registry;
mod settings;
mod transfer;

/// The UUID of the resource, and where to find it.
pub use crate::resource::Target;

#[derive(Subcommand)]
pub enum Command {
    #[command(flatten)]
    Core(Core),
    /// CPU, memory, disk, network, and load of a server, from Sentinel:
    /// one row for each series. --format json gives the `[unix_ms, value]`
    /// points.
    #[command(after_help = "\
Examples:
  coolify server metrics UUID --minutes 60 --types cpu,memory,disk,network,load
  coolify server metrics UUID --from 2026-11-20T08:00:00Z --to 2026-11-20T09:00:00Z")]
    Metrics {
        #[command(flatten)]
        target: Target,
        #[command(flatten)]
        window: crate::metrics::Window,
        /// The kinds of metrics. Coolify's default is cpu,memory.
        #[arg(long, value_enum, value_delimiter = ',')]
        types: Vec<crate::metrics::Kind>,
    },
    /// Run one shell command on the server over Coolify's SSH, without
    /// input, for at most 10 seconds. The CLI ends with its exit code. The
    /// server needs terminal access on.
    #[command(after_help = "\
Examples:
  coolify server exec UUID -- df -h
  coolify server exec UUID --timeout 5 'docker ps --format {{.Names}}'")]
    Exec {
        #[command(flatten)]
        target: Target,
        #[command(flatten)]
        command: crate::exec::Command,
    },
    /// Docker cleanup: when and what Coolify removes on a server.
    #[command(subcommand)]
    DockerCleanup(settings::DockerCleanup),
    /// Scanning of images for vulnerabilities.
    #[command(subcommand)]
    ImageScanning(settings::ImageScanning),
    /// Where a server sends its logs: New Relic, Axiom, AWS, or a custom
    /// target.
    #[command(subcommand)]
    LogDrains(settings::JsonSettings),
    /// Sentinel: metrics and traffic data from a server.
    #[command(subcommand)]
    Sentinel(settings::JsonSettings),
    /// Whether Coolify reaches a server through a Cloudflare Tunnel.
    #[command(subcommand, alias = "cf-tunnel")]
    CloudflareTunnel(settings::CloudflareTunnel),
    /// The reverse proxy of a server.
    #[command(subcommand)]
    Proxy(settings::Proxy),
    /// Docker registry logins, so deployments can pull private images.
    #[command(subcommand, alias = "registries")]
    Registry(registry::Registry),
    /// The trusted SSH host key of a server.
    #[command(subcommand)]
    HostKey(transfer::HostKey),
    /// Move a server to another Coolify instance. All its secrets go to the
    /// target. It asks first; --yes skips the question.
    #[command(after_help = "\
At a terminal it asks for the target's API token, hidden. Elsewhere, pipe it in:
  printf '%s' \"$TOKEN\" | coolify server migrate UUID --target-url new.example.com --target-token-stdin --yes")]
    Migrate {
        #[command(flatten)]
        target: Target,
        /// The address of the Coolify instance to move to (https).
        #[arg(long)]
        target_url: String,
        /// Read the API token of the target instance from stdin.
        #[arg(long)]
        target_token_stdin: bool,
        /// Don't ask. Needed without a terminal.
        #[arg(long, short)]
        yes: bool,
    },
    /// Moves of servers between Coolify instances.
    #[command(subcommand)]
    Transfer(transfer::Transfer),
    /// The destinations (Docker networks) on a server.
    #[command(subcommand)]
    Destinations(crate::destination::ServerCommand),
    /// Create servers at Hetzner.
    #[command(subcommand)]
    Hetzner(provider::Hetzner),
    /// Create servers at `DigitalOcean`.
    #[command(subcommand, aliases = ["digital-ocean", "do"])]
    Digitalocean(provider::DigitalOcean),
    /// Create servers at Vultr.
    #[command(subcommand)]
    Vultr(provider::Vultr),
    /// Buy a VPS at Hostinger and add it as a server.
    #[command(subcommand)]
    Hostinger(provider::Hostinger),
}

#[derive(Subcommand)]
pub enum Core {
    /// List servers.
    List(ApiArgs),
    /// Show a server.
    Get {
        /// The UUID or the name of the server, from `server list`.
        #[arg(value_name = "UUID", value_parser = resource::name_or_uuid)]
        uuid: String,
        /// Show the resources on the server instead of its details.
        #[arg(long)]
        resources: bool,
        #[command(flatten)]
        api: ApiArgs,
    },
    /// Add a server. Coolify connects to it over SSH with a saved private
    /// key.
    #[command(after_help = "\
Examples:
  coolify server add web-1 203.0.113.7 PRIVATE_KEY_UUID
  coolify server add build-1 203.0.113.8 PRIVATE_KEY_UUID --role build --validate")]
    Add(AddArgs),
    /// Change a server. Only the given values change.
    Update(UpdateArgs),
    /// Remove a server from Coolify. It asks first; --yes skips the
    /// question.
    #[command(alias = "delete")]
    Remove {
        /// The UUID or the name of the server, from `server list`.
        #[arg(value_name = "UUID", value_parser = resource::name_or_uuid)]
        uuid: String,
        /// Also delete the resources on the server.
        #[arg(long)]
        force: bool,
        /// Also delete the server at its cloud provider (Hetzner, Vultr, or
        /// `DigitalOcean`).
        #[arg(long)]
        delete_from_provider: bool,
        /// With --force: delete the resources only from Coolify, and leave
        /// their containers, volumes, and files on the server.
        #[arg(long, requires = "force")]
        keep_resources_on_server: bool,
        /// Remove the key that Coolify connects with from the server's
        /// `authorized_keys` file first. The server must have no resources.
        #[arg(long)]
        remove_ssh_key: bool,
        /// Don't ask. Needed without a terminal.
        #[arg(long, short)]
        yes: bool,
        #[command(flatten)]
        api: ApiArgs,
    },
    /// Check the SSH connection and Docker on a server.
    Validate {
        /// The UUID or the name of the server, from `server list`.
        #[arg(value_name = "UUID", value_parser = resource::name_or_uuid)]
        uuid: String,
        /// Install Docker if it is missing.
        #[arg(long)]
        install: bool,
        #[command(flatten)]
        api: ApiArgs,
    },
    /// List the domains of the resources on a server.
    #[command(alias = "domain")]
    Domains {
        /// The UUID or the name of the server, from `server list`.
        #[arg(value_name = "UUID", value_parser = resource::name_or_uuid)]
        uuid: String,
        #[command(flatten)]
        api: ApiArgs,
    },
}

#[derive(Args)]
pub struct AddArgs {
    /// A name for the server.
    name: String,
    /// The IP address or host name of the server.
    ip: String,
    /// The UUID of the private key that Coolify connects with.
    #[arg(value_parser = resource::uuid)]
    private_key_uuid: String,
    /// The SSH port.
    #[arg(long, default_value_t = 22, value_parser = clap::value_parser!(u16).range(1..))]
    port: u16,
    /// The SSH user.
    #[arg(long, default_value = "root")]
    user: String,
    /// The description.
    #[arg(long)]
    description: Option<String>,
    /// What the server does.
    #[arg(long, value_enum)]
    role: Option<Role>,
    /// The reverse proxy to run on the server.
    #[arg(long, value_enum, ignore_case = true)]
    proxy_type: Option<Proxy>,
    /// Check the connection right after adding it.
    #[arg(long)]
    validate: bool,
    #[command(flatten)]
    api: ApiArgs,
}

#[derive(Args)]
#[command(group(clap::ArgGroup::new("change").required(true).multiple(true).args([
    "name", "description", "ip", "port", "user", "private_key_uuid", "role", "proxy_type",
    "instant_validate", "concurrent_builds", "dynamic_timeout", "deployment_queue_limit",
    "connection_timeout", "disk_usage_notification_threshold", "disk_usage_check_frequency",
    "wildcard_domain", "timezone", "public_ipv4", "public_ipv6",
])))]
pub struct UpdateArgs {
    /// The UUID or the name of the server, from `server list`.
    #[arg(value_name = "UUID", value_parser = resource::name_or_uuid)]
    uuid: String,
    /// The new name.
    #[arg(long)]
    name: Option<String>,
    /// The new description.
    #[arg(long)]
    description: Option<String>,
    /// The new IP address or host name.
    #[arg(long)]
    ip: Option<String>,
    /// The SSH port.
    #[arg(long, value_parser = clap::value_parser!(u16).range(1..))]
    port: Option<u16>,
    /// The SSH user.
    #[arg(long)]
    user: Option<String>,
    /// The UUID of the private key that Coolify connects with.
    #[arg(long, value_parser = resource::uuid)]
    private_key_uuid: Option<String>,
    /// What the server does.
    #[arg(long, value_enum)]
    role: Option<Role>,
    /// Changing it starts the new proxy on the server.
    #[arg(long, value_enum, ignore_case = true)]
    proxy_type: Option<Proxy>,
    /// Check the connection right after the change.
    #[arg(long)]
    instant_validate: bool,
    /// How many builds can run at the same time.
    #[arg(long)]
    concurrent_builds: Option<u32>,
    /// The deployment timeout in seconds.
    #[arg(long)]
    dynamic_timeout: Option<u32>,
    /// The most deployments that can wait in the queue.
    #[arg(long)]
    deployment_queue_limit: Option<u32>,
    /// The SSH connection timeout in seconds (1-300).
    #[arg(long)]
    connection_timeout: Option<u32>,
    /// Notify when the disk is this full, in percent.
    #[arg(long)]
    disk_usage_notification_threshold: Option<u8>,
    /// When to check the disk, as a cron expression.
    #[arg(long)]
    disk_usage_check_frequency: Option<String>,
    /// The wildcard domain for new resources, for example
    /// `https://example.com`.
    #[arg(long)]
    wildcard_domain: Option<String>,
    /// The time zone, for example Europe/Berlin.
    #[arg(long)]
    timezone: Option<String>,
    /// The public IPv4 address for DNS checks and records, when Coolify
    /// reaches the server over a private network. Empty removes it.
    #[arg(long)]
    public_ipv4: Option<String>,
    /// The public IPv6 address, as --public-ipv4.
    #[arg(long)]
    public_ipv6: Option<String>,
    #[command(flatten)]
    api: ApiArgs,
}

impl Core {
    /// The server that the command works on.
    fn server(&mut self) -> Option<&mut String> {
        match self {
            Self::List(_) | Self::Add(_) => None,
            Self::Get { uuid, .. }
            | Self::Update(UpdateArgs { uuid, .. })
            | Self::Remove { uuid, .. }
            | Self::Validate { uuid, .. }
            | Self::Domains { uuid, .. } => Some(uuid),
        }
    }

    fn api(&self) -> &ApiArgs {
        match self {
            Self::List(api)
            | Self::Get { api, .. }
            | Self::Add(AddArgs { api, .. })
            | Self::Update(UpdateArgs { api, .. })
            | Self::Remove { api, .. }
            | Self::Validate { api, .. }
            | Self::Domains { api, .. } => api,
        }
    }
}

pub fn run(command: Command, ui: Ui) -> Result<()> {
    match command {
        Command::Core(core) => run_core(core, ui),
        Command::Metrics {
            mut target,
            window,
            types,
        } => crate::metrics::server(&OWNER, &mut target, &window, &types, ui),
        Command::Exec {
            mut target,
            command,
        } => crate::exec::run(&OWNER, &mut target, &command, serde_json::Map::new(), ui),
        Command::DockerCleanup(c) => settings::docker_cleanup(c, ui),
        Command::ImageScanning(c) => settings::image_scanning(c, ui),
        Command::LogDrains(c) => settings::log_drains(c, ui),
        Command::Sentinel(c) => settings::sentinel(c, ui),
        Command::CloudflareTunnel(c) => settings::cloudflare_tunnel(c, ui),
        Command::Proxy(c) => settings::proxy(c, ui),
        Command::Registry(c) => registry::run(c, ui),
        Command::HostKey(c) => transfer::host_key(c, ui),
        Command::Migrate {
            mut target,
            target_url,
            target_token_stdin,
            yes,
        } => transfer::migrate(&mut target, &target_url, target_token_stdin, yes, ui),
        Command::Transfer(c) => transfer::transfer(c, ui),
        Command::Destinations(c) => crate::destination::run_server(c, ui),
        Command::Hetzner(c) => provider::hetzner(c, ui),
        Command::Digitalocean(c) => provider::digitalocean(c, ui),
        Command::Vultr(c) => provider::vultr(c, ui),
        Command::Hostinger(c) => provider::hostinger(c, ui),
    }
}

fn run_core(mut command: Core, ui: Ui) -> Result<()> {
    let (mut client, label) = crate::client(command.api())?;
    if let Some(server) = command.server() {
        client = resource::resolve(client, &label, OWNER, server)?;
    }
    let label = label.as_str();
    match command {
        Core::List(_) => resource::list(client, label, ui, &NOUN, "/servers", COLUMNS),
        Core::Get {
            uuid, resources, ..
        } => {
            if resources {
                let noun = Noun("resource", "resources");
                let path = format!("/servers/{uuid}/resources");
                resource::list(client, label, ui, &noun, &path, RESOURCE_COLUMNS)
            } else {
                let path = format!("/servers/{uuid}");
                resource::show(client, label, ui, &NOUN, &path, FIELDS)
            }
        }
        Core::Domains { uuid, .. } => {
            let noun = Noun("IP with domains", "IPs with domains");
            let path = format!("/servers/{uuid}/domains");
            resource::list(client, label, ui, &noun, &path, DOMAIN_COLUMNS)
        }
        Core::Add(args) => add(client, label, ui, args),
        Core::Update(args) => update(client, label, ui, args),
        Core::Remove {
            uuid,
            force,
            delete_from_provider,
            keep_resources_on_server,
            remove_ssh_key,
            yes,
            ..
        } => {
            let mut question = format!("Remove server {uuid} from {label}?");
            if force && keep_resources_on_server {
                question
                    .push_str(" Its resources are deleted from Coolify, but stay on the server.");
            } else if force {
                question.push_str(" Its resources are deleted too.");
            }
            if delete_from_provider {
                question.push_str(" It is also deleted at its cloud provider.");
            }
            resource::confirm(ui, yes, "server remove", &question)?;
            let query: Vec<&str> = [
                force.then_some("force=true"),
                delete_from_provider.then_some("delete_from_provider=true"),
                keep_resources_on_server.then_some("remove_resources_from_server=false"),
                remove_ssh_key.then_some("remove_ssh_key=true"),
            ]
            .into_iter()
            .flatten()
            .collect();
            let mut path = format!("/servers/{uuid}");
            if !query.is_empty() {
                path = format!("{path}?{}", query.join("&"));
            }
            let message = format!("Removed server {uuid}.");
            resource::change(client, label, ui, (Method::DELETE, path, None), &message)?;
            Ok(())
        }
        Core::Validate { uuid, install, .. } => {
            let mut body = Map::new();
            put(&mut body, "install", install.then_some(true));
            let path = format!("/servers/{uuid}/validate");
            let message = format!(
                "Started checking server {uuid}. See the result with coolify server get {uuid}."
            );
            let request = (Method::POST, path, Some(Value::Object(body)));
            resource::change(client, label, ui, request, &message)?;
            Ok(())
        }
    }
}

fn add(client: Client, label: &str, ui: Ui, args: AddArgs) -> Result<()> {
    let mut body = Map::new();
    put(&mut body, "name", Some(&args.name));
    put(&mut body, "ip", Some(args.ip));
    put(&mut body, "port", Some(args.port));
    put(&mut body, "user", Some(args.user));
    put(&mut body, "private_key_uuid", Some(args.private_key_uuid));
    put(&mut body, "description", args.description);
    put(&mut body, "server_role", args.role);
    put(&mut body, "proxy_type", args.proxy_type);
    put(&mut body, "instant_validate", Some(args.validate));
    let request = (
        Method::POST,
        "/servers".to_owned(),
        Some(Value::Object(body)),
    );
    let message = format!("Added server {}.", args.name);
    let answer = resource::change(client, label, ui, request, &message)?;
    resource::print_uuid(ui, &answer["uuid"], "Its UUID");
    Ok(())
}

fn update(client: Client, label: &str, ui: Ui, args: UpdateArgs) -> Result<()> {
    let mut body = Map::new();
    put(&mut body, "name", args.name);
    put(&mut body, "description", args.description);
    put(&mut body, "ip", args.ip);
    put(&mut body, "port", args.port);
    put(&mut body, "user", args.user);
    put(&mut body, "private_key_uuid", args.private_key_uuid);
    put(&mut body, "server_role", args.role);
    put(&mut body, "proxy_type", args.proxy_type);
    put(
        &mut body,
        "instant_validate",
        args.instant_validate.then_some(true),
    );
    put(&mut body, "concurrent_builds", args.concurrent_builds);
    put(&mut body, "dynamic_timeout", args.dynamic_timeout);
    put(
        &mut body,
        "deployment_queue_limit",
        args.deployment_queue_limit,
    );
    put(&mut body, "connection_timeout", args.connection_timeout);
    // An empty address removes the saved one (null in the API).
    for (key, address) in [
        ("public_ipv4", args.public_ipv4),
        ("public_ipv6", args.public_ipv6),
    ] {
        if let Some(address) = address {
            let value = if address.is_empty() {
                Value::Null
            } else {
                Value::String(address)
            };
            body.insert(key.to_owned(), value);
        }
    }
    put(
        &mut body,
        "server_disk_usage_notification_threshold",
        args.disk_usage_notification_threshold,
    );
    put(
        &mut body,
        "server_disk_usage_check_frequency",
        args.disk_usage_check_frequency,
    );
    put(&mut body, "wildcard_domain", args.wildcard_domain);
    put(&mut body, "server_timezone", args.timezone);
    let uuid = args.uuid;
    let request = (
        Method::PATCH,
        format!("/servers/{uuid}"),
        Some(Value::Object(body)),
    );
    let message = format!("Updated server {uuid}.");
    resource::change(client, label, ui, request, &message)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{COLUMNS, DOMAIN_COLUMNS, FIELDS, RESOURCE_COLUMNS};
    use serde_json::Value;

    /// Every key that a table or detail view reads exists in the pinned API
    /// schema, so a renamed field fails here instead of showing blanks.
    #[test]
    fn columns_match_openapi() {
        let spec: Value = crate::openapi();
        let schemas = &spec["components"]["schemas"];
        let has = |schema: &Value, key: &str| -> bool {
            let mut schema = schema;
            for part in key.split('.') {
                let next = &schema["properties"][part];
                schema = match next["$ref"].as_str() {
                    Some(r) => &schemas[r.trim_start_matches("#/components/schemas/")],
                    None => next,
                };
                if schema.is_null() {
                    return false;
                }
            }
            true
        };
        let item = |path: &str| {
            spec["paths"][path]["get"]["responses"]["200"]["content"]["application/json"]["schema"]
                .clone()
        };
        let server = &schemas["Server"];
        for c in COLUMNS.iter().chain(FIELDS) {
            // The spec lists `proxy_type`, but a real Coolify (4.7.10)
            // sends the type only inside the `proxy` object.
            if c.key == "proxy.type" {
                assert!(has(server, "proxy"));
                continue;
            }
            assert!(has(server, c.key), "Server has no {}", c.key);
        }
        for (path, columns) in [
            ("/servers/{uuid}/resources", RESOURCE_COLUMNS),
            ("/servers/{uuid}/domains", DOMAIN_COLUMNS),
        ] {
            let schema = item(path);
            assert_eq!(schema["type"], "array", "{path}");
            for c in columns {
                assert!(has(&schema["items"], c.key), "{path} has no {}", c.key);
            }
        }
    }
}

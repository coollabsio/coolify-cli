//! The settings areas of a server: Docker cleanup, image scanning, log
//! drains, Sentinel, Cloudflare Tunnel, and the proxy. Each one has a `get`
//! that shows every setting and an `update` that changes only the given
//! ones.

use super::Target;
use crate::{
    error::Result,
    resource::{self, Column, Noun, col, put},
    ui::Ui,
};
use clap::{Args, Subcommand, ValueEnum};
use serde::Serialize;
use serde_json::{Map, Value};
use ureq::http::Method;

/// Shows the settings at `/servers/{uuid}/{area}`.
fn get(target: &Target, ui: Ui, json: bool, title: &str, area: &str) -> Result<()> {
    let (client, label) = crate::client(&target.api)?;
    let path = format!("/servers/{}/{area}", target.uuid);
    resource::show_all(client, &label, ui, json, title, &path)
}

/// Sends `method` to `/servers/{uuid}/{area}` with `body`.
fn send(
    target: &Target,
    ui: Ui,
    json: bool,
    request: (Method, &str, Option<Map<String, Value>>),
    message: &str,
) -> Result<Value> {
    let (client, label) = crate::client(&target.api)?;
    let (method, area, body) = request;
    let path = format!("/servers/{}/{area}", target.uuid);
    resource::change(
        client,
        &label,
        ui,
        json,
        (method, path, body.map(Value::Object)),
        message,
    )
}

fn patch(target: &Target, ui: Ui, json: bool, area: &str, body: Map<String, Value>) -> Result<()> {
    let message = format!("Updated the settings of server {}.", target.uuid);
    send(
        target,
        ui,
        json,
        (Method::PATCH, area, Some(body)),
        &message,
    )?;
    Ok(())
}

// Docker cleanup ---------------------------------------------------------

#[derive(Subcommand)]
pub enum DockerCleanup {
    /// Show the Docker cleanup settings.
    Get(Target),
    /// Change the Docker cleanup settings. Only the given values change.
    Update(DockerCleanupUpdate),
    /// Run a Docker cleanup now. It deletes unused volumes and networks
    /// only with the flags below, whatever the saved settings say.
    Run {
        #[command(flatten)]
        target: Target,
        /// Also delete unused volumes, which include the volumes of stopped
        /// resources. It asks first; --yes skips the question.
        #[arg(long)]
        delete_unused_volumes: bool,
        /// Also delete unused networks.
        #[arg(long)]
        delete_unused_networks: bool,
        /// Don't ask. Needed without a terminal with --delete-unused-volumes.
        #[arg(long, short)]
        yes: bool,
    },
    /// List past Docker cleanups.
    Executions(Target),
}

#[derive(Args)]
#[command(group(clap::ArgGroup::new("change").required(true).multiple(true).args([
    "frequency", "threshold", "force", "delete_unused_volumes", "delete_unused_networks",
    "disable_image_retention",
])))]
pub struct DockerCleanupUpdate {
    #[command(flatten)]
    target: Target,
    /// When to clean up, as a cron expression or a word such as daily.
    #[arg(long)]
    frequency: Option<String>,
    /// Clean up when the disk is this full, in percent.
    #[arg(long)]
    threshold: Option<u8>,
    /// Also remove images and containers that are in use.
    #[arg(long, num_args = 0..=1, default_missing_value = "true", require_equals = true, value_name = "BOOL")]
    force: Option<bool>,
    /// Also delete unused volumes.
    #[arg(long, num_args = 0..=1, default_missing_value = "true", require_equals = true, value_name = "BOOL")]
    delete_unused_volumes: Option<bool>,
    /// Also delete unused networks.
    #[arg(long, num_args = 0..=1, default_missing_value = "true", require_equals = true, value_name = "BOOL")]
    delete_unused_networks: Option<bool>,
    /// Don't keep old application images for rollbacks.
    #[arg(long, num_args = 0..=1, default_missing_value = "true", require_equals = true, value_name = "BOOL")]
    disable_image_retention: Option<bool>,
}

const EXECUTION_COLUMNS: &[Column] = &[
    col("UUID", "uuid"),
    col("STATUS", "status"),
    col("FINISHED", "finished_at"),
    col("MESSAGE", "message"),
];

pub fn docker_cleanup(command: DockerCleanup, ui: Ui, json: bool) -> Result<()> {
    const AREA: &str = "docker-cleanup";
    match command {
        DockerCleanup::Get(target) => get(&target, ui, json, "Docker cleanup settings", AREA),
        DockerCleanup::Update(args) => {
            let mut body = Map::new();
            put(&mut body, "docker_cleanup_frequency", args.frequency);
            put(&mut body, "docker_cleanup_threshold", args.threshold);
            put(&mut body, "force_docker_cleanup", args.force);
            put(
                &mut body,
                "delete_unused_volumes",
                args.delete_unused_volumes,
            );
            put(
                &mut body,
                "delete_unused_networks",
                args.delete_unused_networks,
            );
            put(
                &mut body,
                "disable_application_image_retention",
                args.disable_image_retention,
            );
            patch(&args.target, ui, json, AREA, body)
        }
        DockerCleanup::Run {
            target,
            delete_unused_volumes,
            delete_unused_networks,
            yes,
        } => {
            if delete_unused_volumes {
                let question = format!(
                    "Delete the unused volumes on server {}? Volumes of stopped resources count as unused.",
                    target.uuid
                );
                resource::confirm(ui, yes, "server docker-cleanup run", &question)?;
            }
            let mut body = Map::new();
            // Both always sent: without them, Coolify uses the server's
            // saved cleanup settings, which can delete volumes unasked.
            put(
                &mut body,
                "delete_unused_volumes",
                Some(delete_unused_volumes),
            );
            put(
                &mut body,
                "delete_unused_networks",
                Some(delete_unused_networks),
            );
            let message = format!("Started a Docker cleanup on server {}.", target.uuid);
            let request = (Method::POST, "docker-cleanup/run", Some(body));
            send(&target, ui, json, request, &message)?;
            Ok(())
        }
        DockerCleanup::Executions(target) => {
            let (client, label) = crate::client(&target.api)?;
            let path = format!("/servers/{}/docker-cleanup/executions", target.uuid);
            let noun = Noun("cleanup", "cleanups");
            resource::list(client, &label, ui, json, &noun, &path, EXECUTION_COLUMNS)
        }
    }
}

// Image scanning ---------------------------------------------------------

#[derive(Subcommand)]
pub enum ImageScanning {
    /// Show the image scanning settings and the scanner state.
    Get(Target),
    /// Change the image scanning settings. Only the given values change.
    Update(ImageScanningUpdate),
}

#[derive(Args)]
#[command(group(clap::ArgGroup::new("change").required(true).multiple(true).args([
    "enabled", "memory_mb", "syft_timeout", "grype_timeout", "cpus",
])))]
pub struct ImageScanningUpdate {
    #[command(flatten)]
    target: Target,
    /// Scan images for vulnerabilities.
    #[arg(long, num_args = 0..=1, default_missing_value = "true", require_equals = true, value_name = "BOOL")]
    enabled: Option<bool>,
    /// Memory for the scanner: 1024, 2048, 4096, or 8192 MB.
    #[arg(long)]
    memory_mb: Option<u32>,
    /// Syft timeout in seconds: 300, 600, 1200, 1800, or 3600.
    #[arg(long)]
    syft_timeout: Option<u32>,
    /// Grype timeout in seconds: 300, 600, 1200, 1800, or 3600.
    #[arg(long)]
    grype_timeout: Option<u32>,
    /// CPUs for the scanner: 0.5, 1, 2, or 4.
    #[arg(long)]
    cpus: Option<f32>,
}

pub fn image_scanning(command: ImageScanning, ui: Ui, json: bool) -> Result<()> {
    const AREA: &str = "image-scanning";
    match command {
        ImageScanning::Get(target) => get(&target, ui, json, "image scanning settings", AREA),
        ImageScanning::Update(args) => {
            let mut body = Map::new();
            put(&mut body, "is_image_scan_enabled", args.enabled);
            put(&mut body, "image_scan_memory_mb", args.memory_mb);
            put(&mut body, "image_scan_syft_timeout", args.syft_timeout);
            put(&mut body, "image_scan_grype_timeout", args.grype_timeout);
            put(&mut body, "image_scan_cpus", args.cpus);
            patch(&args.target, ui, json, AREA, body)
        }
    }
}

// Log drains and Sentinel: many fields, so they take JSON, like the Go CLI.

#[derive(Subcommand)]
pub enum JsonSettings {
    /// Show the settings.
    Get(Target),
    /// Change the settings with a JSON object of the fields to change.
    #[command(after_help = "\
Keys and tokens in the JSON are secrets: pass `--json -` and pipe the JSON
in, so they stay out of shell history.")]
    Update {
        #[command(flatten)]
        target: Target,
        /// The fields to change, as a JSON object, or `-` to read it from
        /// stdin.
        #[arg(long)]
        json: String,
    },
}

pub fn log_drains(command: JsonSettings, ui: Ui, json: bool) -> Result<()> {
    json_settings(command, ui, json, "log drain settings", "log-drains")
}

pub fn sentinel(command: JsonSettings, ui: Ui, json: bool) -> Result<()> {
    json_settings(command, ui, json, "Sentinel settings", "sentinel")
}

fn json_settings(command: JsonSettings, ui: Ui, json: bool, title: &str, area: &str) -> Result<()> {
    match command {
        JsonSettings::Get(target) => get(&target, ui, json, title, area),
        JsonSettings::Update {
            target,
            json: fields,
        } => {
            let body = resource::json_object(&fields)?;
            patch(&target, ui, json, area, body)
        }
    }
}

// Cloudflare Tunnel ------------------------------------------------------

#[derive(Subcommand)]
pub enum CloudflareTunnel {
    /// Show whether the server is reached through a Cloudflare Tunnel.
    Get(Target),
    /// Mark the server as reached through a Cloudflare Tunnel that you set
    /// up.
    Enable(Target),
    /// Stop using the Cloudflare Tunnel for the server.
    Disable(Target),
    /// Set whether the server is reached through a Cloudflare Tunnel.
    Update {
        #[command(flatten)]
        target: Target,
        /// true or false.
        #[arg(long, num_args = 0..=1, default_missing_value = "true", require_equals = true, value_name = "BOOL", required = true)]
        enabled: Option<bool>,
    },
}

pub fn cloudflare_tunnel(command: CloudflareTunnel, ui: Ui, json: bool) -> Result<()> {
    const AREA: &str = "cloudflare-tunnel";
    match command {
        CloudflareTunnel::Get(target) => get(&target, ui, json, "Cloudflare Tunnel settings", AREA),
        CloudflareTunnel::Enable(target) => {
            let message = format!("Server {} now uses its Cloudflare Tunnel.", target.uuid);
            send(
                &target,
                ui,
                json,
                (Method::POST, "cloudflare-tunnel/enable", None),
                &message,
            )?;
            Ok(())
        }
        CloudflareTunnel::Disable(target) => {
            let message = format!("Server {} no longer uses a Cloudflare Tunnel.", target.uuid);
            send(
                &target,
                ui,
                json,
                (Method::POST, "cloudflare-tunnel/disable", None),
                &message,
            )?;
            Ok(())
        }
        CloudflareTunnel::Update { target, enabled } => {
            let mut body = Map::new();
            put(&mut body, "is_cloudflare_tunnel", enabled);
            patch(&target, ui, json, AREA, body)
        }
    }
}

// Proxy ------------------------------------------------------------------

#[derive(Clone, Copy, ValueEnum, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum ProxyType {
    Traefik,
    Caddy,
    Nginx,
    None,
}

#[derive(Subcommand)]
pub enum Proxy {
    /// Show the proxy settings, status, and configuration.
    Get(Target),
    /// Change the proxy settings. Only the given values change.
    Update(ProxyUpdate),
    /// Replace the proxy configuration (docker-compose YAML).
    #[command(group(clap::ArgGroup::new("source").required(true).args(["configuration", "configuration_file"])))]
    SetConfig {
        #[command(flatten)]
        target: Target,
        /// The configuration.
        #[arg(long)]
        configuration: Option<String>,
        /// A file with the configuration, or `-` for stdin.
        #[arg(long)]
        configuration_file: Option<String>,
    },
    /// Restart the proxy. Sites on the server are down for a moment.
    Restart(Target),
}

#[derive(Args)]
#[command(group(clap::ArgGroup::new("change").required(true).multiple(true).args([
    "redirect_enabled", "redirect_url", "error_page", "generate_exact_labels",
    "certificate_resolver", "proxy_type",
])))]
pub struct ProxyUpdate {
    #[command(flatten)]
    target: Target,
    /// Redirect requests for unknown domains to --redirect-url.
    #[arg(long, num_args = 0..=1, default_missing_value = "true", require_equals = true, value_name = "BOOL")]
    redirect_enabled: Option<bool>,
    /// Where requests for unknown domains go.
    #[arg(long)]
    redirect_url: Option<String>,
    /// The page to show for errors.
    #[arg(long)]
    error_page: Option<String>,
    /// Write exact proxy labels for each domain.
    #[arg(long, num_args = 0..=1, default_missing_value = "true", require_equals = true, value_name = "BOOL")]
    generate_exact_labels: Option<bool>,
    /// The Traefik certificate resolver.
    #[arg(long)]
    certificate_resolver: Option<String>,
    /// The proxy to run. Changing it starts the new proxy.
    #[arg(long, value_enum, ignore_case = true)]
    proxy_type: Option<ProxyType>,
}

pub fn proxy(command: Proxy, ui: Ui, json: bool) -> Result<()> {
    match command {
        Proxy::Get(target) => get(&target, ui, json, "proxy settings", "proxy"),
        Proxy::Update(args) => {
            let mut body = Map::new();
            put(&mut body, "redirect_enabled", args.redirect_enabled);
            put(&mut body, "redirect_url", args.redirect_url);
            put(&mut body, "proxy_error_page", args.error_page);
            put(
                &mut body,
                "generate_exact_labels",
                args.generate_exact_labels,
            );
            put(
                &mut body,
                "traefik_certificate_resolver",
                args.certificate_resolver,
            );
            put(&mut body, "proxy_type", args.proxy_type);
            patch(&args.target, ui, json, "proxy", body)
        }
        Proxy::SetConfig {
            target,
            configuration,
            configuration_file,
        } => {
            let configuration = match (configuration, configuration_file) {
                (Some(text), _) => text,
                (None, Some(file)) => read_file(&file)?,
                (None, None) => unreachable!("clap requires one of them"),
            };
            let mut body = Map::new();
            put(&mut body, "configuration", Some(configuration));
            let message = format!("Saved the proxy configuration of server {}.", target.uuid);
            send(
                &target,
                ui,
                json,
                (Method::PUT, "proxy/configuration", Some(body)),
                &message,
            )?;
            if ui.rich() {
                ui.note("Restart the proxy to use it: coolify server proxy restart.");
            }
            Ok(())
        }
        Proxy::Restart(target) => {
            let message = format!("Restarting the proxy of server {}.", target.uuid);
            send(
                &target,
                ui,
                json,
                (Method::POST, "proxy/restart", None),
                &message,
            )?;
            Ok(())
        }
    }
}

/// A text file, or stdin for `-`, up to 1 MiB.
fn read_file(path: &str) -> Result<String> {
    crate::resource::read_text(path, 1 << 20)
}

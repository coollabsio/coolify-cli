//! Servers at cloud providers: `coolify server hetzner`, `digitalocean`,
//! `vultr`, and `hostinger`. The lists show what `create` accepts; each needs
//! the UUID of a cloud provider token saved in Coolify.

use crate::{
    ApiArgs,
    api::Client,
    error::{Error, Kind, Result},
    resource::{self, Column, Noun, col, put},
    ui::Ui,
};
use clap::{Args, Subcommand};
use serde_json::{Map, Value, json};
use ureq::http::Method;

/// A cloud provider token saved in Coolify, and where to find Coolify.
#[derive(Args)]
pub struct Token {
    /// The UUID of the cloud provider token in Coolify.
    #[arg(value_parser = resource::uuid)]
    cloud_token: String,
    #[command(flatten)]
    api: ApiArgs,
}

/// Lists `/{area}?cloud_provider_token_uuid=…` as a table with `columns`.
fn options(
    token: &Token,
    ui: Ui,
    json: bool,
    area: &str,
    noun: &Noun,
    columns: &[Column],
) -> Result<()> {
    let (client, label) = crate::client(&token.api)?;
    let path = format!("/{area}?cloud_provider_token_uuid={}", token.cloud_token);
    resource::list(client, &label, ui, json, noun, &path, columns)
}

/// Creates a server at a provider and prints its UUID (and IP). An answer
/// without a UUID means that no server was added (a Hostinger payment that
/// is still processing); that is an error, with `pending` as its hint.
fn create(
    client: Client,
    label: &str,
    ui: Ui,
    json: bool,
    provider: &str,
    body: Map<String, Value>,
) -> Result<Value> {
    let path = format!("/servers/{}", provider.to_ascii_lowercase());
    // Coolify waits for the provider (up to 30 s for an IP address), so
    // this request gets the long timeout: a timeout would look like a
    // failure while the paid machine exists.
    let sent = serde_json::to_vec(&Value::Object(body)).expect("bodies serialize to JSON");
    let answer = ui.check(
        &format!("Creating the server at {provider}…"),
        move || client.send_slow(Method::POST, &path, Some(sent)),
    )?;
    let mut answer: Value = serde_json::from_slice(&answer)
        .map_err(|_| Error::api(format!("{label} sent an answer this CLI can't read.")))?;
    if !ui.sensitive() {
        resource::redact(&mut answer);
    }
    if answer["uuid"].as_str().is_none() {
        let message = answer["message"].as_str().unwrap_or("no server was added");
        return Err(Error::api(format!(
            "{provider} didn't create a server yet: {message}"
        )));
    }
    resource::report(
        ui,
        json,
        &answer,
        &format!("Created a server at {provider}."),
    );
    if !json && let Some(uuid) = answer["uuid"].as_str() {
        if ui.rich() {
            // While the provider still makes the machine, the IP is a
            // placeholder.
            let ip = answer["ip"]
                .as_str()
                .filter(|_| answer["provisioning"] != true)
                .map(|ip| format!(" at {ip}"))
                .unwrap_or_default();
            ui.note(&format!(
                "Its UUID is {uuid}{ip}. Coolify sets it up in the background."
            ));
        } else {
            crate::ui::line(uuid);
        }
    }
    Ok(answer)
}

/// Flags shared by every `create`.
#[derive(Args)]
pub struct CreateCommon {
    /// The UUID of the cloud provider token in Coolify.
    #[arg(long, value_parser = resource::uuid)]
    cloud_token: String,
    /// The UUID of the private key that Coolify connects with.
    #[arg(long, value_parser = resource::uuid)]
    private_key: String,
    /// A name for the server. Without it, Coolify makes one up.
    #[arg(long)]
    name: Option<String>,
    /// Cloud-init YAML to run on the first boot.
    #[arg(long)]
    cloud_init: Option<String>,
    /// Check the server and install Docker when it is running.
    #[arg(long)]
    validate: bool,
    #[command(flatten)]
    api: ApiArgs,
}

impl CreateCommon {
    fn body(&self) -> Map<String, Value> {
        let mut body = Map::new();
        put(
            &mut body,
            "cloud_provider_token_uuid",
            Some(&self.cloud_token),
        );
        put(&mut body, "private_key_uuid", Some(&self.private_key));
        put(&mut body, "name", self.name.as_ref());
        put(&mut body, "cloud_init_script", self.cloud_init.as_ref());
        put(&mut body, "instant_validate", Some(self.validate));
        body
    }
}

// Hetzner ----------------------------------------------------------------

#[derive(Subcommand)]
pub enum Hetzner {
    /// List Hetzner locations.
    Locations(Token),
    /// List Hetzner server types.
    ServerTypes {
        #[command(flatten)]
        token: Token,
        /// Only the types available in this location.
        #[arg(long, value_parser = slug)]
        location: Option<String>,
    },
    /// List Hetzner images.
    Images(Token),
    /// List the SSH keys of the Hetzner project.
    SshKeys(Token),
    /// List Hetzner firewalls.
    Firewalls(Token),
    /// List Hetzner networks.
    Networks(Token),
    /// Create a server at Hetzner and add it to Coolify.
    #[command(after_help = "\
Example:
  coolify server hetzner create --cloud-token TOKEN_UUID --location fsn1 \\
    --server-type cx22 --image 114690387 --private-key KEY_UUID --validate")]
    Create(HetznerCreate),
}

#[derive(Args)]
pub struct HetznerCreate {
    /// The location name, from `hetzner locations`.
    #[arg(long)]
    location: String,
    /// The server type name, from `hetzner server-types`.
    #[arg(long)]
    server_type: String,
    /// The image ID, from `hetzner images`.
    #[arg(long)]
    image: u64,
    /// A public IPv4 address. On by default.
    #[arg(long, num_args = 0..=1, default_missing_value = "true", require_equals = true, value_name = "BOOL")]
    enable_ipv4: Option<bool>,
    /// A public IPv6 address. On by default.
    #[arg(long, num_args = 0..=1, default_missing_value = "true", require_equals = true, value_name = "BOOL")]
    enable_ipv6: Option<bool>,
    /// Hetzner backups (20% more on the monthly price).
    #[arg(long)]
    enable_backups: bool,
    /// More Hetzner SSH key IDs, comma-separated.
    #[arg(long, value_delimiter = ',')]
    ssh_key_ids: Vec<u64>,
    /// Hetzner firewall IDs, comma-separated.
    #[arg(long, value_delimiter = ',')]
    firewall_ids: Vec<u64>,
    /// Hetzner network IDs, comma-separated.
    #[arg(long, value_delimiter = ',')]
    network_ids: Vec<u64>,
    #[command(flatten)]
    common: CreateCommon,
}

const HETZNER_LOCATIONS: &[Column] = &[
    col("NAME", "name"),
    col("CITY", "city"),
    col("COUNTRY", "country"),
    col("DESCRIPTION", "description"),
];
const HETZNER_TYPES: &[Column] = &[
    col("NAME", "name"),
    col("CORES", "cores"),
    col("MEMORY GB", "memory"),
    col("DISK GB", "disk"),
    col("DESCRIPTION", "description"),
];
const HETZNER_IMAGES: &[Column] = &[
    col("ID", "id"),
    col("NAME", "name"),
    col("ARCHITECTURE", "architecture"),
    col("DESCRIPTION", "description"),
];
const SSH_KEYS: &[Column] = &[
    col("ID", "id"),
    col("NAME", "name"),
    col("FINGERPRINT", "fingerprint"),
];
const HETZNER_FIREWALLS: &[Column] = &[col("ID", "id"), col("NAME", "name")];
const HETZNER_NETWORKS: &[Column] = &[
    col("ID", "id"),
    col("NAME", "name"),
    col("IP RANGE", "ip_range"),
];

/// Checks a short provider value (a location) before it goes into a query.
fn slug(input: &str) -> std::result::Result<String, String> {
    if !input.is_empty() && input.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
        Ok(input.to_owned())
    } else {
        Err("use a name such as fsn1".into())
    }
}

pub fn hetzner(command: Hetzner, ui: Ui, json: bool) -> Result<()> {
    let list = |token: &Token, area: &str, noun: Noun, columns: &[Column]| {
        options(token, ui, json, &format!("hetzner/{area}"), &noun, columns)
    };
    match command {
        Hetzner::Locations(t) => list(
            &t,
            "locations",
            Noun("location", "locations"),
            HETZNER_LOCATIONS,
        ),
        Hetzner::ServerTypes { token, location } => {
            let (client, label) = crate::client(&token.api)?;
            let location = location
                .map(|l| format!("&location={l}"))
                .unwrap_or_default();
            let path = format!(
                "/hetzner/server-types?cloud_provider_token_uuid={}{location}",
                token.cloud_token
            );
            let noun = Noun("server type", "server types");
            resource::list(client, &label, ui, json, &noun, &path, HETZNER_TYPES)
        }
        Hetzner::Images(t) => list(&t, "images", Noun("image", "images"), HETZNER_IMAGES),
        Hetzner::SshKeys(t) => list(&t, "ssh-keys", Noun("SSH key", "SSH keys"), SSH_KEYS),
        Hetzner::Firewalls(t) => list(
            &t,
            "firewalls",
            Noun("firewall", "firewalls"),
            HETZNER_FIREWALLS,
        ),
        Hetzner::Networks(t) => list(
            &t,
            "networks",
            Noun("network", "networks"),
            HETZNER_NETWORKS,
        ),
        Hetzner::Create(args) => {
            let mut body = args.common.body();
            put(&mut body, "location", Some(&args.location));
            put(&mut body, "server_type", Some(&args.server_type));
            put(&mut body, "image", Some(args.image));
            put(&mut body, "enable_ipv4", args.enable_ipv4);
            put(&mut body, "enable_ipv6", args.enable_ipv6);
            put(
                &mut body,
                "enable_backups",
                args.enable_backups.then_some(true),
            );
            put(
                &mut body,
                "hetzner_ssh_key_ids",
                non_empty(args.ssh_key_ids),
            );
            put(
                &mut body,
                "hetzner_firewall_ids",
                non_empty(args.firewall_ids),
            );
            put(
                &mut body,
                "hetzner_network_ids",
                non_empty(args.network_ids),
            );
            let (client, label) = crate::client(&args.common.api)?;
            create(client, &label, ui, json, "Hetzner", body)?;
            Ok(())
        }
    }
}

fn non_empty<T>(items: Vec<T>) -> Option<Vec<T>> {
    (!items.is_empty()).then_some(items)
}

// DigitalOcean and Vultr: Coolify passes the providers' own objects on, so
// the columns are fields of the providers' APIs. `--format json` has all.
const DO_REGIONS: &[Column] = &[col("SLUG", "slug"), col("NAME", "name")];
const DO_SIZES: &[Column] = &[
    col("SLUG", "slug"),
    col("VCPUS", "vcpus"),
    col("MEMORY MB", "memory"),
    col("DISK GB", "disk"),
    col("USD/MONTH", "price_monthly"),
    col("DESCRIPTION", "description"),
];
const DO_IMAGES: &[Column] = &[
    col("ID", "id"),
    col("SLUG", "slug"),
    col("DISTRIBUTION", "distribution"),
    col("NAME", "name"),
];
const VULTR_REGIONS: &[Column] = &[
    col("ID", "id"),
    col("CITY", "city"),
    col("COUNTRY", "country"),
    col("CONTINENT", "continent"),
];
const VULTR_PLANS: &[Column] = &[
    col("ID", "id"),
    col("VCPUS", "vcpu_count"),
    col("MEMORY MB", "ram"),
    col("DISK GB", "disk"),
    col("USD/MONTH", "monthly_cost"),
    col("TYPE", "type"),
];
const VULTR_OS: &[Column] = &[
    col("ID", "id"),
    col("NAME", "name"),
    col("ARCH", "arch"),
    col("FAMILY", "family"),
];
const VULTR_SSH_KEYS: &[Column] = &[
    col("ID", "id"),
    col("NAME", "name"),
    col("CREATED", "date_created"),
];

#[derive(Subcommand)]
pub enum DigitalOcean {
    /// List `DigitalOcean` regions.
    Regions(Token),
    /// List `DigitalOcean` droplet sizes.
    Sizes(Token),
    /// List `DigitalOcean` images.
    Images(Token),
    /// List the SSH keys of the `DigitalOcean` account.
    SshKeys(Token),
    /// Create a droplet at `DigitalOcean` and add it to Coolify.
    Create(DigitalOceanCreate),
}

#[derive(Args)]
pub struct DigitalOceanCreate {
    /// The region slug, from `digitalocean regions`.
    #[arg(long)]
    region: String,
    /// The size slug, from `digitalocean sizes`.
    #[arg(long)]
    size: String,
    /// The image ID or slug, from `digitalocean images`.
    #[arg(long)]
    image: String,
    /// A public IPv6 address. On by default.
    #[arg(long, num_args = 0..=1, default_missing_value = "true", require_equals = true, value_name = "BOOL")]
    enable_ipv6: Option<bool>,
    /// `DigitalOcean` monitoring. On by default.
    #[arg(long, num_args = 0..=1, default_missing_value = "true", require_equals = true, value_name = "BOOL")]
    monitoring: Option<bool>,
    /// More `DigitalOcean` SSH key IDs, comma-separated.
    #[arg(long, value_delimiter = ',')]
    ssh_key_ids: Vec<u64>,
    #[command(flatten)]
    common: CreateCommon,
}

pub fn digitalocean(command: DigitalOcean, ui: Ui, json: bool) -> Result<()> {
    let list = |token: &Token, area: &str, noun: Noun, columns: &[Column]| {
        options(
            token,
            ui,
            json,
            &format!("digitalocean/{area}"),
            &noun,
            columns,
        )
    };
    match command {
        DigitalOcean::Regions(t) => list(&t, "regions", Noun("region", "regions"), DO_REGIONS),
        DigitalOcean::Sizes(t) => list(&t, "sizes", Noun("size", "sizes"), DO_SIZES),
        DigitalOcean::Images(t) => list(&t, "images", Noun("image", "images"), DO_IMAGES),
        DigitalOcean::SshKeys(t) => list(&t, "ssh-keys", Noun("SSH key", "SSH keys"), SSH_KEYS),
        DigitalOcean::Create(args) => {
            let mut body = args.common.body();
            put(&mut body, "region", Some(&args.region));
            put(&mut body, "size", Some(&args.size));
            put(&mut body, "image", Some(&args.image));
            put(&mut body, "enable_ipv6", args.enable_ipv6);
            put(&mut body, "monitoring", args.monitoring);
            put(
                &mut body,
                "digitalocean_ssh_key_ids",
                non_empty(args.ssh_key_ids),
            );
            let (client, label) = crate::client(&args.common.api)?;
            create(client, &label, ui, json, "DigitalOcean", body)?;
            Ok(())
        }
    }
}

#[derive(Subcommand)]
pub enum Vultr {
    /// List Vultr regions.
    Regions(Token),
    /// List Vultr plans.
    Plans(Token),
    /// List Vultr operating systems.
    Os(Token),
    /// List the SSH keys of the Vultr account.
    SshKeys(Token),
    /// Create a server at Vultr and add it to Coolify.
    Create(VultrCreate),
}

#[derive(Args)]
pub struct VultrCreate {
    /// The region ID, from `vultr regions`.
    #[arg(long)]
    region: String,
    /// The plan ID, from `vultr plans`.
    #[arg(long)]
    plan: String,
    /// The operating system ID, from `vultr os`.
    #[arg(long)]
    os_id: u64,
    /// A public IPv6 address. On by default.
    #[arg(long, num_args = 0..=1, default_missing_value = "true", require_equals = true, value_name = "BOOL")]
    enable_ipv6: Option<bool>,
    /// No public IPv4 address.
    #[arg(long)]
    disable_public_ipv4: bool,
    /// More Vultr SSH key IDs, comma-separated.
    #[arg(long, value_delimiter = ',')]
    ssh_key_ids: Vec<String>,
    #[command(flatten)]
    common: CreateCommon,
}

pub fn vultr(command: Vultr, ui: Ui, json: bool) -> Result<()> {
    let list = |token: &Token, area: &str, noun: Noun, columns: &[Column]| {
        options(token, ui, json, &format!("vultr/{area}"), &noun, columns)
    };
    match command {
        Vultr::Regions(t) => list(&t, "regions", Noun("region", "regions"), VULTR_REGIONS),
        Vultr::Plans(t) => list(&t, "plans", Noun("plan", "plans"), VULTR_PLANS),
        Vultr::Os(t) => {
            let noun = Noun("operating system", "operating systems");
            list(&t, "os", noun, VULTR_OS)
        }
        Vultr::SshKeys(t) => list(&t, "ssh-keys", Noun("SSH key", "SSH keys"), VULTR_SSH_KEYS),
        Vultr::Create(args) => {
            let mut body = args.common.body();
            put(&mut body, "region", Some(&args.region));
            put(&mut body, "plan", Some(&args.plan));
            put(&mut body, "os_id", Some(args.os_id));
            put(&mut body, "enable_ipv6", args.enable_ipv6);
            put(
                &mut body,
                "disable_public_ipv4",
                args.disable_public_ipv4.then_some(true),
            );
            put(&mut body, "vultr_ssh_key_ids", non_empty(args.ssh_key_ids));
            let (client, label) = crate::client(&args.common.api)?;
            create(client, &label, ui, json, "Vultr", body)?;
            Ok(())
        }
    }
}

// Hostinger: `create` buys a VPS, so it asks first, and it is sent once.

#[derive(Subcommand)]
pub enum Hostinger {
    /// List Hostinger data centers.
    DataCenters(Token),
    /// List Hostinger VPS plans and prices, one row per billing option. Use
    /// the ITEM ID as `create --item-id`.
    #[command(alias = "plans")]
    Catalog(Token),
    /// List Hostinger operating system templates.
    Templates(Token),
    /// List the SSH keys of the Hostinger account.
    SshKeys(Token),
    /// List Hostinger post-install scripts.
    PostInstallScripts(Token),
    /// Buy a Hostinger VPS and add it to Coolify. It costs money and renews
    /// until you cancel it, so it asks first; --yes skips the question.
    #[command(after_help = "\
Example:
  coolify server hostinger catalog TOKEN_UUID
  coolify server hostinger create --cloud-token TOKEN_UUID --item-id hostingercom-vps-kvm1-usd-1m \\
    --data-center-id 9 --template-id 1002 --private-key KEY_UUID")]
    Create(HostingerCreate),
}

#[derive(Args)]
pub struct HostingerCreate {
    /// The plan and billing period, the ITEM ID from `hostinger catalog`.
    #[arg(long)]
    item_id: String,
    /// The data center ID, from `hostinger data-centers`.
    #[arg(long)]
    data_center_id: u64,
    /// The operating system template ID, from `hostinger templates`.
    #[arg(long)]
    template_id: u64,
    /// Weekly Hostinger backups (extra cost).
    #[arg(long)]
    enable_backups: bool,
    /// More Hostinger SSH key IDs, comma-separated.
    #[arg(long, value_delimiter = ',')]
    ssh_key_ids: Vec<u64>,
    /// A post-install script ID, from `hostinger post-install-scripts`.
    #[arg(long)]
    post_install_script_id: Option<u64>,
    /// Don't ask. Needed without a terminal.
    #[arg(long, short, alias = "force", short_alias = 'f')]
    yes: bool,
    #[command(flatten)]
    common: HostingerCommon,
}

/// `CreateCommon` without `--cloud-init`, which Hostinger doesn't take.
#[derive(Args)]
pub struct HostingerCommon {
    /// The UUID of the cloud provider token in Coolify.
    #[arg(long, value_parser = resource::uuid)]
    cloud_token: String,
    /// The UUID of the private key that Coolify connects with.
    #[arg(long, value_parser = resource::uuid)]
    private_key: String,
    /// A name for the server. Without it, Coolify makes one up.
    #[arg(long)]
    name: Option<String>,
    /// Check the server and install Docker when it is running.
    #[arg(long)]
    validate: bool,
    #[command(flatten)]
    api: ApiArgs,
}

const HOSTINGER_DATA_CENTERS: &[Column] = &[
    col("ID", "id"),
    col("NAME", "name"),
    col("LOCATION", "location"),
    col("CITY", "city"),
    col("CONTINENT", "continent"),
];
const HOSTINGER_TEMPLATES: &[Column] = &[
    col("ID", "id"),
    col("NAME", "name"),
    col("DESCRIPTION", "description"),
];
const ID_NAME: &[Column] = &[col("ID", "id"), col("NAME", "name")];
const HOSTINGER_PRICES: &[Column] = &[
    col("ITEM ID", "item_id"),
    col("PLAN", "plan"),
    col("CPUS", "cpus"),
    col("MEMORY", "memory"),
    col("DISK", "disk_space"),
    col("PRICE", "price"),
    col("FIRST PERIOD", "first_period_price"),
    col("PERIOD", "period"),
];

/// One row per billing option of each catalog item, with prices in the
/// currency's main unit instead of cents.
fn hostinger_prices(items: &[Value]) -> Vec<Value> {
    let money = |cents: &Value, currency: &Value| {
        cents.as_i64().map_or(Value::Null, |c| {
            let currency = currency.as_str().unwrap_or_default();
            Value::String(
                format!("{currency} {}.{:02}", c / 100, c % 100)
                    .trim()
                    .to_owned(),
            )
        })
    };
    items
        .iter()
        .flat_map(|item| {
            item["prices"].as_array().into_iter().flatten().map(move |price| {
                json!({
                    "item_id": price["id"],
                    "plan": item["name"],
                    "cpus": item["metadata"]["cpus"],
                    "memory": item["metadata"]["memory"],
                    "disk_space": item["metadata"]["disk_space"],
                    "price": money(&price["price"], &price["currency"]),
                    "first_period_price": money(&price["first_period_price"], &price["currency"]),
                    "period": format!("{} {}", price["period"], price["period_unit"].as_str().unwrap_or_default()).trim(),
                })
            })
        })
        .collect()
}

pub fn hostinger(command: Hostinger, ui: Ui, json: bool) -> Result<()> {
    let list = |token: &Token, area: &str, noun: Noun, columns: &[Column]| {
        options(
            token,
            ui,
            json,
            &format!("hostinger/{area}"),
            &noun,
            columns,
        )
    };
    match command {
        Hostinger::DataCenters(t) => list(
            &t,
            "data-centers",
            Noun("data center", "data centers"),
            HOSTINGER_DATA_CENTERS,
        ),
        Hostinger::Templates(t) => list(
            &t,
            "templates",
            Noun("template", "templates"),
            HOSTINGER_TEMPLATES,
        ),
        Hostinger::SshKeys(t) => list(&t, "ssh-keys", Noun("SSH key", "SSH keys"), ID_NAME),
        Hostinger::PostInstallScripts(t) => list(
            &t,
            "post-install-scripts",
            Noun("script", "scripts"),
            ID_NAME,
        ),
        Hostinger::Catalog(t) => {
            let (client, label) = crate::client(&t.api)?;
            let path = format!(
                "/hostinger/catalog?cloud_provider_token_uuid={}",
                t.cloud_token
            );
            let value =
                resource::fetch(client, ui, &format!("Looking up plans on {label}…"), path)?;
            let items = value.as_array().ok_or_else(|| {
                Error::api(format!("{label} sent an answer this CLI can't read."))
            })?;
            if json {
                outln!("{value}");
            } else {
                let rows = hostinger_prices(items);
                resource::table(
                    ui,
                    &label,
                    &Noun("billing option", "billing options"),
                    &rows,
                    HOSTINGER_PRICES,
                );
            }
            Ok(())
        }
        Hostinger::Create(args) => hostinger_create(args, ui, json),
    }
}

fn hostinger_create(args: HostingerCreate, ui: Ui, json: bool) -> Result<()> {
    let question = format!(
        "Buy a Hostinger VPS ({})? It is billed to your Hostinger account and renews until you cancel it.",
        args.item_id
    );
    resource::confirm(ui, args.yes, "server hostinger create", &question)?;
    let common = &args.common;
    let mut body = Map::new();
    put(
        &mut body,
        "cloud_provider_token_uuid",
        Some(&common.cloud_token),
    );
    put(&mut body, "private_key_uuid", Some(&common.private_key));
    put(&mut body, "name", common.name.as_ref());
    put(&mut body, "instant_validate", Some(common.validate));
    put(&mut body, "item_id", Some(&args.item_id));
    put(&mut body, "data_center_id", Some(args.data_center_id));
    put(&mut body, "template_id", Some(args.template_id));
    put(
        &mut body,
        "enable_backups",
        args.enable_backups.then_some(true),
    );
    put(&mut body, "public_key_ids", non_empty(args.ssh_key_ids));
    put(
        &mut body,
        "post_install_script_id",
        args.post_install_script_id,
    );
    let (client, label) = crate::client(&common.api)?;
    // The request goes out once and is never repeated: a second try could
    // buy a second server.
    let check = "Check the order in your Hostinger account before you try again, so you don't buy a second server.";
    // A 202 (payment still processing) or a failure may still have bought
    // a VPS, so both point to the Hostinger account.
    create(client, &label, ui, json, "Hostinger", body).map_err(|e| match e.kind() {
        Kind::Api | Kind::Network => e.hint(check),
        _ => e,
    })?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{
        HETZNER_FIREWALLS, HETZNER_IMAGES, HETZNER_LOCATIONS, HETZNER_NETWORKS, HETZNER_TYPES,
        SSH_KEYS, hostinger_prices,
    };
    use serde_json::{Value, json};

    /// The Hetzner tables read only keys that the pinned API schema has.
    #[test]
    fn hetzner_columns_match_openapi() {
        let spec: Value = serde_json::from_str(
            &std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/openapi/coolify.json"))
                .unwrap(),
        )
        .unwrap();
        for (area, columns) in [
            ("locations", HETZNER_LOCATIONS),
            ("server-types", HETZNER_TYPES),
            ("images", HETZNER_IMAGES),
            ("ssh-keys", SSH_KEYS),
            ("firewalls", HETZNER_FIREWALLS),
            ("networks", HETZNER_NETWORKS),
        ] {
            let schema = &spec["paths"][format!("/hetzner/{area}")]["get"]["responses"]["200"]["content"]
                ["application/json"]["schema"];
            for c in columns {
                assert!(
                    !schema["items"]["properties"][c.key].is_null(),
                    "{area} has no {}",
                    c.key
                );
            }
        }
    }

    #[test]
    fn hostinger_catalog_has_a_row_per_price() {
        let catalog = json!([{
            "id": "vps-kvm1", "name": "KVM 1", "metadata": {"cpus": "1", "memory": "4096", "disk_space": "51200"},
            "prices": [
                {"id": "kvm1-usd-1m", "currency": "USD", "price": 1399, "first_period_price": 499, "period": 1, "period_unit": "month"},
                {"id": "kvm1-usd-12m", "currency": "USD", "price": 10788, "first_period_price": 5988, "period": 12, "period_unit": "month"}
            ]
        }]);
        let rows = hostinger_prices(catalog.as_array().unwrap());
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0]["item_id"], "kvm1-usd-1m");
        assert_eq!(rows[0]["price"], "USD 13.99");
        assert_eq!(rows[0]["first_period_price"], "USD 4.99");
        assert_eq!(rows[1]["period"], "12 month");
    }
}

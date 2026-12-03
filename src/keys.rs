//! Credentials that Coolify keeps: `coolify private-key`, `cloud-token`,
//! and `integration-token`.

use crate::{
    ApiArgs,
    error::{Error, Result},
    resource::{self, Column, Noun, Owner, Target, col, put},
    ui::Ui,
};
use clap::{Subcommand, ValueEnum};
use serde::Serialize;
use serde_json::{Map, Value};
use ureq::http::Method;

const INTEGRATION_BASE: &str = "/security/integration-tokens";

const PRIVATE_KEY: Owner = Owner {
    path: "security/keys",
    command: "private-key",
};
const CLOUD_TOKEN: Owner = Owner {
    path: "cloud-tokens",
    command: "cloud-token",
};
const INTEGRATION_TOKEN: Owner = Owner {
    path: "security/integration-tokens",
    command: "integration-token",
};

const KEYS: &[Column] = &[
    col("UUID", "uuid"),
    col("NAME", "name"),
    col("FINGERPRINT", "fingerprint"),
    col("GIT", "is_git_related"),
    col("DESCRIPTION", "description"),
];
const KEY_FIELDS: &[Column] = &[
    col("UUID", "uuid"),
    col("Name", "name"),
    col("Description", "description"),
    col("Fingerprint", "fingerprint"),
    col("Public key", "public_key"),
    col("Private key", "private_key"),
    col("Used by Git", "is_git_related"),
];
const CLOUD_TOKENS: &[Column] = &[
    col("UUID", "uuid"),
    col("NAME", "name"),
    col("PROVIDER", "provider"),
    col("SERVERS", "servers_count"),
];
const INTEGRATION_TOKENS: &[Column] = &[
    col("UUID", "uuid"),
    col("NAME", "name"),
    col("PROVIDER", "provider"),
    col("CAPABILITIES", "capabilities"),
    col("ZONES", "dns_zones_count"),
];

/// Sends a change to `/{kind}/{uuid}{suffix}` and reports it.
fn send(
    target: &mut Target,
    kind: &Owner,
    ui: Ui,
    request: (Method, &str, Option<Map<String, Value>>),
    message: &str,
) -> Result<Value> {
    let (method, suffix, body) = request;
    let (client, label) = target.connect(kind)?;
    let path = format!("{}{suffix}", kind.base(&target.uuid));
    let request = (method, path, body.map(Value::Object));
    resource::change(client, &label, ui, request, message)
}

/// Asks, then deletes the resource.
fn delete(
    target: &mut Target,
    kind: &Owner,
    ui: Ui,
    what: &str,
    command: &str,
    yes: bool,
) -> Result<()> {
    let what = format!("{what} {}", target.uuid);
    resource::confirm(ui, yes, command, &format!("Delete {what}?"))?;
    send(
        target,
        kind,
        ui,
        (Method::DELETE, "", None),
        &format!("Deleted {what}."),
    )?;
    Ok(())
}

// Private keys -----------------------------------------------------------

#[derive(Subcommand)]
pub enum PrivateKey {
    /// List private keys. The keys themselves show with -s.
    List(ApiArgs),
    /// Show a private key.
    Get(Target),
    /// Add a private key.
    #[command(after_help = "\
The key is a file path, `-` for stdin, or the key itself:
  coolify private-key add deploy ~/.ssh/id_ed25519
  coolify private-key add deploy - < ~/.ssh/id_ed25519")]
    Add {
        /// The name of the key.
        name: String,
        /// The key: a file, `-` for stdin, or the PEM text.
        key: String,
        /// The description.
        #[arg(long)]
        description: Option<String>,
        #[command(flatten)]
        api: ApiArgs,
    },
    /// Change a private key. Only the given values change.
    #[command(group(clap::ArgGroup::new("change").required(true).multiple(true).args(["name", "description", "private_key"])))]
    Update {
        #[command(flatten)]
        target: Target,
        /// The new name.
        #[arg(long)]
        name: Option<String>,
        /// The new description.
        #[arg(long)]
        description: Option<String>,
        /// A new key: a file, `-` for stdin, or the PEM text.
        #[arg(long)]
        private_key: Option<String>,
    },
    /// Delete a private key. It asks first; --yes skips the question.
    #[command(alias = "delete")]
    Remove {
        #[command(flatten)]
        target: Target,
        /// Don't ask. Needed without a terminal.
        #[arg(long, short, alias = "force", short_alias = 'f')]
        yes: bool,
    },
}

pub fn private_key(command: PrivateKey, ui: Ui) -> Result<()> {
    let noun = Noun("private key", "private keys");
    match command {
        PrivateKey::List(api) => {
            let (client, label) = crate::client(&api)?;
            resource::list(client, &label, ui, &noun, "/security/keys", KEYS)
        }
        PrivateKey::Get(mut t) => {
            let (client, label) = t.connect(&PRIVATE_KEY)?;
            resource::show(
                client,
                &label,
                ui,
                &noun,
                &format!("/security/keys/{}", t.uuid),
                KEY_FIELDS,
            )
        }
        PrivateKey::Add {
            name,
            key,
            description,
            api,
        } => {
            let mut body = Map::new();
            put(&mut body, "name", Some(&name));
            put(&mut body, "description", description);
            put(
                &mut body,
                "private_key",
                Some(resource::file_or_text(&key)?),
            );
            let answer = resource::change_at(
                &api,
                ui,
                (Method::POST, "/security/keys".into(), Some(body)),
                &format!("Added private key {name}."),
            )?;
            crate::app::print_uuid(ui, &answer["uuid"], "Its UUID");
            Ok(())
        }
        PrivateKey::Update {
            mut target,
            name,
            description,
            private_key,
        } => {
            let mut body = Map::new();
            put(&mut body, "name", name);
            put(&mut body, "description", description);
            if let Some(key) = private_key {
                put(
                    &mut body,
                    "private_key",
                    Some(resource::file_or_text(&key)?),
                );
            }
            let message = format!("Updated private key {}.", target.uuid);
            send(
                &mut target,
                &PRIVATE_KEY,
                ui,
                (Method::PATCH, "", Some(body)),
                &message,
            )?;
            Ok(())
        }
        PrivateKey::Remove { mut target, yes } => delete(
            &mut target,
            &PRIVATE_KEY,
            ui,
            "private key",
            "private-key remove",
            yes,
        ),
    }
}

// Cloud provider tokens --------------------------------------------------

#[derive(Clone, Copy, ValueEnum, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum CloudProvider {
    Hetzner,
    Digitalocean,
    Vultr,
    Hostinger,
}

#[derive(clap::Args)]
pub struct CloudTokenCreate {
    /// The cloud provider.
    #[arg(long, value_enum)]
    provider: CloudProvider,
    /// A name for the token in Coolify.
    #[arg(long)]
    name: String,
    /// The provider's API token, or `-` to read it from stdin.
    #[arg(long)]
    provider_token: Option<String>,
    #[command(flatten)]
    api: ApiArgs,
}

#[derive(Subcommand)]
pub enum CloudToken {
    /// List cloud provider tokens.
    List(ApiArgs),
    /// Show a cloud provider token.
    Get(Target),
    /// Save the API token of a cloud provider.
    #[command(after_help = "\
At a terminal it asks for the token, hidden. Elsewhere, pipe it in:
  printf '%s' \"$TOKEN\" | coolify cloud-token create --provider hetzner --name prod --provider-token -")]
    Create(Box<CloudTokenCreate>),
    /// Rename a cloud provider token.
    Update {
        #[command(flatten)]
        target: Target,
        /// The new name.
        #[arg(long)]
        name: String,
    },
    /// Delete a cloud provider token. It asks first; --yes skips the
    /// question.
    Delete {
        #[command(flatten)]
        target: Target,
        /// Don't ask. Needed without a terminal.
        #[arg(long, short, alias = "force", short_alias = 'f')]
        yes: bool,
    },
    /// Check that a cloud provider token works.
    Validate(Target),
}

pub fn cloud_token(command: CloudToken, ui: Ui) -> Result<()> {
    let noun = Noun("cloud token", "cloud tokens");
    match command {
        CloudToken::List(api) => {
            let (client, label) = crate::client(&api)?;
            resource::list(client, &label, ui, &noun, "/cloud-tokens", CLOUD_TOKENS)
        }
        CloudToken::Get(mut t) => {
            let (client, label) = t.connect(&CLOUD_TOKEN)?;
            resource::show(
                client,
                &label,
                ui,
                &noun,
                &format!("/cloud-tokens/{}", t.uuid),
                CLOUD_TOKENS,
            )
        }
        CloudToken::Create(args) => cloud_token_create(*args, ui),
        CloudToken::Update { mut target, name } => {
            let mut body = Map::new();
            put(&mut body, "name", Some(&name));
            let message = format!("Renamed cloud token {}.", target.uuid);
            send(
                &mut target,
                &CLOUD_TOKEN,
                ui,
                (Method::PATCH, "", Some(body)),
                &message,
            )?;
            Ok(())
        }
        CloudToken::Delete { mut target, yes } => delete(
            &mut target,
            &CLOUD_TOKEN,
            ui,
            "cloud token",
            "cloud-token delete",
            yes,
        ),
        CloudToken::Validate(mut target) => {
            let message = format!("Checked cloud token {}.", target.uuid);
            let answer = send(
                &mut target,
                &CLOUD_TOKEN,
                ui,
                (Method::POST, "/validate", None),
                &message,
            )?;
            if answer["valid"] == false {
                let message = answer["message"]
                    .as_str()
                    .unwrap_or("The provider rejected it.");
                return Err(Error::auth(format!(
                    "Cloud token {} doesn't work: {message}",
                    target.uuid
                )));
            }
            Ok(())
        }
    }
}

// Integration tokens -----------------------------------------------------

#[derive(Clone, Copy, ValueEnum, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum IntegrationProvider {
    /// DNS records.
    Cloudflare,
    /// Secrets.
    Doppler,
    /// Secrets.
    Infisical,
    /// Secrets.
    Vault,
}

#[derive(clap::Args)]
pub struct IntegrationCreate {
    /// The provider of the token.
    #[arg(long, value_enum)]
    provider: IntegrationProvider,
    /// A name for the token in Coolify.
    #[arg(long)]
    name: String,
    /// Read the provider's token from stdin.
    #[arg(long)]
    provider_token_stdin: bool,
    /// What the token is for, comma-separated (for example dns).
    #[arg(long, value_delimiter = ',')]
    capabilities: Vec<String>,
    /// Create DNS records for new domains (Cloudflare).
    #[arg(long, num_args = 0..=1, default_missing_value = "true", require_equals = true, value_name = "BOOL")]
    automatic_dns: Option<bool>,
    /// Proxy new DNS records through Cloudflare.
    #[arg(long, num_args = 0..=1, default_missing_value = "true", require_equals = true, value_name = "BOOL")]
    proxied_dns: Option<bool>,
    /// Provider settings, as a JSON object.
    #[arg(long)]
    metadata: Option<String>,
    #[command(flatten)]
    api: ApiArgs,
}

#[derive(clap::Args)]
pub struct IntegrationUpdate {
    #[command(flatten)]
    target: Target,
    /// The new name.
    #[arg(long)]
    name: Option<String>,
    /// Read a new token from stdin.
    #[arg(long)]
    provider_token_stdin: bool,
    /// What the token is for, comma-separated (for example dns). It
    /// replaces the old list.
    #[arg(long, value_delimiter = ',')]
    capabilities: Vec<String>,
    /// Create DNS records for new domains (Cloudflare).
    #[arg(long, num_args = 0..=1, default_missing_value = "true", require_equals = true, value_name = "BOOL")]
    automatic_dns: Option<bool>,
    /// Proxy new DNS records through Cloudflare.
    #[arg(long, num_args = 0..=1, default_missing_value = "true", require_equals = true, value_name = "BOOL")]
    proxied_dns: Option<bool>,
    /// Provider settings, as a JSON object.
    #[arg(long)]
    metadata: Option<String>,
}

#[derive(Subcommand)]
pub enum IntegrationToken {
    /// List integration tokens (DNS and secret managers).
    List(ApiArgs),
    /// Show an integration token.
    Get(Target),
    /// Save an integration token and check it. At a terminal it asks for
    /// the token, hidden; elsewhere use --provider-token-stdin.
    Create(Box<IntegrationCreate>),
    /// Change an integration token. Only the given values change.
    Update(Box<IntegrationUpdate>),
    /// Delete an integration token. It asks first; --yes skips the
    /// question.
    Delete {
        #[command(flatten)]
        target: Target,
        /// Don't ask. Needed without a terminal.
        #[arg(long, short, alias = "force", short_alias = 'f')]
        yes: bool,
    },
    /// Load the DNS zones of a Cloudflare token again.
    SyncZones(Target),
}

/// The fields that create and update share.
fn integration_body(
    capabilities: Vec<String>,
    automatic_dns: Option<bool>,
    proxied_dns: Option<bool>,
    metadata: Option<&str>,
) -> Result<Map<String, Value>> {
    let mut body = Map::new();
    put(
        &mut body,
        "capabilities",
        (!capabilities.is_empty()).then_some(capabilities),
    );
    put(&mut body, "automatic_dns", automatic_dns);
    put(&mut body, "proxied_dns", proxied_dns);
    if let Some(metadata) = metadata {
        let object = resource::json_object(metadata)
            .map_err(|_| Error::config("--metadata needs a JSON object."))?;
        body.insert("metadata".to_owned(), Value::Object(object));
    }
    Ok(body)
}

pub fn integration_token(command: IntegrationToken, ui: Ui) -> Result<()> {
    let noun = Noun("integration token", "integration tokens");
    let base = INTEGRATION_BASE;
    match command {
        IntegrationToken::List(api) => {
            let (client, label) = crate::client(&api)?;
            resource::list(client, &label, ui, &noun, base, INTEGRATION_TOKENS)
        }
        IntegrationToken::Get(mut t) => {
            let (client, label) = t.connect(&INTEGRATION_TOKEN)?;
            resource::show(
                client,
                &label,
                ui,
                &noun,
                &format!("{base}/{}", t.uuid),
                INTEGRATION_TOKENS,
            )
        }
        IntegrationToken::Create(args) => integration_create(*args, ui),
        IntegrationToken::Update(args) => integration_update(*args, ui),
        IntegrationToken::Delete { mut target, yes } => delete(
            &mut target,
            &INTEGRATION_TOKEN,
            ui,
            "integration token",
            "integration-token delete",
            yes,
        ),
        IntegrationToken::SyncZones(mut target) => {
            send(
                &mut target,
                &INTEGRATION_TOKEN,
                ui,
                (Method::POST, "/sync-zones", None),
                "Loaded the DNS zones again.",
            )?;
            Ok(())
        }
    }
}

fn cloud_token_create(args: CloudTokenCreate, ui: Ui) -> Result<()> {
    let provider = args.provider;
    let name = args.name;
    let provider_token = args.provider_token;
    let api = args.api;
    let token = match provider_token.as_deref() {
        Some("-") => resource::secret(ui, true, "cloud-token create", "--provider-token", "")?,
        Some(token) => token.to_owned(),
        None => resource::secret(
            ui,
            false,
            "cloud-token create",
            "--provider-token",
            "The provider's API token",
        )?,
    };
    let mut body = Map::new();
    put(&mut body, "provider", Some(provider));
    put(&mut body, "name", Some(&name));
    put(&mut body, "token", Some(token));
    let answer = resource::change_at(
        &api,
        ui,
        (Method::POST, "/cloud-tokens".into(), Some(body)),
        &format!("Saved cloud token {name}."),
    )?;
    crate::app::print_uuid(ui, &answer["uuid"], "Its UUID");
    Ok(())
}

fn integration_create(args: IntegrationCreate, ui: Ui) -> Result<()> {
    let base = INTEGRATION_BASE;
    let provider = args.provider;
    let name = args.name;
    let provider_token_stdin = args.provider_token_stdin;
    let capabilities = args.capabilities;
    let automatic_dns = args.automatic_dns;
    let proxied_dns = args.proxied_dns;
    let metadata = args.metadata;
    let api = args.api;
    let mut body = integration_body(
        capabilities,
        automatic_dns,
        proxied_dns,
        metadata.as_deref(),
    )?;
    let token = resource::secret(
        ui,
        provider_token_stdin,
        "integration-token create",
        "--provider-token-stdin",
        "The provider's token",
    )?;
    put(&mut body, "provider", Some(provider));
    put(&mut body, "name", Some(&name));
    put(&mut body, "token", Some(token));
    let answer = resource::change_at(
        &api,
        ui,
        (Method::POST, base.into(), Some(body)),
        &format!("Saved integration token {name}."),
    )?;
    crate::app::print_uuid(ui, &answer["uuid"], "Its UUID");
    Ok(())
}

fn integration_update(args: IntegrationUpdate, ui: Ui) -> Result<()> {
    let mut target = args.target;
    let name = args.name;
    let provider_token_stdin = args.provider_token_stdin;
    let capabilities = args.capabilities;
    let automatic_dns = args.automatic_dns;
    let proxied_dns = args.proxied_dns;
    let metadata = args.metadata;
    let mut body = integration_body(
        capabilities,
        automatic_dns,
        proxied_dns,
        metadata.as_deref(),
    )?;
    put(&mut body, "name", name);
    if provider_token_stdin {
        put(
            &mut body,
            "token",
            Some(resource::secret(ui, true, "", "", "")?),
        );
    }
    if body.is_empty() {
        crate::needs("integration-token update", "a value to change");
    }
    let message = format!("Updated integration token {}.", target.uuid);
    send(
        &mut target,
        &INTEGRATION_TOKEN,
        ui,
        (Method::PATCH, "", Some(body)),
        &message,
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{CLOUD_TOKENS, INTEGRATION_TOKENS, KEY_FIELDS, KEYS};
    use serde_json::Value;

    #[test]
    fn columns_match_openapi() {
        let spec: Value = crate::openapi();
        let item = |path: &str| {
            let schema = &spec["paths"][path]["get"]["responses"]["200"]["content"]["application/json"]
                ["schema"]["items"];
            match schema["$ref"].as_str() {
                Some(r) => spec["components"]["schemas"]
                    [r.trim_start_matches("#/components/schemas/")]
                .clone(),
                None => schema.clone(),
            }
        };
        for (path, columns) in [
            ("/security/keys", KEYS),
            ("/security/keys", KEY_FIELDS),
            ("/cloud-tokens", CLOUD_TOKENS),
            ("/security/integration-tokens", INTEGRATION_TOKENS),
        ] {
            let schema = item(path);
            for c in columns {
                assert!(
                    !schema["properties"][c.key].is_null(),
                    "{path} has no {}",
                    c.key
                );
            }
        }
    }
}

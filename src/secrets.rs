//! The external secret manager (Doppler, Infisical, Vault) of an
//! application, service, or database: `coolify app secret-manager`, and
//! later `service secret-manager` and `database secret-manager`.

use crate::{
    error::{Error, Result},
    resource::{self, Owner, Target, put},
    ui::Ui,
};
use clap::Subcommand;
use serde_json::{Map, Value};
use ureq::http::Method;

#[derive(Subcommand)]
pub enum SecretManager {
    /// Show the linked secret manager and the tokens that can be linked.
    Get(Target),
    /// Link a secret manager token, or change the token or its settings.
    #[command(after_help = "\
Settings by provider (--settings, a JSON object):
  doppler    {\"project\":\"...\",\"config\":\"...\"} (for service account tokens)
  infisical  {\"project_id\":\"...\",\"environment\":\"...\",\"secret_path\":\"/optional\"}
  vault      {\"mount\":\"...\",\"path\":\"...\"}

Create the token first with: coolify integration-token create")]
    Set {
        #[command(flatten)]
        target: Target,
        /// The secret manager token of the team.
        #[arg(long, value_parser = resource::uuid)]
        integration_token: String,
        /// The provider settings, as a JSON object.
        #[arg(long)]
        settings: Option<String>,
    },
    /// Remove the link. Existing `{{vault.*}}` variables stay and fail the
    /// next deployment until you remove them. It asks first.
    #[command(alias = "unlink")]
    Unset {
        #[command(flatten)]
        target: Target,
        /// Don't ask. Needed without a terminal.
        #[arg(long, short, alias = "force", short_alias = 'f')]
        yes: bool,
    },
    /// List the key names in the linked source. Values are never shown.
    Keys(Target),
    /// Add a `{{vault.KEY}}` variable for one key of the source.
    Reference {
        #[command(flatten)]
        target: Target,
        key: String,
    },
    /// Add a `{{vault.KEY}}` variable for every key that has none yet.
    Import(Target),
}

pub fn run(owner: &Owner, command: SecretManager, ui: Ui, json: bool) -> Result<()> {
    let send =
        |target: &Target, request: (Method, &str, Option<Map<String, Value>>), message: &str| {
            let (method, suffix, body) = request;
            let (client, label) = crate::client(&target.api)?;
            let path = format!("{}/secret-manager{suffix}", owner.base(&target.uuid));
            resource::change(
                client,
                &label,
                ui,
                json,
                (method, path, body.map(Value::Object)),
                message,
            )
        };
    match command {
        SecretManager::Get(target) => {
            let (client, label) = crate::client(&target.api)?;
            let path = format!("{}/secret-manager", owner.base(&target.uuid));
            resource::show_all(client, &label, ui, json, "secret manager", &path)
        }
        SecretManager::Set {
            target,
            integration_token,
            settings,
        } => {
            let mut body = Map::new();
            put(
                &mut body,
                "integration_token_uuid",
                Some(&integration_token),
            );
            if let Some(settings) = settings {
                let settings = resource::json_object(&settings).map_err(|_| {
                    Error::config("--settings needs a JSON object.")
                        .hint(r#"For example: --settings '{"mount":"secret","path":"apps/web"}'"#)
                })?;
                body.insert("settings".to_owned(), Value::Object(settings));
            }
            send(
                &target,
                (Method::PATCH, "", Some(body)),
                "Linked the secret manager.",
            )?;
            Ok(())
        }
        SecretManager::Unset { target, yes } => {
            let command = format!("{} secret-manager unset", owner.command);
            let question =
                "Remove the secret manager? Its {{vault.*}} variables fail the next deployment.";
            resource::confirm(ui, yes, &command, question)?;
            send(
                &target,
                (Method::DELETE, "", None),
                "Removed the secret manager.",
            )?;
            Ok(())
        }
        SecretManager::Keys(target) => keys(owner, &target, ui, json),
        SecretManager::Reference { target, key } => {
            let mut body = Map::new();
            put(&mut body, "key", Some(&key));
            send(
                &target,
                (Method::POST, "/references", Some(body)),
                &format!("Added {{{{vault.{key}}}}}."),
            )?;
            Ok(())
        }
        SecretManager::Import(target) => {
            let answer = send(
                &target,
                (Method::POST, "/import", None),
                "Imported the keys.",
            )?;
            if !json && ui.rich() {
                let count = |key: &str| answer[key].as_array().map_or(0, Vec::len);
                ui.note(&format!(
                    "{} added, {} skipped.",
                    count("imported"),
                    count("skipped")
                ));
            }
            Ok(())
        }
    }
}

/// Prints the key names of the linked source, one per line.
fn keys(owner: &Owner, target: &Target, ui: Ui, json: bool) -> Result<()> {
    let (client, label) = crate::client(&target.api)?;
    let message = format!("Looking up the keys on {label}…");
    let path = format!("{}/secret-manager/keys", owner.base(&target.uuid));
    let value = resource::fetch(client, ui, &message, path)?;
    if json {
        outln!("{value}");
        return Ok(());
    }
    let keys = value["keys"]
        .as_array()
        .ok_or_else(|| Error::api(format!("{label} sent an answer this CLI can't read.")))?;
    for key in keys.iter().filter_map(Value::as_str) {
        outln!("{}", crate::resource::safe(key));
    }
    Ok(())
}

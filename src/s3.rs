//! `coolify s3` (S3, SFTP, FTPS, and `WebDAV` backup storages) and `coolify
//! cloud-init` (scripts for new cloud servers).

use crate::{
    ApiArgs,
    error::{Error, Result},
    resource::{self, Column, Noun, Target, col, put},
    ui::Ui,
};
use clap::{Args, Subcommand, ValueEnum};
use serde::Serialize;
use serde_json::{Map, Value};
use ureq::http::Method;

const STORAGES: &[Column] = &[
    col("UUID", "uuid"),
    col("NAME", "name"),
    col("TYPE", "type"),
    col("ENDPOINT", "endpoint"),
    col("BUCKET", "bucket"),
    col("REGION", "region"),
    col("USABLE", "is_usable"),
];

#[derive(Clone, Copy, ValueEnum, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    S3,
    Sftp,
    Ftps,
    Webdav,
}

#[derive(Subcommand)]
pub enum S3 {
    /// List backup storages.
    List(ApiArgs),
    /// Show a backup storage.
    Get(Target),
    /// Add a backup storage.
    #[command(after_help = "\
The secret key in an argument shows up in shell history. Pipe it in:
  printf '%s' \"$SECRET\" | coolify s3 create --name backups --endpoint https://s3.example.com \\
    --bucket coolify --region eu-central-1 --key KEY_ID --secret -")]
    Create(Box<Fields>),
    /// Change a backup storage. Only the given values change.
    Update {
        #[command(flatten)]
        target: Target,
        #[arg(long)]
        name: Option<String>,
        #[command(flatten)]
        changes: Changes,
    },
    /// Delete a backup storage. It asks first; --yes skips the question.
    #[command(alias = "remove")]
    Delete {
        #[command(flatten)]
        target: Target,
        /// Don't ask. Needed without a terminal.
        #[arg(long, short, alias = "force", short_alias = 'f')]
        yes: bool,
    },
    /// Check that Coolify can reach a backup storage.
    Validate(Target),
}

#[derive(Args)]
pub struct Fields {
    #[arg(long)]
    name: String,
    /// The endpoint URL.
    #[arg(long)]
    endpoint: String,
    /// The access key ID (or user name).
    #[arg(long)]
    key: String,
    /// The kind of storage. The default is s3.
    #[arg(long = "type", value_enum)]
    kind: Option<Kind>,
    #[command(flatten)]
    changes: Changes,
    #[command(flatten)]
    api: ApiArgs,
}

/// The values that create and update share.
#[derive(Args)]
pub struct Changes {
    #[arg(long)]
    description: Option<String>,
    #[arg(long)]
    bucket: Option<String>,
    #[arg(long)]
    region: Option<String>,
    /// The secret access key (or password), or `-` to read it from stdin.
    #[arg(long)]
    secret: Option<String>,
    /// Use path-style URLs (`endpoint/bucket`).
    #[arg(long, num_args = 0..=1, default_missing_value = "true", require_equals = true, value_name = "BOOL")]
    use_path_style_endpoint: Option<bool>,
    /// Don't check the TLS certificate.
    #[arg(long, num_args = 0..=1, default_missing_value = "true", require_equals = true, value_name = "BOOL")]
    skip_tls_verification: Option<bool>,
    /// The private key of an SFTP storage.
    #[arg(long, value_parser = resource::uuid)]
    private_key_uuid: Option<String>,
    /// Mark the storage as usable.
    #[arg(long, num_args = 0..=1, default_missing_value = "true", require_equals = true, value_name = "BOOL")]
    usable: Option<bool>,
}

impl Changes {
    fn put(&self, body: &mut Map<String, Value>) -> Result<()> {
        put(body, "description", self.description.as_ref());
        put(body, "bucket", self.bucket.as_ref());
        put(body, "region", self.region.as_ref());
        if let Some(secret) = &self.secret {
            put(body, "secret", Some(resource::value_or_stdin(secret)?));
        }
        put(
            body,
            "use_path_style_endpoint",
            self.use_path_style_endpoint,
        );
        put(body, "skip_tls_verification", self.skip_tls_verification);
        put(body, "private_key_uuid", self.private_key_uuid.as_ref());
        put(body, "is_usable", self.usable);
        Ok(())
    }
}

fn create(fields: &Fields, ui: Ui, json: bool) -> Result<()> {
    let mut body = Map::new();
    put(&mut body, "name", Some(&fields.name));
    put(&mut body, "endpoint", Some(&fields.endpoint));
    put(&mut body, "key", Some(&fields.key));
    put(&mut body, "type", fields.kind);
    fields.changes.put(&mut body)?;
    let (client, label) = crate::client(&fields.api)?;
    let request = (
        Method::POST,
        "/s3-storages".to_owned(),
        Some(Value::Object(body)),
    );
    let answer = resource::change(
        client,
        &label,
        ui,
        json,
        request,
        &format!("Added storage {}.", fields.name),
    )?;
    crate::app::print_uuid(ui, json, &answer["uuid"], "Its UUID");
    Ok(())
}

pub fn run(command: S3, ui: Ui, json: bool) -> Result<()> {
    let noun = Noun("storage", "storages");
    match command {
        S3::List(api) => {
            let (client, label) = crate::client(&api)?;
            resource::list(client, &label, ui, json, &noun, "/s3-storages", STORAGES)
        }
        S3::Get(t) => {
            let (client, label) = crate::client(&t.api)?;
            resource::show(
                client,
                &label,
                ui,
                json,
                &noun,
                &format!("/s3-storages/{}", t.uuid),
                STORAGES,
            )
        }
        S3::Create(fields) => create(&fields, ui, json),
        S3::Update {
            target,
            name,
            changes,
        } => {
            let mut body = Map::new();
            put(&mut body, "name", name);
            changes.put(&mut body)?;
            if body.is_empty() {
                crate::needs("s3 update", "a value to change");
            }
            let (client, label) = crate::client(&target.api)?;
            let request = (
                Method::PATCH,
                format!("/s3-storages/{}", target.uuid),
                Some(Value::Object(body)),
            );
            resource::change(
                client,
                &label,
                ui,
                json,
                request,
                &format!("Updated storage {}.", target.uuid),
            )?;
            Ok(())
        }
        S3::Delete { target, yes } => {
            resource::confirm(
                ui,
                yes,
                "s3 delete",
                &format!("Delete storage {}?", target.uuid),
            )?;
            let (client, label) = crate::client(&target.api)?;
            let request = (
                Method::DELETE,
                format!("/s3-storages/{}", target.uuid),
                None,
            );
            resource::change(
                client,
                &label,
                ui,
                json,
                request,
                &format!("Deleted storage {}.", target.uuid),
            )?;
            Ok(())
        }
        S3::Validate(target) => {
            let (client, label) = crate::client(&target.api)?;
            let request = (
                Method::POST,
                format!("/s3-storages/{}/validate", target.uuid),
                None,
            );
            // Coolify answers 200 also when the check fails.
            let answer = resource::send(client, &label, ui, request)?;
            if answer["valid"] == false {
                let reason = answer["message"].as_str().unwrap_or("the check failed");
                return Err(Error::api(format!(
                    "Coolify can't use storage {}: {reason}",
                    target.uuid
                )));
            }
            let message = format!("Coolify can reach storage {}.", target.uuid);
            resource::report(ui, json, &answer, &message);
            Ok(())
        }
    }
}

#[derive(Subcommand)]
pub enum CloudInit {
    /// List cloud-init scripts.
    List(ApiArgs),
    /// Show a cloud-init script.
    Get(Target),
    /// Save a cloud-init script for new cloud servers.
    #[command(group(clap::ArgGroup::new("source").required(true).args(["script", "script_file"])))]
    Create {
        #[arg(long)]
        name: String,
        /// The script, or `-` to read it from stdin.
        #[arg(long)]
        script: Option<String>,
        /// A file with the script, or `-` for stdin.
        #[arg(long)]
        script_file: Option<String>,
        #[command(flatten)]
        api: ApiArgs,
    },
    /// Change a cloud-init script. Only the given values change.
    #[command(group(clap::ArgGroup::new("change").required(true).multiple(true).args(["name", "script", "script_file"])))]
    Update {
        #[command(flatten)]
        target: Target,
        #[arg(long)]
        name: Option<String>,
        /// The script, or `-` to read it from stdin.
        #[arg(long, conflicts_with = "script_file")]
        script: Option<String>,
        /// A file with the script, or `-` for stdin.
        #[arg(long)]
        script_file: Option<String>,
    },
    /// Delete a cloud-init script. It asks first; --yes skips the question.
    Delete {
        #[command(flatten)]
        target: Target,
        /// Don't ask. Needed without a terminal.
        #[arg(long, short, alias = "force", short_alias = 'f')]
        yes: bool,
    },
}

/// The script from `--script` (`-` reads stdin, as for other values) or
/// from `--script-file` (a path, or `-` for stdin).
fn script(text: Option<String>, file: Option<&str>) -> Result<Option<String>> {
    match (text, file) {
        (Some(text), _) => resource::value_or_stdin(&text).map(Some),
        (None, Some(path)) => resource::read_text(path, 1 << 20).map(Some),
        (None, None) => Ok(None),
    }
}

/// The columns of `cloud-init list`; the scripts are long, so they are
/// in `get` and `--format json` only.
const SCRIPT_COLUMNS: &[Column] = &[
    col("UUID", "uuid"),
    col("NAME", "name"),
    col("UPDATED", "updated_at"),
];

fn cloud_init_list(api: &ApiArgs, ui: Ui, json: bool) -> Result<()> {
    let noun = Noun("script", "scripts");
    let (client, label) = crate::client(api)?;
    let value = resource::fetch(
        client,
        ui,
        &format!("Looking up scripts on {label}…"),
        "/cloud-init-scripts".into(),
    )?;
    if json {
        outln!("{value}");
        return Ok(());
    }
    let items = value
        .as_array()
        .ok_or_else(|| Error::api(format!("{label} sent an answer this CLI can't read.")))?;
    resource::table(ui, &label, &noun, items, SCRIPT_COLUMNS);
    Ok(())
}

pub fn cloud_init(command: CloudInit, ui: Ui, json: bool) -> Result<()> {
    match command {
        CloudInit::List(api) => cloud_init_list(&api, ui, json),
        CloudInit::Get(t) => {
            let (client, label) = crate::client(&t.api)?;
            resource::show_all(
                client,
                &label,
                ui,
                json,
                "script",
                &format!("/cloud-init-scripts/{}", t.uuid),
            )
        }
        CloudInit::Create {
            name,
            script: text,
            script_file,
            api,
        } => {
            let mut body = Map::new();
            put(&mut body, "name", Some(&name));
            put(&mut body, "script", script(text, script_file.as_deref())?);
            let (client, label) = crate::client(&api)?;
            let request = (
                Method::POST,
                "/cloud-init-scripts".to_owned(),
                Some(Value::Object(body)),
            );
            let answer = resource::change(
                client,
                &label,
                ui,
                json,
                request,
                &format!("Saved script {name}."),
            )?;
            crate::app::print_uuid(ui, json, &answer["uuid"], "Its UUID");
            Ok(())
        }
        CloudInit::Update {
            target,
            name,
            script: text,
            script_file,
        } => {
            let mut body = Map::new();
            put(&mut body, "name", name);
            put(&mut body, "script", script(text, script_file.as_deref())?);
            let (client, label) = crate::client(&target.api)?;
            let request = (
                Method::PATCH,
                format!("/cloud-init-scripts/{}", target.uuid),
                Some(Value::Object(body)),
            );
            resource::change(
                client,
                &label,
                ui,
                json,
                request,
                &format!("Updated script {}.", target.uuid),
            )?;
            Ok(())
        }
        CloudInit::Delete { target, yes } => {
            resource::confirm(
                ui,
                yes,
                "cloud-init delete",
                &format!("Delete script {}?", target.uuid),
            )?;
            let (client, label) = crate::client(&target.api)?;
            let request = (
                Method::DELETE,
                format!("/cloud-init-scripts/{}", target.uuid),
                None,
            );
            resource::change(
                client,
                &label,
                ui,
                json,
                request,
                &format!("Deleted script {}.", target.uuid),
            )?;
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::STORAGES;
    use serde_json::Value;

    #[test]
    fn columns_match_openapi() {
        let spec: Value = serde_json::from_str(
            &std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/openapi/coolify.json"))
                .unwrap(),
        )
        .unwrap();
        let schema = &spec["paths"]["/s3-storages"]["get"]["responses"]["200"]["content"]["application/json"]
            ["schema"]["items"];
        let schema = match schema["$ref"].as_str() {
            Some(r) => {
                &spec["components"]["schemas"][r.trim_start_matches("#/components/schemas/")]
            }
            None => schema,
        };
        for c in STORAGES {
            assert!(
                !schema["properties"][c.key].is_null(),
                "S3 storage has no {}",
                c.key
            );
        }
    }
}

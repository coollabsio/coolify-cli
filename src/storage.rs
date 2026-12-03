//! Storages (volumes and files) of an application, service, or database,
//! and their backup schedules: `coolify app storage`, `service storage`,
//! and `database storage`.

use crate::{
    error::Result,
    resource::{self, Column, Noun, Owner, Target, col, put},
    ui::Ui,
};
use clap::{Args, Subcommand, ValueEnum};
use serde::Serialize;
use serde_json::{Map, Value};
use ureq::http::Method;

const NOUN: Noun = Noun("storage", "storages");

const COLUMNS: &[Column] = &[
    col("UUID", "uuid"),
    col("TYPE", "type"),
    col("NAME", "name"),
    col("MOUNT PATH", "mount_path"),
    col("HOST PATH", "host_path"),
];

#[derive(Clone, Copy, ValueEnum, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    /// A Docker volume.
    Persistent,
    /// A file or a directory from the host.
    File,
}

#[derive(Subcommand)]
pub enum Storage {
    /// List the storages.
    List(Target),
    /// Add a storage.
    Create(Box<CreateArgs>),
    /// Change a storage. Only the given values change.
    Update(Box<UpdateArgs>),
    /// Delete a storage. It asks first; --yes skips the question.
    Delete {
        #[command(flatten)]
        target: Target,
        /// The storage, from `storage list`.
        #[arg(value_parser = resource::uuid)]
        storage: String,
        /// Don't ask. Needed without a terminal.
        #[arg(long, short, alias = "force", short_alias = 'f')]
        yes: bool,
    },
    /// Show the backup schedule of a volume (Coolify v4.8).
    GetBackup {
        #[command(flatten)]
        target: Target,
        /// The storage, from `storage list`.
        #[arg(value_parser = resource::uuid)]
        storage: String,
    },
    /// Set the backup schedule of a volume, replacing the old one.
    SetBackup(Box<SetBackup>),
    /// Delete the backup schedule of a volume. It asks first; --yes skips
    /// the question.
    DeleteBackup {
        #[command(flatten)]
        target: Target,
        /// The storage, from `storage list`.
        #[arg(value_parser = resource::uuid)]
        storage: String,
        /// Don't ask. Needed without a terminal.
        #[arg(long, short, alias = "force", short_alias = 'f')]
        yes: bool,
    },
    /// Back a volume up now.
    RunBackup {
        #[command(flatten)]
        target: Target,
        /// The storage, from `storage list`.
        #[arg(value_parser = resource::uuid)]
        storage: String,
    },
}

#[derive(Args)]
pub struct CreateArgs {
    #[command(flatten)]
    target: Target,
    /// The kind of storage: a Docker volume, or a file or directory from the
    /// host.
    #[arg(long = "type", value_enum)]
    kind: Kind,
    /// Where it is mounted in the container.
    #[arg(long)]
    mount_path: String,
    /// The volume name (persistent only).
    #[arg(long)]
    name: Option<String>,
    /// The file content (file only), or `-` to read it from stdin.
    #[arg(long)]
    content: Option<String>,
    /// Mount a directory instead of a file (file only; needs --fs-path).
    #[arg(long, requires = "fs_path")]
    is_directory: bool,
    /// The host directory (file only; needed with --is-directory).
    #[arg(long)]
    fs_path: Option<String>,
    /// The service application or database that gets the storage
    /// (services only).
    #[arg(long, value_parser = resource::uuid)]
    resource_uuid: Option<String>,
}

#[derive(Args)]
pub struct UpdateArgs {
    #[command(flatten)]
    target: Target,
    /// The storage, from `storage list`.
    #[arg(value_parser = resource::uuid, required_unless_present = "storage_flag")]
    storage: Option<String>,
    /// The storage, as in v1. The same as the STORAGE argument.
    #[arg(long = "uuid", value_name = "STORAGE", value_parser = resource::uuid, conflicts_with = "storage")]
    storage_flag: Option<String>,
    /// The kind of storage: a Docker volume, or a file or directory from the
    /// host.
    #[arg(long = "type", value_enum)]
    kind: Kind,
    /// Add a -pr-N suffix in preview deployments.
    #[arg(long, num_args = 0..=1, default_missing_value = "true", require_equals = true, value_name = "BOOL")]
    is_preview_suffix_enabled: Option<bool>,
    /// The volume name (persistent only).
    #[arg(long)]
    name: Option<String>,
    /// Where it is mounted in the container.
    #[arg(long)]
    mount_path: Option<String>,
    /// The file content (file only), or `-` to read it from stdin.
    #[arg(long)]
    content: Option<String>,
}

#[derive(Args)]
pub struct SetBackup {
    #[command(flatten)]
    target: Target,
    /// The volume, from `storage list`.
    #[arg(value_parser = resource::uuid)]
    storage: String,
    /// When to back up: a cron expression or a word such as daily.
    #[arg(long)]
    frequency: String,
    /// Run the schedule. On by default.
    #[arg(long, num_args = 0..=1, default_missing_value = "true", require_equals = true, value_name = "BOOL")]
    enabled: Option<bool>,
    /// Also save backups to S3.
    #[arg(long, num_args = 0..=1, default_missing_value = "true", require_equals = true, value_name = "BOOL")]
    save_s3: Option<bool>,
    /// Keep no backups on the server.
    #[arg(long, num_args = 0..=1, default_missing_value = "true", require_equals = true, value_name = "BOOL")]
    disable_local_backup: Option<bool>,
    /// Stop the resource during the backup.
    #[arg(long, num_args = 0..=1, default_missing_value = "true", require_equals = true, value_name = "BOOL")]
    stop_during_backup: Option<bool>,
    /// The S3 storage for --save-s3.
    #[arg(long, value_parser = resource::uuid)]
    s3_storage_uuid: Option<String>,
    /// More S3 storages, comma-separated.
    #[arg(long, value_delimiter = ',', value_parser = resource::uuid)]
    s3_storage_uuids: Vec<String>,
    /// How many backups to keep on the server.
    #[arg(long)]
    retention_amount_locally: Option<u32>,
    /// How many days to keep backups on the server.
    #[arg(long)]
    retention_days_locally: Option<u32>,
    /// The most storage for backups on the server, in GB.
    #[arg(long)]
    retention_max_storage_locally: Option<f64>,
    /// How many backups to keep on S3.
    #[arg(long)]
    retention_amount_s3: Option<u32>,
    /// How many days to keep backups on S3.
    #[arg(long)]
    retention_days_s3: Option<u32>,
    /// The most storage for backups on S3, in GB.
    #[arg(long)]
    retention_max_storage_s3: Option<f64>,
    /// The backup timeout in seconds.
    #[arg(long)]
    timeout: Option<u32>,
    /// Notify when no backup ran for this many days.
    #[arg(long)]
    missing_backup_notification_days: Option<u32>,
}

impl SetBackup {
    fn body(&self) -> Map<String, Value> {
        let mut body = Map::new();
        put(&mut body, "frequency", Some(&self.frequency));
        put(&mut body, "enabled", self.enabled);
        put(&mut body, "save_s3", self.save_s3);
        put(&mut body, "disable_local_backup", self.disable_local_backup);
        put(&mut body, "stop_during_backup", self.stop_during_backup);
        put(&mut body, "s3_storage_uuid", self.s3_storage_uuid.as_ref());
        let uuids = &self.s3_storage_uuids;
        put(
            &mut body,
            "s3_storage_uuids",
            (!uuids.is_empty()).then_some(uuids),
        );
        put(
            &mut body,
            "retention_amount_locally",
            self.retention_amount_locally,
        );
        put(
            &mut body,
            "retention_days_locally",
            self.retention_days_locally,
        );
        put(
            &mut body,
            "retention_max_storage_locally",
            self.retention_max_storage_locally,
        );
        put(&mut body, "retention_amount_s3", self.retention_amount_s3);
        put(&mut body, "retention_days_s3", self.retention_days_s3);
        put(
            &mut body,
            "retention_max_storage_s3",
            self.retention_max_storage_s3,
        );
        put(&mut body, "timeout", self.timeout);
        put(
            &mut body,
            "missing_backup_notification_days",
            self.missing_backup_notification_days,
        );
        body
    }
}

/// Sends a change to `{base}/storages{suffix}` and reports it.
fn send(
    owner: &Owner,
    target: &mut Target,
    ui: Ui,
    request: (Method, &str, Option<Map<String, Value>>),
    message: &str,
) -> Result<Value> {
    let (method, suffix, body) = request;
    let (client, label) = target.connect(owner)?;
    let path = format!("{}/storages{suffix}", owner.base(&target.uuid));
    let request = (method, path, body.map(Value::Object));
    resource::change(client, &label, ui, request, message)
}

/// File content from a flag, or from stdin for `-`.
fn content(input: Option<String>) -> Result<Option<String>> {
    match input.as_deref() {
        Some("-") => Ok(Some(resource::read_text("-", 1 << 20)?)),
        _ => Ok(input),
    }
}

/// The volumes and the files of a storage answer, as rows with a type.
fn rows(value: &Value) -> Option<Vec<Value>> {
    let mut rows = Vec::new();
    for (key, kind) in [
        ("persistent_storages", "persistent"),
        ("file_storages", "file"),
    ] {
        for item in value[key].as_array()? {
            // An item that isn't an object makes the answer unreadable.
            let mut item = item.as_object()?.clone();
            item.insert("type".into(), Value::String(kind.to_owned()));
            if kind == "file" {
                let path = item.get("fs_path").cloned().unwrap_or_default();
                item.insert("host_path".into(), path);
            }
            rows.push(Value::Object(item));
        }
    }
    Some(rows)
}

pub fn run(owner: &Owner, command: Storage, ui: Ui) -> Result<()> {
    match command {
        Storage::List(mut target) => {
            let (client, label) = target.connect(owner)?;
            let message = format!("Looking up storages on {label}…");
            let path = format!("{}/storages", owner.base(&target.uuid));
            let value = resource::fetch(client, ui, &message, path)?;
            if ui.json() {
                outln!("{value}");
                return Ok(());
            }
            let rows = rows(&value).ok_or_else(|| crate::resource::unreadable(&label))?;
            resource::table(ui, &label, &NOUN, &rows, COLUMNS);
            Ok(())
        }
        Storage::Create(args) => create(owner, *args, ui),
        Storage::Update(args) => update(owner, *args, ui),
        Storage::Delete {
            mut target,
            storage,
            yes,
        } => {
            let question = format!("Delete storage {storage}? Its data is lost.");
            resource::confirm(
                ui,
                yes,
                &format!("{} storage delete", owner.command),
                &question,
            )?;
            let message = format!("Deleted storage {storage}.");
            send(
                owner,
                &mut target,
                ui,
                (Method::DELETE, &format!("/{storage}"), None),
                &message,
            )?;
            Ok(())
        }
        Storage::GetBackup {
            mut target,
            storage,
        } => {
            let (client, label) = target.connect(owner)?;
            let path = format!("{}/storages/{storage}/backups", owner.base(&target.uuid));
            let title = format!("backup schedule of storage {storage}");
            resource::show_all(client, &label, ui, &title, &path)
        }
        Storage::SetBackup(mut args) => {
            let suffix = format!("/{}/backups", args.storage);
            let message = format!("Set the backup schedule of storage {}.", args.storage);
            let body = args.body();
            send(
                owner,
                &mut args.target,
                ui,
                (Method::PUT, &suffix, Some(body)),
                &message,
            )?;
            Ok(())
        }
        Storage::DeleteBackup {
            mut target,
            storage,
            yes,
        } => {
            let question = format!("Delete the backup schedule of storage {storage}?");
            resource::confirm(
                ui,
                yes,
                &format!("{} storage delete-backup", owner.command),
                &question,
            )?;
            let message = format!("Deleted the backup schedule of storage {storage}.");
            send(
                owner,
                &mut target,
                ui,
                (Method::DELETE, &format!("/{storage}/backups"), None),
                &message,
            )?;
            Ok(())
        }
        Storage::RunBackup {
            mut target,
            storage,
        } => run_backup(owner, &mut target, &storage, ui),
    }
}

fn create(owner: &Owner, mut args: CreateArgs, ui: Ui) -> Result<()> {
    // Only a service has parts. Coolify refuses the field elsewhere.
    if args.resource_uuid.is_some() && owner.path != "services" {
        crate::conflict(
            &format!("{} storage create", owner.command),
            &format!(
                "--resource-uuid is for the storages of a service; `{} storage create` doesn't take it",
                owner.command
            ),
        );
    }
    let mut body = Map::new();
    put(&mut body, "type", Some(args.kind));
    put(&mut body, "mount_path", Some(&args.mount_path));
    put(&mut body, "name", args.name);
    put(&mut body, "content", content(args.content)?);
    put(&mut body, "is_directory", args.is_directory.then_some(true));
    put(&mut body, "fs_path", args.fs_path);
    put(&mut body, "resource_uuid", args.resource_uuid);
    let message = format!("Added a storage at {}.", args.mount_path);
    send(
        owner,
        &mut args.target,
        ui,
        (Method::POST, "", Some(body)),
        &message,
    )?;
    Ok(())
}

fn update(owner: &Owner, mut args: UpdateArgs, ui: Ui) -> Result<()> {
    // clap makes sure that one of the two forms is given.
    let storage = args.storage.or(args.storage_flag).unwrap_or_default();
    let mut body = Map::new();
    put(&mut body, "uuid", Some(&storage));
    put(&mut body, "type", Some(args.kind));
    put(
        &mut body,
        "is_preview_suffix_enabled",
        args.is_preview_suffix_enabled,
    );
    put(&mut body, "name", args.name);
    put(&mut body, "mount_path", args.mount_path);
    put(&mut body, "content", content(args.content)?);
    let message = format!("Updated storage {storage}.");
    send(
        owner,
        &mut args.target,
        ui,
        (Method::PATCH, "", Some(body)),
        &message,
    )?;
    Ok(())
}

/// Backs a volume up now.
pub fn run_backup(owner: &Owner, target: &mut Target, storage: &str, ui: Ui) -> Result<()> {
    let message = format!("Started a backup of storage {storage}.");
    send(
        owner,
        target,
        ui,
        (Method::POST, &format!("/{storage}/backups/run"), None),
        &message,
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::rows;
    use serde_json::json;

    #[test]
    fn volumes_and_files_share_one_table() {
        let value = json!({
            "persistent_storages": [{"uuid": "v1", "name": "data", "mount_path": "/data", "host_path": null}],
            "file_storages": [{"uuid": "f1", "mount_path": "/etc/app.conf", "fs_path": "/data/app.conf"}]
        });
        let all = rows(&value).unwrap();
        assert_eq!(all[0]["type"], "persistent");
        assert_eq!(all[1]["type"], "file");
        assert_eq!(all[1]["host_path"], "/data/app.conf");
        assert!(rows(&json!({})).is_none());
        let odd = json!({"persistent_storages": [true], "file_storages": []});
        assert!(rows(&odd).is_none());
    }
}

//! `coolify database backup`: scheduled backups of a database, and their
//! runs.

use crate::{
    error::Result,
    resource::{self, Column, Noun, Target, col, put},
    ui::Ui,
};
use clap::{Args, Subcommand};
use serde_json::{Map, Value};
use ureq::http::Method;

const EXECUTIONS: &[Column] = &[
    col("UUID", "uuid"),
    col("STATUS", "status"),
    col("FILENAME", "filename"),
    col("SIZE", "size"),
    col("CREATED", "created_at"),
];

#[derive(Subcommand)]
pub enum Backup {
    /// List the scheduled backups of a database.
    List(Target),
    /// Add a scheduled backup.
    Create {
        #[command(flatten)]
        target: Target,
        /// When to back up: a cron expression, or a word such as hourly or
        /// daily.
        #[arg(long)]
        frequency: String,
        #[command(flatten)]
        options: Options,
    },
    /// Change a scheduled backup. Only the given values change.
    Update {
        #[command(flatten)]
        target: Target,
        /// The scheduled backup, from `backup list`.
        #[arg(value_parser = resource::uuid)]
        backup: String,
        /// When to back up.
        #[arg(long)]
        frequency: Option<String>,
        #[command(flatten)]
        options: Options,
    },
    /// Back up now.
    Trigger {
        #[command(flatten)]
        target: Target,
        /// The scheduled backup, from `backup list`.
        #[arg(value_parser = resource::uuid)]
        backup: String,
    },
    /// Delete a scheduled backup. It asks first; --yes skips the question.
    Delete {
        #[command(flatten)]
        target: Target,
        /// The scheduled backup, from `backup list`.
        #[arg(value_parser = resource::uuid)]
        backup: String,
        /// Also delete the backup files on S3.
        #[arg(long)]
        delete_s3: bool,
        /// Don't ask. Needed without a terminal.
        #[arg(long, short, alias = "force", short_alias = 'f')]
        yes: bool,
    },
    /// List the runs of a scheduled backup.
    Executions {
        #[command(flatten)]
        target: Target,
        /// The scheduled backup, from `backup list`.
        #[arg(value_parser = resource::uuid)]
        backup: String,
    },
    /// Delete one run and its backup file. It asks first; --yes skips the
    /// question.
    DeleteExecution {
        #[command(flatten)]
        target: Target,
        /// The scheduled backup, from `backup list`.
        #[arg(value_parser = resource::uuid)]
        backup: String,
        /// The run, from `backup executions`.
        #[arg(value_parser = resource::uuid)]
        execution: String,
        /// Also delete the backup file on S3.
        #[arg(long)]
        delete_s3: bool,
        /// Don't ask. Needed without a terminal.
        #[arg(long, short, alias = "force", short_alias = 'f')]
        yes: bool,
    },
}

/// The settings of a scheduled backup; one that isn't given keeps its
/// value.
#[derive(Args)]
pub struct Options {
    /// Run the schedule.
    #[arg(long, num_args = 0..=1, default_missing_value = "true", require_equals = true, value_name = "BOOL")]
    enabled: Option<bool>,
    /// Also save backups to S3.
    #[arg(long, num_args = 0..=1, default_missing_value = "true", require_equals = true, value_name = "BOOL")]
    save_s3: Option<bool>,
    /// Delete the local file after the upload to S3.
    #[arg(long, num_args = 0..=1, default_missing_value = "true", require_equals = true, value_name = "BOOL")]
    disable_local_backup: Option<bool>,
    /// The S3 storage for --save-s3.
    #[arg(long, value_parser = resource::uuid)]
    s3_storage_uuid: Option<String>,
    /// Every S3 storage to upload to, comma-separated.
    #[arg(long, value_delimiter = ',', value_parser = resource::uuid)]
    s3_storage_uuids: Vec<String>,
    /// The databases to back up, comma-separated.
    #[arg(long)]
    databases_to_backup: Option<String>,
    /// Back up all databases.
    #[arg(long, num_args = 0..=1, default_missing_value = "true", require_equals = true, value_name = "BOOL")]
    dump_all: Option<bool>,
    /// Also back up now.
    #[arg(long)]
    backup_now: bool,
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
    /// The backup timeout in seconds (60 to 36000).
    #[arg(long)]
    timeout: Option<u32>,
    /// Notify when no backup ran for this many days (0: never).
    #[arg(long)]
    missing_backup_notification_days: Option<u32>,
}

impl Options {
    fn put(&self, body: &mut Map<String, Value>) {
        put(body, "enabled", self.enabled);
        put(body, "save_s3", self.save_s3);
        put(body, "disable_local_backup", self.disable_local_backup);
        put(body, "s3_storage_uuid", self.s3_storage_uuid.as_ref());
        let uuids = &self.s3_storage_uuids;
        put(
            body,
            "s3_storage_uuids",
            (!uuids.is_empty()).then_some(uuids),
        );
        put(
            body,
            "databases_to_backup",
            self.databases_to_backup.as_ref(),
        );
        put(body, "dump_all", self.dump_all);
        put(body, "backup_now", self.backup_now.then_some(true));
        put(
            body,
            "database_backup_retention_amount_locally",
            self.retention_amount_locally,
        );
        put(
            body,
            "database_backup_retention_days_locally",
            self.retention_days_locally,
        );
        put(
            body,
            "database_backup_retention_max_storage_locally",
            self.retention_max_storage_locally,
        );
        put(
            body,
            "database_backup_retention_amount_s3",
            self.retention_amount_s3,
        );
        put(
            body,
            "database_backup_retention_days_s3",
            self.retention_days_s3,
        );
        put(
            body,
            "database_backup_retention_max_storage_s3",
            self.retention_max_storage_s3,
        );
        put(body, "timeout", self.timeout);
        put(
            body,
            "missing_backup_notification_days",
            self.missing_backup_notification_days,
        );
    }
}

fn send(
    target: &mut Target,
    ui: Ui,
    request: (Method, String, Option<Map<String, Value>>),
    message: &str,
) -> Result<Value> {
    let (method, suffix, body) = request;
    let (client, label) = target.connect(&super::OWNER)?;
    let path = format!("/databases/{}/backups{suffix}", target.uuid);
    let request = (method, path, body.map(Value::Object));
    resource::change(client, &label, ui, request, message)
}

pub fn run(command: Backup, ui: Ui) -> Result<()> {
    match command {
        Backup::List(mut target) => list(&mut target, ui),
        Backup::Create {
            mut target,
            frequency,
            options,
        } => {
            let mut body = Map::new();
            put(&mut body, "frequency", Some(&frequency));
            options.put(&mut body);
            let answer = send(
                &mut target,
                ui,
                (Method::POST, String::new(), Some(body)),
                "Added the scheduled backup.",
            )?;
            crate::app::print_uuid(ui, &answer["uuid"], "Its UUID");
            Ok(())
        }
        Backup::Update {
            mut target,
            backup,
            frequency,
            options,
        } => {
            let mut body = Map::new();
            put(&mut body, "frequency", frequency);
            options.put(&mut body);
            if body.is_empty() {
                crate::needs("database backup update", "a value to change");
            }
            let message = format!("Updated scheduled backup {backup}.");
            send(
                &mut target,
                ui,
                (Method::PATCH, format!("/{backup}"), Some(body)),
                &message,
            )?;
            Ok(())
        }
        Backup::Trigger { mut target, backup } => {
            let mut body = Map::new();
            put(&mut body, "backup_now", Some(true));
            let message = format!("Started scheduled backup {backup}.");
            send(
                &mut target,
                ui,
                (Method::PATCH, format!("/{backup}"), Some(body)),
                &message,
            )?;
            Ok(())
        }
        Backup::Delete {
            mut target,
            backup,
            delete_s3,
            yes,
        } => {
            let question =
                format!("Delete scheduled backup {backup} and its backup files on the server?");
            resource::confirm(ui, yes, "database backup delete", &question)?;
            let suffix = format!(
                "/{backup}{}",
                if delete_s3 { "?delete_s3=true" } else { "" }
            );
            send(
                &mut target,
                ui,
                (Method::DELETE, suffix, None),
                &format!("Deleted scheduled backup {backup}."),
            )?;
            Ok(())
        }
        Backup::Executions { mut target, backup } => executions(&mut target, &backup, ui),
        Backup::DeleteExecution {
            mut target,
            backup,
            execution,
            delete_s3,
            yes,
        } => delete_execution(&mut target, &backup, &execution, delete_s3, yes, ui),
    }
}

fn delete_execution(
    target: &mut Target,
    backup: &str,
    execution: &str,
    delete_s3: bool,
    yes: bool,
    ui: Ui,
) -> Result<()> {
    let question = format!("Delete backup run {execution} and its file?");
    resource::confirm(ui, yes, "database backup delete-execution", &question)?;
    let suffix = format!(
        "/{backup}/executions/{execution}{}",
        if delete_s3 { "?delete_s3=true" } else { "" }
    );
    send(
        target,
        ui,
        (Method::DELETE, suffix, None),
        &format!("Deleted backup run {execution}."),
    )?;
    Ok(())
}

fn list(target: &mut Target, ui: Ui) -> Result<()> {
    let (client, label) = target.connect(&super::OWNER)?;
    let path = format!("/databases/{}/backups", target.uuid);
    let noun = Noun("scheduled backup", "scheduled backups");
    let value = resource::fetch(
        client,
        ui,
        &format!("Looking up scheduled backups on {label}…"),
        path,
    )?;
    let rows = value
        .as_array()
        .ok_or_else(|| resource::unreadable(&label))?;
    if ui.json() {
        outln!("{value}");
    } else {
        if rows.is_empty() && !ui.rich() {
            errln!("No scheduled backups for this database.");
        }
        resource::table(ui, &label, &noun, rows, BACKUP_COLUMNS);
    }
    Ok(())
}

/// What a scheduled backup does; `--format json` has all its fields.
const BACKUP_COLUMNS: &[Column] = &[
    col("UUID", "uuid"),
    col("FREQUENCY", "frequency"),
    col("ENABLED", "enabled"),
    col("S3", "save_s3"),
    col("DATABASES", "databases_to_backup"),
    col("LAST RUN", "last_execution_at"),
];

fn executions(target: &mut Target, backup: &str, ui: Ui) -> Result<()> {
    let (client, label) = target.connect(&super::OWNER)?;
    let message = format!("Looking up backup runs on {label}…");
    let path = format!("/databases/{}/backups/{backup}/executions", target.uuid);
    let value = resource::fetch(client, ui, &message, path)?;
    if ui.json() {
        outln!("{value}");
        return Ok(());
    }
    // Coolify v4.8 sends the list itself, without the object around it.
    let items = value
        .as_array()
        .or_else(|| value["executions"].as_array())
        .ok_or_else(|| crate::resource::unreadable(&label))?;
    resource::table(ui, &label, &Noun("run", "runs"), items, EXECUTIONS);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::EXECUTIONS;
    use serde_json::Value;

    #[test]
    fn columns_match_openapi() {
        let spec: Value = crate::openapi();
        let item = &spec["paths"]["/databases/{uuid}/backups/{scheduled_backup_uuid}/executions"]["get"]
            ["responses"]["200"]["content"]["application/json"]["schema"]["items"]["properties"];
        for c in EXECUTIONS {
            assert!(!item[c.key].is_null(), "execution has no {}", c.key);
        }
    }
}

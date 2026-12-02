//! `coolify database import` and `coolify service database import`:
//! restore a backup into a database, from a local file (uploaded in
//! chunks), an earlier upload, S3, or a file on the server.

use crate::{
    ApiArgs,
    api::Client,
    error::{Error, Result},
    resource::{self, put},
    ui::{Face, Ui},
};
use clap::{Args, Subcommand};
use serde_json::{Map, Value};
use std::time::Duration;
use ureq::http::Method;

/// The largest backup that Coolify takes (10 GiB).
const MAX_FILE: u64 = 10 * 1024 * 1024 * 1024;

/// `coolify database import`.
#[derive(Subcommand)]
pub enum Import {
    /// Upload a local backup file (up to 10 GiB) in chunks. It prints the
    /// upload ID for `import start --upload-id`.
    Upload {
        /// The database, from `list`.
        #[arg(value_parser = resource::uuid)]
        database: String,
        /// The backup file.
        file: String,
        #[command(flatten)]
        api: ApiArgs,
    },
    /// Start an import. Give exactly one source.
    Start {
        /// The database, from `list`.
        #[arg(value_parser = resource::uuid)]
        database: String,
        #[command(flatten)]
        start: StartArgs,
    },
    /// Show the state of an import.
    Status {
        /// The database, from `list`.
        #[arg(value_parser = resource::uuid)]
        database: String,
        /// The import ID that `import start` printed.
        activity: u64,
        #[command(flatten)]
        wait: Wait,
        #[command(flatten)]
        api: ApiArgs,
    },
}

/// `coolify service database import`.
#[derive(Subcommand)]
pub enum ServiceImport {
    /// Upload a local backup file (up to 10 GiB) in chunks. It prints the
    /// upload ID for `import start --upload-id`.
    Upload {
        /// The service, from `service list`.
        #[arg(value_parser = resource::uuid)]
        service: String,
        /// The database of the service, from `service database list`.
        #[arg(value_parser = resource::uuid)]
        database: String,
        /// The backup file.
        file: String,
        #[command(flatten)]
        api: ApiArgs,
    },
    /// Start an import. Give exactly one source.
    Start {
        /// The service, from `service list`.
        #[arg(value_parser = resource::uuid)]
        service: String,
        /// The database of the service, from `service database list`.
        #[arg(value_parser = resource::uuid)]
        database: String,
        #[command(flatten)]
        start: StartArgs,
    },
    /// Show the state of an import.
    Status {
        /// The service, from `service list`.
        #[arg(value_parser = resource::uuid)]
        service: String,
        /// The database of the service, from `service database list`.
        #[arg(value_parser = resource::uuid)]
        database: String,
        /// The import ID that `import start` printed.
        activity: u64,
        #[command(flatten)]
        wait: Wait,
        #[command(flatten)]
        api: ApiArgs,
    },
}

/// The source and options of an import.
#[derive(Args)]
#[allow(clippy::struct_excessive_bools)] // Separate flags of one command.
#[command(group(clap::ArgGroup::new("source").required(true).args(["file", "upload_id", "s3_storage_uuid", "server_path"])))]
pub struct StartArgs {
    /// Upload this local backup file, then import it.
    #[arg(long)]
    file: Option<String>,
    /// Import a file uploaded with `import upload`.
    #[arg(long, value_parser = resource::uuid)]
    upload_id: Option<String>,
    /// Import from this S3 storage (with --s3-path).
    #[arg(long, value_parser = resource::uuid, requires = "s3_path")]
    s3_storage_uuid: Option<String>,
    /// The path of the backup in the S3 storage.
    #[arg(long, requires = "s3_storage_uuid")]
    s3_path: Option<String>,
    /// Import a file on the database's server, by its absolute path.
    #[arg(long)]
    server_path: Option<String>,
    /// The backup holds all databases.
    #[arg(long)]
    dump_all: bool,
    /// PostgreSQL: drop matching objects before the restore. It asks
    /// first; --yes skips the question.
    #[arg(long)]
    replace_existing: bool,
    /// Don't ask. Needed without a terminal with --replace-existing.
    #[arg(long, short)]
    yes: bool,
    /// PostgreSQL: also restore owners and privileges.
    #[arg(long)]
    keep_owners: bool,
    /// MySQL and MariaDB: also restore users, passwords, and privileges.
    #[arg(long)]
    restore_mysql_users: bool,
    /// SQLite: the database file to restore into, for example app.db.
    #[arg(long)]
    sqlite_database: Option<String>,
    #[command(flatten)]
    wait: Wait,
    #[command(flatten)]
    api: ApiArgs,
}

#[derive(Args)]
pub struct Wait {
    /// Wait until the import ends. Exits with an error if it fails.
    #[arg(long)]
    wait: bool,
    /// Seconds between two status checks with --wait (3 or 3s).
    #[arg(long, default_value = "3", value_parser = seconds)]
    poll_interval: u64,
}

/// Seconds, as a number or with an `s`, like the Go CLI's `3s`.
fn seconds(input: &str) -> std::result::Result<u64, String> {
    input
        .strip_suffix('s')
        .unwrap_or(input)
        .parse()
        .map_err(|_| "give seconds, for example 5 or 5s".into())
}

pub fn run(command: Import, ui: Ui) -> Result<()> {
    match command {
        Import::Upload {
            database,
            file,
            api,
        } => upload_and_print(&api, &format!("/databases/{database}/imports"), &file, ui),
        Import::Start { database, start } => begin(
            &format!("/databases/{database}/imports"),
            &format!("database import status {database}"),
            &start,
            ui,
        ),
        Import::Status {
            database,
            activity,
            wait,
            api,
        } => status(
            &api,
            &format!("/databases/{database}/imports"),
            activity,
            &wait,
            ui,
        ),
    }
}

pub fn run_service(command: ServiceImport, ui: Ui) -> Result<()> {
    let base =
        |service: &str, database: &str| format!("/services/{service}/databases/{database}/imports");
    match command {
        ServiceImport::Upload {
            service,
            database,
            file,
            api,
        } => upload_and_print(&api, &base(&service, &database), &file, ui),
        ServiceImport::Start {
            service,
            database,
            start,
        } => begin(
            &base(&service, &database),
            &format!("service database import status {service} {database}"),
            &start,
            ui,
        ),
        ServiceImport::Status {
            service,
            database,
            activity,
            wait,
            api,
        } => status(&api, &base(&service, &database), activity, &wait, ui),
    }
}

fn upload_and_print(api: &ApiArgs, base: &str, file: &str, ui: Ui) -> Result<()> {
    let (client, label) = crate::client(api)?;
    let uploaded = upload(&client, &label, base, file, ui)?;
    if ui.json() {
        outln!("{uploaded}");
    } else if let Some(id) = uploaded["upload_id"].as_str() {
        if ui.rich() {
            ui.say(Face::Happy, &format!("Uploaded {file}."));
            ui.note(&format!("Import it with --upload-id {id}."));
        } else {
            crate::ui::line(id);
        }
    }
    Ok(())
}

/// Uploads a backup file to `{base}/uploads`.
fn upload(client: &Client, label: &str, base: &str, path: &str, ui: Ui) -> Result<Value> {
    let upload = crate::upload::Upload {
        endpoint: format!("{base}/uploads"),
        fields: Vec::new(),
        limit: (MAX_FILE, "10 GiB"),
        stopped: "nothing was imported",
    };
    let answer = crate::upload::chunks(client, label, path, &upload, ui)?;
    if answer["filename"].as_str().is_none_or(str::is_empty) {
        return Err(Error::api(format!(
            "{label} didn't put the uploaded parts together."
        )));
    }
    Ok(answer)
}

fn begin(base: &str, status_command: &str, start: &StartArgs, ui: Ui) -> Result<()> {
    if start.replace_existing {
        let question = "Drop the matching objects in the database before the restore?";
        resource::confirm(ui, start.yes, "database import start", question)?;
    }
    let (client, label) = crate::client(&start.api)?;
    let mut body = Map::new();
    if let Some(file) = &start.file {
        let uploaded = upload(&client, &label, base, file, ui)?;
        put(&mut body, "source", Some("upload"));
        put(&mut body, "upload_id", uploaded["upload_id"].as_str());
    } else if let Some(id) = &start.upload_id {
        put(&mut body, "source", Some("upload"));
        put(&mut body, "upload_id", Some(id));
    } else if let Some(s3) = &start.s3_storage_uuid {
        put(&mut body, "source", Some("s3"));
        put(&mut body, "s3_storage_uuid", Some(s3));
        put(&mut body, "path", start.s3_path.as_ref());
    } else {
        put(&mut body, "source", Some("server"));
        put(&mut body, "path", start.server_path.as_ref());
    }
    put(&mut body, "dump_all", start.dump_all.then_some(true));
    put(
        &mut body,
        "replace_existing",
        start.replace_existing.then_some(true),
    );
    put(&mut body, "keep_owners", start.keep_owners.then_some(true));
    put(
        &mut body,
        "restore_mysql_users",
        start.restore_mysql_users.then_some(true),
    );
    put(&mut body, "sqlite_database", start.sqlite_database.as_ref());
    let request = (Method::POST, base.to_owned(), Some(Value::Object(body)));
    let started = resource::send(client.clone(), &label, ui, request)?;
    let id = started["id"].as_u64();
    if start.wait.wait {
        let id = id.ok_or_else(|| {
            Error::api("Coolify accepted the import but returned no activity ID.")
                .hint("Check the import in Coolify before starting another restore.")
        })?;
        return follow(&client, &label, base, id, &start.wait, ui);
    }
    resource::report(ui, &started, "Started the import.");
    if !ui.json()
        && let Some(id) = id
    {
        if !ui.rich() {
            outln!("{id}");
        }
        errln!("Import ID: {id}. Follow it with: coolify {status_command} {id} --wait");
    }
    Ok(())
}

fn status(api: &ApiArgs, base: &str, activity: u64, wait: &Wait, ui: Ui) -> Result<()> {
    let (client, label) = crate::client(api)?;
    if wait.wait {
        return follow(&client, &label, base, activity, wait, ui);
    }
    let path = format!("{base}/{activity}");
    resource::show_all(client, &label, ui, "import", &path)
}

/// Checks an import until it ends, then prints its output. A failed
/// import is an error.
fn follow(client: &Client, label: &str, base: &str, id: u64, wait: &Wait, ui: Ui) -> Result<()> {
    let path = format!("{base}/{id}");
    loop {
        let client = client.clone();
        let path = path.clone();
        let state: Value = ui.check(
            &format!("Waiting for import {id} on {label}…"),
            move || client.get(&path),
        )?;
        let status = state["status"].as_str().unwrap_or_default().to_owned();
        if matches!(status.as_str(), "queued" | "in_progress") {
            std::thread::sleep(Duration::from_secs(wait.poll_interval.max(1)));
            continue;
        }
        if ui.json() {
            outln!("{state}");
        } else if let Some(output) = state["output"].as_str() {
            crate::app::print_logs(output);
        }
        return if status == "finished" {
            if !ui.json() && ui.rich() {
                ui.say(Face::Happy, &format!("Import {id} finished."));
            }
            Ok(())
        } else {
            let hint = if state["output"]
                .as_str()
                .is_some_and(|s| !s.trim().is_empty())
            {
                "Check the import output for details."
            } else {
                "Coolify returned no diagnostic output. Check the database logs before retrying."
            };
            Err(Error::api(format!("Import {id} ended as {status}.")).hint(hint))
        };
    }
}

#[cfg(test)]
mod tests {
    use super::seconds;

    #[test]
    fn poll_intervals_take_go_durations() {
        assert_eq!(seconds("5"), Ok(5));
        assert_eq!(seconds("5s"), Ok(5));
        assert!(seconds("5m").is_err());
    }
}

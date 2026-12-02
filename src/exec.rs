//! `app exec` and `server exec`: one shell command in the container of an
//! application, or on a server, through Coolify (v4.8). The command gets
//! no input, and Coolify stops it after at most 10 seconds.

use crate::{
    error::{Error, Kind, Result},
    resource::{self, Owner, Target, put},
};
use clap::Args;
use serde_json::{Map, Value};
use std::io::Write;
use ureq::http::Method;

#[derive(Args)]
pub struct Command {
    /// The command, run by a shell. Its words are joined with spaces;
    /// quote it as one argument for pipes and redirects. Put the flags of
    /// the CLI before it.
    #[arg(
        required = true,
        trailing_var_arg = true,
        allow_hyphen_values = true,
        value_name = "COMMAND"
    )]
    command: Vec<String>,
    /// Stop the command after this many seconds, 1 to 10. Coolify's
    /// default is 10.
    #[arg(long, value_name = "SECONDS", value_parser = clap::value_parser!(u8).range(1..=10))]
    timeout: Option<u8>,
}

/// Where in an application the command runs, when Coolify can't choose.
#[derive(Args)]
pub struct Place {
    /// The container, when the application has more than one running.
    #[arg(long, value_parser = resource::text)]
    container: Option<String>,
    /// The server, when the application runs on more than one.
    #[arg(long, alias = "server-uuid", value_parser = resource::uuid)]
    server: Option<String>,
    /// The container of this preview deployment.
    #[arg(long, alias = "pull-request-id", value_name = "ID")]
    pr: Option<u32>,
}

impl Place {
    pub fn fields(self) -> Map<String, Value> {
        let mut body = Map::new();
        put(&mut body, "container", self.container);
        put(&mut body, "server_uuid", self.server);
        put(&mut body, "pull_request_id", self.pr);
        body
    }
}

/// Runs the command, prints its output, and ends the CLI with its exit
/// code, as `docker exec` and `ssh` do. `--format json` prints Coolify's
/// answer: `{exit_code, stdout, stderr}`.
pub fn run(
    owner: &Owner,
    target: &mut Target,
    command: &Command,
    mut body: Map<String, Value>,
    ui: crate::ui::Ui,
) -> Result<()> {
    put(&mut body, "command", Some(command.command.join(" ")));
    put(&mut body, "timeout", command.timeout);
    let (client, label) = target.connect(owner)?;
    let path = format!("{}/exec", owner.base(&target.uuid));
    let body = serde_json::to_vec(&body).expect("bodies serialize to JSON");
    let answer = ui
        .check(&format!("Running the command on {label}…"), move || {
            client.send(Method::POST, &path, Some(body))
        })
        .map_err(|e| match e.kind() {
            // The request may be at the server already.
            Kind::Cancelled => Error::cancelled("Stopped. The command may still run."),
            _ => containers(e),
        })?;
    let value: Value = serde_json::from_slice(&answer).map_err(|_| resource::unreadable(&label))?;
    let Some(code) = value["exit_code"].as_i64() else {
        return Err(resource::unreadable(&label));
    };
    if ui.json() {
        outln!("{value}");
    } else {
        crate::app::print_logs(value["stdout"].as_str().unwrap_or_default());
        let stderr = crate::app::clean(value["stderr"].as_str().unwrap_or_default());
        if !stderr.is_empty() {
            errln!("{}", stderr.trim_end_matches('\n'));
        }
    }
    if code != 0 {
        std::io::stdout().flush().ok();
        std::io::stderr().flush().ok();
        std::process::exit(i32::try_from(code.clamp(1, 255)).unwrap_or(1));
    }
    Ok(())
}

/// Coolify's list of running containers, when it needs one of them.
fn containers(error: Error) -> Error {
    let names: Vec<String> = error
        .answer()
        .and_then(|answer| answer["containers"].as_array())
        .into_iter()
        .flatten()
        .take(10)
        .map(|c| {
            format!(
                "{} (server {})",
                resource::cell(&c["container"]),
                resource::cell(&c["server_uuid"])
            )
        })
        .collect();
    if names.is_empty() {
        return error;
    }
    Error::api(format!(
        "More than one container can run it: {}.",
        names.join(", ")
    ))
    .hint("Choose one with --container, and with --server when two servers have it.")
    .cause("HTTP 422")
}

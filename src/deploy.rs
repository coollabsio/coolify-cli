//! `coolify deploy`: deploy resources by UUID, name, or tag, and follow the
//! deployments. `coolify app deployments` shows the deployments of one
//! application.

use crate::{
    ApiArgs,
    api::Client,
    error::{Error, Result},
    resource::{self, ById, Column, Noun, Target, col},
    ui::Ui,
};
use clap::{Args, Subcommand, ValueEnum};
use serde_json::Value;
use std::time::Duration;
use ureq::http::Method;

const NOUN: Noun = Noun("deployment", "deployments");

const COLUMNS: &[Column] = &[
    col("UUID", "deployment_uuid"),
    col("APPLICATION", "application_name"),
    col("STATUS", "status"),
    col("COMMIT", "commit"),
    col("SERVER", "server_name"),
    col("CREATED", "created_at"),
];

const FIELDS: &[Column] = &[
    col("UUID", "deployment_uuid"),
    col("Application", "application_name"),
    col("Status", "status"),
    col("Commit", "commit"),
    col("Commit message", "commit_message"),
    col("Pull request", "pull_request_id"),
    col("Server", "server_name"),
    col("URL", "deployment_url"),
    col("Forced rebuild", "force_rebuild"),
    col("Created", "created_at"),
    col("Updated", "updated_at"),
];

#[derive(Clone, Copy, ValueEnum)]
pub enum CancelPrevious {
    /// Keep the older deployments.
    None,
    /// Cancel the ones that wait in the queue.
    Queued,
    /// Also stop the ones that are still building.
    Building,
}

/// How to deploy.
#[derive(Args)]
pub struct Options {
    /// Rebuild without the build cache.
    #[arg(long)]
    force: bool,
    /// Deploy the preview of this pull request.
    #[arg(long, alias = "pr", value_parser = clap::value_parser!(u32).range(1..=2_147_483_647))]
    pull_request_id: Option<u32>,
    /// The image tag of a Docker image preview (needs --pull-request-id).
    #[arg(long, requires = "pull_request_id")]
    docker_tag: Option<String>,
    /// Cancel the older webhook, API, and MCP deployments of the same
    /// application.
    #[arg(long, value_enum)]
    cancel_previous: Option<CancelPrevious>,
    #[command(flatten)]
    wait: Wait,
    #[command(flatten)]
    api: ApiArgs,
}

/// `--wait` of the commands that start deployments.
#[derive(Args)]
pub struct Wait {
    /// Wait until the deployments end. Exits with 1 when one fails or is
    /// cancelled.
    #[arg(long)]
    wait: bool,
    /// With --wait: stop waiting after this many seconds, with exit code 1.
    /// The deployment goes on.
    #[arg(long, requires = "wait", value_name = "SECONDS", value_parser = clap::value_parser!(u64).range(1..))]
    timeout: Option<u64>,
}

impl Wait {
    /// With `--wait`, checks the deployments every two seconds until each
    /// one ends. A deployment is its UUID and the UUID of its application.
    pub fn run(
        &self,
        client: &Client,
        label: &str,
        ui: Ui,
        deployments: &[(String, String)],
    ) -> Result<()> {
        if !self.wait {
            return Ok(());
        }
        let start = std::time::Instant::now();
        let mut open: Vec<&(String, String)> = deployments.iter().collect();
        let mut failed = Vec::new();
        while !open.is_empty() {
            let mut still = Vec::new();
            for deployment in open {
                let (client, path) = (client.clone(), format!("/deployments/{}", deployment.0));
                let message = format!("Waiting for deployment {} on {label}…", deployment.0);
                let state: Value = match ui.check(&message, move || client.get(&path)) {
                    Ok(state) => state,
                    // A failed check (a network problem, or Coolify
                    // restarting) tries again. A rejected token, a deleted
                    // deployment, or Ctrl+C ends it.
                    Err(e) if e.lasts() => return Err(e),
                    Err(_) => {
                        still.push(deployment);
                        continue;
                    }
                };
                match state["status"].as_str() {
                    Some("queued" | "in_progress") => still.push(deployment),
                    Some("finished") => {
                        if ui.rich() {
                            ui.say(
                                crate::ui::Face::Happy,
                                &format!("Deployment {} finished.", deployment.0),
                            );
                        }
                    }
                    Some(status) => failed.push((deployment, status.to_owned())),
                    None => return Err(resource::unreadable(label)),
                }
            }
            open = still;
            if open.is_empty() {
                break;
            }
            if let Some(limit) = self.timeout
                && start.elapsed() >= Duration::from_secs(limit)
            {
                let (deployment, app) = open[0];
                return Err(Error::api(format!(
                    "Deployment {deployment} still runs after {limit} seconds."
                ))
                .hint(format!(
                    "It goes on. Follow it with: coolify app deployments logs {app} {deployment} --follow"
                )));
            }
            std::thread::sleep(Duration::from_secs(2));
        }
        let Some(((deployment, app), status)) = failed.first() else {
            return Ok(());
        };
        let ended = if status == "failed" {
            "failed".to_owned()
        } else {
            format!("ended as {status}")
        };
        let more = match failed.len() {
            1 => String::new(),
            n => format!(" {} more failed too.", n - 1),
        };
        Err(
            Error::api(format!("Deployment {deployment} {ended}.{more}")).hint(format!(
                "See its build log with: coolify app deployments logs {app} {deployment}"
            )),
        )
    }
}

impl Options {
    /// The query of `/deploy`, after the resources.
    fn query(&self) -> String {
        let cancel = self.cancel_previous.map(|cancel| match cancel {
            CancelPrevious::None => "none",
            CancelPrevious::Queued => "queued",
            CancelPrevious::Building => "building",
        });
        let parts = [
            self.force.then(|| "force=true".to_owned()),
            self.pull_request_id
                .map(|pr| format!("pull_request_id={pr}")),
            self.docker_tag
                .as_ref()
                .map(|tag| format!("docker_tag={}", resource::encode(tag))),
            cancel.map(|value| format!("cancel_previous={value}")),
        ];
        let parts: Vec<String> = parts.into_iter().flatten().collect();
        if parts.is_empty() {
            String::new()
        } else {
            format!("&{}", parts.join("&"))
        }
    }
}

#[derive(Subcommand)]
pub enum Deploy {
    /// Deploy resources by UUID.
    Uuid {
        /// The UUIDs, comma-separated.
        #[arg(value_delimiter = ',', required = true, value_parser = resource::uuid)]
        uuids: Vec<String>,
        #[command(flatten)]
        options: Options,
    },
    /// Deploy a resource by its name.
    Name {
        /// The name of the resource, as `resource list` shows it.
        name: String,
        #[command(flatten)]
        options: Options,
    },
    /// Deploy resources by name, in one request.
    Batch {
        /// The names, comma-separated.
        #[arg(value_delimiter = ',', required = true)]
        names: Vec<String>,
        #[command(flatten)]
        options: Options,
    },
    /// Deploy every resource with these tags.
    Tag {
        /// The tags, comma-separated.
        #[arg(value_delimiter = ',', required = true)]
        tags: Vec<String>,
        #[command(flatten)]
        options: Options,
    },
    /// List the deployments that are running now.
    List(ApiArgs),
    /// Show a deployment.
    Get(ById),
    /// Cancel a deployment. It asks first; --yes skips the question.
    Cancel {
        #[command(flatten)]
        target: ById,
        /// Don't ask. Needed without a terminal.
        #[arg(long, short, alias = "force", short_alias = 'f')]
        yes: bool,
    },
}

/// `coolify app deployments`.
#[derive(Subcommand)]
pub enum AppDeployments {
    /// List the deployments of an application, newest first.
    List {
        #[command(flatten)]
        target: Target,
        /// How many to show (1 or more). Without it, the API's default.
        #[arg(long, value_parser = clap::value_parser!(u32).range(1..))]
        take: Option<u32>,
        /// How many to skip, for the next page.
        #[arg(long)]
        skip: Option<u32>,
    },
    /// Show the build log of a deployment: the newest one, or the given one.
    Logs {
        #[command(flatten)]
        target: Target,
        /// The deployment. Without it, the newest one.
        #[arg(value_parser = resource::uuid)]
        deployment: Option<String>,
        /// Only the last lines. `all` (the default) shows every line.
        #[arg(long, short = 'n', alias = "tail", default_value = "all", value_parser = log_lines)]
        lines: usize,
        /// Keep showing new lines until Ctrl+C.
        #[arg(long, short)]
        follow: bool,
        /// Also show the hidden lines: commands and internal steps.
        #[arg(long)]
        debuglogs: bool,
    },
}

/// The UUIDs of the resources with these names, in the same order.
fn uuids_of(client: &Client, label: &str, ui: Ui, names: &[String]) -> Result<Vec<String>> {
    let client = client.clone();
    let resources: Value = ui.check(&format!("Looking up resources on {label}…"), move || {
        client.get("/resources")
    })?;
    let items = resources
        .as_array()
        .ok_or_else(|| crate::resource::unreadable(label))?;
    names
        .iter()
        .map(|name| {
            let found: Vec<&str> = items
                .iter()
                .filter(|r| r["name"] == name.as_str())
                .filter_map(|r| r["uuid"].as_str())
                .collect();
            match found.as_slice() {
                [uuid] => Ok((*uuid).to_owned()),
                [] => Err(
                    Error::not_found(format!("There's no resource called {name}."))
                        .hint("See them with coolify resources list."),
                ),
                _ => Err(Error::config(format!(
                    "More than one resource is called {name}. Matching UUIDs: {}.",
                    found.join(", ")
                ))
                .hint("Deploy it by UUID with coolify deploy uuid.")),
            }
        })
        .collect()
}

/// Sends `/deploy?{what}{options}` and prints the deployment UUIDs.
fn deploy(
    client: &Client,
    label: &str,
    ui: Ui,
    what: &str,
    asked: &[String],
    options: &Options,
) -> Result<()> {
    let path = format!("/deploy?{what}{}", options.query());
    let answer = resource::send(client.clone(), label, ui, (Method::POST, path, None))?;
    // By UUID the answer has `deployments`, one entry per resource it
    // found; by tag it has `details` and a list of messages. An entry has a
    // `deployment_uuid` only when a deployment started: a service has none,
    // and neither has a preview that doesn't exist.
    let entries: Vec<Value> = answer["deployments"]
        .as_array()
        .or_else(|| answer["details"].as_array())
        .cloned()
        .unwrap_or_default();
    let deployments: Vec<(String, String)> = entries
        .iter()
        .filter_map(|e| {
            let deployment = e["deployment_uuid"].as_str()?;
            let app = e["resource_uuid"].as_str().unwrap_or("<application-uuid>");
            Some((deployment.to_owned(), app.to_owned()))
        })
        .collect();
    if ui.json() {
        outln!("{answer}");
        return options.wait.run(client, label, ui, &deployments);
    }
    let started = deployments.len();
    if ui.rich() {
        let noun = if started == 1 {
            "deployment"
        } else {
            "deployments"
        };
        ui.say(
            crate::ui::Face::Happy,
            &format!("Started {started} {noun} on {label}."),
        );
        let columns = &[
            col("DEPLOYMENT", "deployment_uuid"),
            col("RESOURCE", "resource_uuid"),
            col("MESSAGE", "message"),
        ];
        resource::table_only(ui, &entries, columns);
        for message in answer["message"].as_array().into_iter().flatten() {
            if let Some(message) = message.as_str() {
                ui.note(message);
            }
        }
    } else {
        for entry in &entries {
            match entry["deployment_uuid"].as_str() {
                Some(uuid) => crate::ui::line(uuid),
                // Not a deployment: say on stderr what Coolify did instead.
                None => ui.warn(&Error::api(format!(
                    "{}: {}",
                    entry["resource_uuid"].as_str().unwrap_or("?"),
                    entry["message"].as_str().unwrap_or("no deployment started")
                ))),
            }
        }
    }
    // Coolify leaves out a UUID that it doesn't know, without an error.
    for uuid in asked {
        if !entries.iter().any(|e| e["resource_uuid"] == uuid.as_str()) {
            ui.warn(&Error::not_found(format!(
                "{label} has no resource {uuid}; it was skipped."
            )));
        }
    }
    options.wait.run(client, label, ui, &deployments)
}

/// `coolify deploy`: a folder of static files, or a sub-command.
#[derive(Args)]
#[command(
    args_conflicts_with_subcommands = true,
    after_help = "\
Examples:
  coolify deploy ./dist                    # the first time: a new static site, linked in .coolify.json
  coolify deploy ./dist --server S --project P --domain https://site.example.com
  coolify deploy ./dist --app UUID --wait
  coolify deploy uuid UUID --force

A folder is packed without node_modules and hidden files and folders (.env, .git), except
.well-known. Symbolic links are refused. Static sites need Coolify v4.8."
)]
pub struct Command {
    #[command(subcommand)]
    command: Option<Deploy>,
    #[command(flatten)]
    site: crate::site::Site,
}

pub fn run_command(command: Command, ui: Ui) -> Result<()> {
    match (command.command, command.site.folder.clone()) {
        (Some(command), _) => run(command, ui),
        (None, Some(folder)) => crate::site::run(&command.site, &folder, ui),
        (None, None) => crate::needs("deploy", "a folder or a sub-command"),
    }
}

pub fn run(command: Deploy, ui: Ui) -> Result<()> {
    match command {
        Deploy::Uuid { uuids, options } => {
            let (client, label) = crate::client(&options.api)?;
            deploy(
                &client,
                &label,
                ui,
                &format!("uuid={}", uuids.join(",")),
                &uuids,
                &options,
            )
        }
        Deploy::Name { name, options } => {
            let (client, label) = crate::client(&options.api)?;
            let uuids = uuids_of(&client, &label, ui, &[name])?;
            deploy(
                &client,
                &label,
                ui,
                &format!("uuid={}", uuids.join(",")),
                &uuids,
                &options,
            )
        }
        Deploy::Batch { names, options } => {
            let (client, label) = crate::client(&options.api)?;
            let names: Vec<String> = names
                .into_iter()
                .map(|n| n.trim().to_owned())
                .filter(|n| !n.is_empty())
                .collect();
            if names.is_empty() {
                crate::needs("deploy batch", "at least one name or UUID");
            }
            let uuids = uuids_of(&client, &label, ui, &names)?;
            deploy(
                &client,
                &label,
                ui,
                &format!("uuid={}", uuids.join(",")),
                &uuids,
                &options,
            )
        }
        Deploy::Tag { tags, options } => {
            if options.pull_request_id.is_some() || options.docker_tag.is_some() {
                crate::conflict(
                    "deploy tag",
                    "--pull-request-id and --docker-tag work only with `deploy uuid`, `name`, or `batch`",
                );
            }
            let (client, label) = crate::client(&options.api)?;
            // Coolify saves tag names in lowercase.
            let tags: Vec<String> = tags
                .iter()
                .map(|t| resource::encode(&t.trim().to_lowercase()))
                .collect();
            deploy(
                &client,
                &label,
                ui,
                &format!("tag={}", tags.join(",")),
                &[],
                &options,
            )
        }
        Deploy::List(api) => {
            let (client, label) = crate::client(&api)?;
            resource::list(client, &label, ui, &NOUN, "/deployments", COLUMNS)
        }
        Deploy::Get(target) => get(&target, ui),
        Deploy::Cancel { target, yes } => {
            let (client, label) = crate::client(&target.api)?;
            resource::confirm(
                ui,
                yes,
                "deploy cancel",
                &format!("Cancel deployment {}?", target.uuid),
            )?;
            let path = format!("/deployments/{}/cancel", target.uuid);
            let message = format!("Cancelled deployment {}.", target.uuid);
            resource::change(client, &label, ui, (Method::POST, path, None), &message)?;
            Ok(())
        }
    }
}

fn get(target: &ById, ui: Ui) -> Result<()> {
    let (client, label) = crate::client(&target.api)?;
    let path = format!("/deployments/{}", target.uuid);
    let value = resource::fetch(
        client,
        ui,
        &format!("Looking up the deployment on {label}…"),
        path,
    )?;
    resource::show_fields(&value, &label, ui, &NOUN, FIELDS)?;
    if !ui.json() && value["status"] == "failed" {
        // Coolify gives the application only in the URL of the deployment:
        // `…/application/APP/deployment/DEPLOYMENT`.
        let from_url = value["deployment_url"].as_str().and_then(|url| {
            let mut parts = url.split('/');
            parts.find(|&part| part == "application")?;
            parts.next()
        });
        let app = value["application_uuid"]
            .as_str()
            .or(from_url)
            .and_then(|id| resource::uuid(id).ok())
            .unwrap_or_else(|| "<application-uuid>".into());
        errln!(
            "Build logs: coolify app deployments logs {app} {}",
            target.uuid
        );
    }
    Ok(())
}

pub fn run_app(command: AppDeployments, ui: Ui) -> Result<()> {
    match command {
        AppDeployments::List {
            mut target,
            take,
            skip,
        } => {
            let (client, label) = target.connect(&crate::app::OWNER)?;
            let message = format!("Looking up deployments on {label}…");
            let query: Vec<String> = [
                skip.map(|n| format!("skip={n}")),
                take.map(|n| format!("take={n}")),
            ]
            .into_iter()
            .flatten()
            .collect();
            let mut path = format!("/deployments/applications/{}", target.uuid);
            if !query.is_empty() {
                path = format!("{path}?{}", query.join("&"));
            }
            let value = resource::fetch(client, ui, &message, path)?;
            if ui.json() {
                outln!("{value}");
                return Ok(());
            }
            let items = value["deployments"]
                .as_array()
                .ok_or_else(|| crate::resource::unreadable(&label))?;
            resource::table(ui, &label, &NOUN, items, COLUMNS);
            Ok(())
        }
        AppDeployments::Logs {
            mut target,
            deployment,
            lines,
            follow,
            debuglogs,
        } => {
            let (client, label) = target.connect(&crate::app::OWNER)?;
            let path = match &deployment {
                Some(uuid) => format!("/deployments/{uuid}"),
                None => format!("/deployments/applications/{}?skip=0&take=1", target.uuid),
            };
            let read = |client: Client| -> Result<(String, bool)> {
                let path = path.clone();
                let value: Value = ui
                    .check(&format!("Reading the log on {label}…"), move || {
                        client.get(&path)
                    })?;
                let deployment = if value["deployments"].is_array() {
                    value["deployments"][0].clone()
                } else {
                    value
                };
                if deployment.is_null() {
                    return Err(Error::not_found("This application has no deployments yet."));
                }
                let done = matches!(
                    deployment["status"].as_str(),
                    Some("finished" | "failed" | "cancelled-by-user")
                );
                // Coolify leaves the log out for a token without
                // `read:sensitive`; an empty answer would look like an empty log.
                if deployment.get("logs").is_none() {
                    return Err(
                        Error::auth("Coolify didn't send the log of this deployment.").hint(
                            "Deployment logs need a token with the read:sensitive permission.",
                        ),
                    );
                }
                Ok((build_log(&deployment, debuglogs), done))
            };
            let (mut last, mut done) = read(client.clone())?;
            if ui.json() {
                // The same shape as `app logs --format json`.
                outln!("{}", serde_json::json!({ "logs": last }));
                return Ok(());
            }
            crate::app::print_logs(&tail(&last, lines));
            // Following ends with the deployment. A failed poll tries again,
            // unless the token is rejected or the deployment is gone.
            while follow && !done {
                std::thread::sleep(Duration::from_secs(2));
                let now = match read(client.clone()) {
                    Ok(now) => now,
                    Err(e) if e.lasts() => return Err(e),
                    Err(_) => continue,
                };
                crate::app::print_logs(&crate::app::new_lines(&last, &now.0));
                (last, done) = now;
            }
            Ok(())
        }
    }
}

/// The text of a deployment log. The API stores it as JSON entries with an
/// `output` each; hidden entries (commands, internal steps) show only with
/// `debug`.
fn build_log(deployment: &Value, debug: bool) -> String {
    let raw = deployment["logs"].as_str().unwrap_or_default();
    let Ok(Value::Array(mut entries)) = serde_json::from_str::<Value>(raw) else {
        return raw.to_owned();
    };
    let key = |e: &Value| {
        (
            e["batch"].as_i64().unwrap_or(0),
            e["order"].as_i64().unwrap_or(0),
        )
    };
    entries.sort_by_key(key);
    let lines: Vec<&str> = entries
        .iter()
        .filter(|e| debug || !e["hidden"].as_bool().unwrap_or(false))
        .filter_map(|e| e["output"].as_str())
        .filter(|line| !line.is_empty())
        .collect();
    with_newlines(&lines)
}

/// The lines, each ending with a new line.
fn with_newlines(lines: &[&str]) -> String {
    let mut text = lines.join("\n");
    if !text.is_empty() {
        text.push('\n');
    }
    text
}

/// The last `lines` lines of `text`, or all of it for 0.
/// The value of `--lines`: a number, or `all` (also 0, as in v1).
fn log_lines(input: &str) -> std::result::Result<usize, String> {
    if input == "all" {
        return Ok(0);
    }
    input
        .parse()
        .map_err(|_| "give a number of lines or `all`".to_owned())
}

fn tail(text: &str, lines: usize) -> String {
    if lines == 0 {
        return text.to_owned();
    }
    let all: Vec<&str> = text.lines().collect();
    let start = all.len().saturating_sub(lines);
    with_newlines(&all[start..])
}

#[cfg(test)]
mod tests {
    use super::{COLUMNS, FIELDS, build_log, tail};
    use serde_json::{Value, json};

    #[test]
    fn build_logs_hide_internal_steps() {
        let logs = json!([
            {"output": "second", "batch": 1, "order": 2, "hidden": false},
            {"output": "docker build …", "batch": 1, "order": 1, "hidden": true},
            {"output": "first", "batch": 0, "order": 9, "hidden": false}
        ])
        .to_string();
        let deployment = json!({ "logs": logs });
        assert_eq!(build_log(&deployment, false), "first\nsecond\n");
        assert_eq!(
            build_log(&deployment, true),
            "first\ndocker build …\nsecond\n"
        );
        assert_eq!(
            build_log(&json!({"logs": "plain text"}), false),
            "plain text"
        );
        assert_eq!(tail("a\nb\nc\n", 2), "b\nc\n");
    }

    #[test]
    fn columns_match_openapi() {
        let spec: Value = crate::openapi();
        let schema = &spec["components"]["schemas"]["ApplicationDeploymentQueue"]["properties"];
        for c in COLUMNS.iter().chain(FIELDS) {
            assert!(!schema[c.key].is_null(), "deployment has no {}", c.key);
        }
    }
}

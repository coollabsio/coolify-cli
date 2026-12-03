//! `coolify config`: coolify.json, the file that defines the resources of
//! an environment (Coolify v4.8). A link connects an environment to the
//! file; each apply of the file is a revision with a plan. Without a
//! sub-command, `config` prints the path of the CLI's config file, as the
//! Go CLI does.

use crate::{
    ApiArgs,
    error::{Error, Result},
    resource::{self, Column, Noun, col, put, redact},
    ui::{Face, Ui, safe},
};
use clap::{ArgGroup, Args, Subcommand, ValueEnum};
use serde_json::{Map, Value, json};
use std::{io::Write, path::PathBuf};
use ureq::http::Method;

/// The file that `plan` reads when no other is given.
const DEFAULT_FILE: &str = "coolify.json";

/// The most that the CLI reads of a coolify.json file.
const MAX_FILE: u64 = 1 << 20;

const LINK: Noun = Noun("coolify.json link", "coolify.json links");
const REVISION: Noun = Noun("revision", "revisions");

const LINK_FIELDS: &[Column] = &[
    col("UUID", "uuid"),
    col("MODE", "mode"),
    col("PROJECT", "project"),
    col("ENVIRONMENT", "environment"),
    col("ENVIRONMENT UUID", "environment_uuid"),
    col("REPOSITORY", "repository"),
    col("BRANCH", "branch"),
    col("FILE PATH", "file_path"),
    col("SERVER", "server_uuid"),
    col("DESTINATION", "destination_uuid"),
    col("AUTO APPLY", "auto_apply"),
    col("SUSPENDED", "suspended_at"),
    col("LAST APPLIED", "last_applied_revision_uuid"),
    col("CREATED", "created_at"),
    // Coolify sends these only when it creates a git link.
    col("WEBHOOK SECRET", "webhook_secret"),
    col("GITHUB WEBHOOK", "webhook_urls.github"),
    col("GITLAB WEBHOOK", "webhook_urls.gitlab"),
    col("GITEA WEBHOOK", "webhook_urls.gitea"),
    col("BITBUCKET WEBHOOK", "webhook_urls.bitbucket"),
];

const REVISION_FIELDS: &[Column] = &[
    col("UUID", "uuid"),
    col("STATUS", "status"),
    col("TRIGGER", "trigger"),
    col("COMMIT", "commit_sha"),
    col("ERROR", "error"),
    col("APPROVED", "approved_at"),
    col("APPLIED", "applied_at"),
    col("CREATED", "created_at"),
];

const REVISION_COLUMNS: &[Column] = &[
    col("UUID", "uuid"),
    col("STATUS", "status"),
    col("TRIGGER", "trigger"),
    col("COMMIT", "commit_sha"),
    col("CREATED", "created_at"),
];

#[derive(Args)]
#[command(after_help = "Examples:
  coolify config export ENVIRONMENT -o coolify.json
  coolify config export --app APP
  coolify config plan ENVIRONMENT
  coolify config link create --project shop --environment production
  coolify config apply LINK -f coolify.json
  coolify config approve REVISION")]
pub struct Command {
    #[command(subcommand)]
    command: Option<Config>,
}

#[derive(Subcommand)]
enum Config {
    /// Print an environment, or one application, as a coolify.json file.
    /// The file has no secret values; the token needs the read:sensitive
    /// permission.
    Export {
        /// The UUID of the environment.
        #[arg(
            value_name = "ENVIRONMENT",
            value_parser = resource::uuid,
            required_unless_present = "app",
            conflicts_with = "app"
        )]
        environment: Option<String>,
        /// Export only this application (its UUID), in a file for its
        /// environment.
        #[arg(long, value_name = "APP", value_parser = resource::uuid)]
        app: Option<String>,
        /// Write the file here (readable only by you) instead of to stdout.
        #[arg(long, short, value_name = "FILE")]
        output: Option<PathBuf>,
        #[command(flatten)]
        api: ApiArgs,
    },
    /// Compare a coolify.json file with an environment: the changes,
    /// errors, warnings, and missing values. Nothing changes. Exits with 1
    /// when the file has errors.
    Plan {
        /// The UUID of the environment.
        #[arg(value_name = "ENVIRONMENT", value_parser = resource::uuid)]
        environment: String,
        /// The coolify.json file; `-` reads stdin.
        #[arg(long, short, value_name = "FILE", default_value = DEFAULT_FILE)]
        file: String,
        #[command(flatten)]
        api: ApiArgs,
    },
    /// Link an environment to coolify.json, and manage the link.
    #[command(subcommand)]
    Link(Link),
    /// Create resources one time from a coolify.json file in a repository.
    /// The file doesn't manage them after that.
    #[command(subcommand)]
    Template(Template),
    /// List the revisions of a link, newest first (the last 50).
    Revisions {
        /// The UUID of the link.
        #[arg(value_name = "LINK", value_parser = resource::uuid)]
        link: String,
        #[command(flatten)]
        api: ApiArgs,
    },
    /// Plan and apply coolify.json. A plan without destructive changes
    /// applies now; one with them waits for `config approve`. A git link
    /// takes no file: Coolify plans the head of its branch. Exits with 1
    /// when the revision fails.
    Apply {
        /// The UUID of the link.
        #[arg(value_name = "LINK", value_parser = resource::uuid)]
        link: String,
        /// The coolify.json file of an api link; `-` reads stdin.
        #[arg(long, short, value_name = "FILE")]
        file: Option<String>,
        #[command(flatten)]
        api: ApiArgs,
    },
    /// Pause the sync of a link. Its resources can be edited in Coolify
    /// again. Team admins only.
    Suspend {
        /// The UUID of the link.
        #[arg(value_name = "LINK", value_parser = resource::uuid)]
        link: String,
        #[command(flatten)]
        api: ApiArgs,
    },
    /// Show the plan of the latest file of a paused link; with --confirm,
    /// resume the sync and apply it. Team admins only.
    Resume {
        /// The UUID of the link.
        #[arg(value_name = "LINK", value_parser = resource::uuid)]
        link: String,
        /// Resume and apply the file. The token needs the deploy permission.
        #[arg(long)]
        confirm: bool,
        #[command(flatten)]
        api: ApiArgs,
    },
    /// Approve a revision that waits for approval, and apply it. Removed
    /// resources keep their data, except those of --delete-data.
    Approve {
        /// The UUID of the revision.
        #[arg(value_name = "REVISION", value_parser = resource::uuid)]
        revision: String,
        /// Delete the data of this removed resource too, by its key in the
        /// file. Comma-separated or repeated. This can't be undone.
        #[arg(long, value_name = "KEY", value_delimiter = ',', value_parser = resource::text)]
        delete_data: Vec<String>,
        /// Don't ask before --delete-data. Needed without a terminal.
        #[arg(long, short, alias = "force", short_alias = 'f')]
        yes: bool,
        #[command(flatten)]
        api: ApiArgs,
    },
    /// Release an apply that is stuck, so the link can apply again. Team
    /// admins only.
    Release {
        /// The UUID of the revision.
        #[arg(value_name = "REVISION", value_parser = resource::uuid)]
        revision: String,
        #[command(flatten)]
        api: ApiArgs,
    },
    /// Plan the file of a revision again.
    Retry {
        /// The UUID of the revision.
        #[arg(value_name = "REVISION", value_parser = resource::uuid)]
        revision: String,
        #[command(flatten)]
        api: ApiArgs,
    },
}

#[derive(Subcommand)]
enum Link {
    /// Link an environment to coolify.json. A project or environment that
    /// doesn't exist is created. Team admins only. An api link applies the
    /// files of `config apply`; a git link reads the file from its branch
    /// on each push.
    Create(Box<Create>),
    /// Show a link.
    Get {
        /// The UUID of the link.
        #[arg(value_name = "LINK", value_parser = resource::uuid)]
        link: String,
        #[command(flatten)]
        api: ApiArgs,
    },
    /// Change auto apply or the server of a link. A new server plans the
    /// file again; resources that move wait for approval.
    #[command(group(ArgGroup::new("change").required(true).multiple(true).args(["auto_apply", "server_uuid", "destination_uuid"])))]
    Update {
        /// The UUID of the link.
        #[arg(value_name = "LINK", value_parser = resource::uuid)]
        link: String,
        /// Apply plans without destructive changes on their own.
        #[arg(long, num_args = 0..=1, default_missing_value = "true", require_equals = true, value_name = "BOOL")]
        auto_apply: Option<bool>,
        /// The new default server. The token needs the deploy permission.
        #[arg(long, value_parser = resource::uuid)]
        server_uuid: Option<String>,
        /// The destination on that server, when it has more than one.
        #[arg(long, value_parser = resource::uuid, requires = "server_uuid")]
        destination_uuid: Option<String>,
        #[command(flatten)]
        api: ApiArgs,
    },
    /// Remove a link. The resources stay, and can be edited in Coolify
    /// again.
    Delete {
        /// The UUID of the link.
        #[arg(value_name = "LINK", value_parser = resource::uuid)]
        link: String,
        /// Don't ask first. Needed without a terminal.
        #[arg(long, short, alias = "force", short_alias = 'f')]
        yes: bool,
        #[command(flatten)]
        api: ApiArgs,
    },
}

#[derive(Subcommand)]
enum Template {
    /// Read coolify.json from a repository, and plan the resources that it
    /// creates in an environment. Nothing changes. Exits with 1 when the
    /// file has errors.
    #[command(after_help = "Examples:
  coolify config template plan ENVIRONMENT --repository https://github.com/acme/shop \\
    --branch main --source-type public --server-uuid SERVER")]
    Plan(Box<FromGit>),
    /// Create the resources of coolify.json in an environment, from the
    /// commit of the plan. Nothing deploys.
    #[command(after_help = "Examples:
  coolify config template create ENVIRONMENT --repository https://github.com/acme/shop \\
    --branch main --source-type public --server-uuid SERVER --commit SHA")]
    Create {
        #[command(flatten)]
        repository: Box<FromGit>,
        /// The full SHA of the commit that `template plan` shows. Without
        /// it, the head of the branch.
        #[arg(long, value_parser = resource::sha)]
        commit: Option<String>,
    },
}

/// The coolify.json file of a template, and where its resources go.
#[derive(Args)]
struct FromGit {
    /// The UUID of the environment.
    #[arg(value_name = "ENVIRONMENT", value_parser = resource::uuid)]
    environment: String,
    /// The repository: a URL, or owner/name for a git app.
    #[arg(long, value_parser = resource::text)]
    repository: String,
    /// The branch.
    #[arg(long, value_parser = resource::text)]
    branch: String,
    /// The path of the file in the repository. Coolify's default is
    /// coolify.json.
    #[arg(long, value_parser = resource::text)]
    file_path: Option<String>,
    /// How Coolify reads the repository.
    #[arg(long, value_enum)]
    source_type: Source,
    /// The UUID of the git app or the deploy key.
    #[arg(long, value_parser = resource::uuid)]
    source_uuid: Option<String>,
    /// The server that reads the file, and that runs the resources that
    /// name no server.
    #[arg(long, value_parser = resource::uuid)]
    server_uuid: String,
    /// The destination on that server, when it has more than one.
    #[arg(long, value_parser = resource::uuid)]
    destination_uuid: Option<String>,
    #[command(flatten)]
    api: ApiArgs,
}

impl FromGit {
    /// The request body, without the environment and the connection.
    fn body(&self) -> Map<String, Value> {
        let mut body = Map::new();
        put(&mut body, "repository", Some(&self.repository));
        put(&mut body, "branch", Some(&self.branch));
        put(&mut body, "file_path", self.file_path.as_ref());
        put(&mut body, "source_type", Some(self.source_type.name()));
        put(&mut body, "source_uuid", self.source_uuid.as_ref());
        put(&mut body, "server_uuid", Some(&self.server_uuid));
        put(
            &mut body,
            "destination_uuid",
            self.destination_uuid.as_ref(),
        );
        body
    }
}

#[derive(Args)]
#[command(after_help = "Examples:
  coolify config link create --project shop --environment production
  coolify config link create --project shop --environment production --mode git \\
    --repository https://github.com/acme/shop --branch main --source-type public --server-uuid SERVER")]
struct Create {
    /// The project name.
    #[arg(long, value_parser = resource::text)]
    project: String,
    /// The environment name.
    #[arg(long, value_parser = resource::text)]
    environment: String,
    /// Where the file comes from.
    #[arg(long, value_enum, default_value = "api")]
    mode: Mode,
    /// Apply plans without destructive changes on their own.
    #[arg(long, num_args = 0..=1, default_missing_value = "true", require_equals = true, value_name = "BOOL")]
    auto_apply: Option<bool>,
    /// The repository of a git link: a URL, or owner/name for a git app.
    #[arg(long, value_parser = resource::text)]
    repository: Option<String>,
    /// The branch of a git link.
    #[arg(long, value_parser = resource::text)]
    branch: Option<String>,
    /// The path of the file in the repository. Coolify's default is
    /// coolify.json.
    #[arg(long, value_parser = resource::text)]
    file_path: Option<String>,
    /// How Coolify reads the repository of a git link.
    #[arg(long, value_enum)]
    source_type: Option<Source>,
    /// The UUID of the git app or the deploy key.
    #[arg(long, value_parser = resource::uuid)]
    source_uuid: Option<String>,
    /// The server that reads the file (git link), and that runs the
    /// resources that name no server.
    #[arg(long, value_parser = resource::uuid)]
    server_uuid: Option<String>,
    /// The destination on that server, when it has more than one.
    #[arg(long, value_parser = resource::uuid)]
    destination_uuid: Option<String>,
    #[command(flatten)]
    api: ApiArgs,
}

#[derive(Clone, Copy, ValueEnum)]
enum Mode {
    Api,
    Git,
}

#[derive(Clone, Copy, ValueEnum)]
#[value(rename_all = "snake_case")]
enum Source {
    Public,
    GithubApp,
    GitlabApp,
    GiteaApp,
    DeployKey,
}

impl Source {
    fn name(self) -> &'static str {
        match self {
            Source::Public => "public",
            Source::GithubApp => "github_app",
            Source::GitlabApp => "gitlab_app",
            Source::GiteaApp => "gitea_app",
            Source::DeployKey => "deploy_key",
        }
    }
}

pub fn run(command: Command, ui: Ui) -> Result<()> {
    let Some(command) = command.command else {
        // As in the Go CLI: the path of the CLI's own config file.
        crate::ui::line(&crate::config::path()?.display().to_string());
        return Ok(());
    };
    match command {
        Config::Export {
            environment,
            app,
            output,
            api,
        } => {
            let path = match (environment, app) {
                (_, Some(app)) => format!("/applications/{app}/config/export"),
                (Some(environment), None) => format!("/environments/{environment}/config/export"),
                // clap needs one of them.
                (None, None) => unreachable!("ENVIRONMENT or --app is required"),
            };
            export(path, output, &api, ui)
        }
        Config::Plan {
            environment,
            file,
            api,
        } => {
            let body = json!({ "file": read_file(&file)? });
            let path = format!("/environments/{environment}/config/plan");
            let (client, label) = crate::client(&api)?;
            let plan = post(client, &label, ui, path, Some(body))?;
            show_plan(ui, &plan);
            plan_error(&plan)
        }
        Config::Link(command) => link(command, ui),
        Config::Template(command) => template(command, ui),
        Config::Revisions { link, api } => {
            let (client, label) = crate::client(&api)?;
            let path = format!("/config/links/{link}/revisions");
            resource::list(client, &label, ui, &REVISION, &path, REVISION_COLUMNS)
        }
        Config::Apply { link, file, api } => {
            let body = file
                .map(|file| read_file(&file).map(|text| json!({ "file": text })))
                .transpose()?;
            let (client, label) = crate::client(&api)?;
            let path = format!("/config/links/{link}/apply");
            // A failed revision comes with 422: show it, and its reason.
            let revision = match post(client, &label, ui, path, body) {
                Err(e) => match e.answer() {
                    Some(answer) if answer["uuid"].is_string() && answer["status"].is_string() => {
                        let mut answer = answer.clone();
                        if !ui.sensitive() {
                            redact(&mut answer);
                        }
                        answer
                    }
                    _ => return Err(e),
                },
                Ok(revision) => revision,
            };
            show_revision(ui, &label, &revision)
        }
        Config::Suspend { link, api } => {
            let (client, label) = crate::client(&api)?;
            let path = format!("/config/links/{link}/suspend");
            let value = post(client, &label, ui, path, None)?;
            show_link(ui, &label, &value)
        }
        Config::Resume { link, confirm, api } => resume(&link, confirm, &api, ui),
        Config::Approve {
            revision,
            delete_data,
            yes,
            api,
        } => {
            if !delete_data.is_empty() {
                resource::confirm(
                    ui,
                    yes,
                    "config approve",
                    &format!("Delete the data of {}?", delete_data.join(", ")),
                )?;
            }
            let body = (!delete_data.is_empty()).then(|| json!({ "delete_data": delete_data }));
            revision_action(&revision, "approve", body, &api, ui)
        }
        Config::Release { revision, api } => revision_action(&revision, "release", None, &api, ui),
        Config::Retry { revision, api } => revision_action(&revision, "retry", None, &api, ui),
    }
}

fn link(command: Link, ui: Ui) -> Result<()> {
    match command {
        Link::Create(create) => {
            let Create {
                project,
                environment,
                mode,
                auto_apply,
                repository,
                branch,
                file_path,
                source_type,
                source_uuid,
                server_uuid,
                destination_uuid,
                api,
            } = *create;
            let mut body = Map::new();
            put(&mut body, "project", Some(project));
            put(&mut body, "environment", Some(environment));
            let mode = match mode {
                Mode::Api => "api",
                Mode::Git => "git",
            };
            put(&mut body, "mode", Some(mode));
            put(&mut body, "auto_apply", auto_apply);
            put(&mut body, "repository", repository);
            put(&mut body, "branch", branch);
            put(&mut body, "file_path", file_path);
            put(&mut body, "source_type", source_type.map(Source::name));
            put(&mut body, "source_uuid", source_uuid);
            put(&mut body, "server_uuid", server_uuid);
            put(&mut body, "destination_uuid", destination_uuid);
            let (client, label) = crate::client(&api)?;
            let value = post(
                client,
                &label,
                ui,
                "/config/links".to_owned(),
                Some(Value::Object(body)),
            )?;
            show_link(ui, &label, &value)?;
            if value["webhook_secret"] == "********" {
                ui.note("The webhook secret is hidden: --show-sensitive shows it. Team admins see it on the coolify.json page of Coolify too.");
            }
            Ok(())
        }
        Link::Get { link, api } => {
            let (client, label) = crate::client(&api)?;
            let message = format!("Looking up the link on {label}…");
            let value = resource::fetch(client, ui, &message, format!("/config/links/{link}"))?;
            show_link(ui, &label, &value)
        }
        Link::Update {
            link,
            auto_apply,
            server_uuid,
            destination_uuid,
            api,
        } => {
            let mut body = Map::new();
            put(&mut body, "auto_apply", auto_apply);
            put(&mut body, "server_uuid", server_uuid);
            put(&mut body, "destination_uuid", destination_uuid);
            let (client, label) = crate::client(&api)?;
            let request = (
                Method::PATCH,
                format!("/config/links/{link}"),
                Some(Value::Object(body)),
            );
            let value = resource::send(client, &label, ui, request)?;
            show_link(ui, &label, &value)
        }
        Link::Delete { link, yes, api } => {
            resource::confirm(
                ui,
                yes,
                "config link delete",
                &format!("Disconnect link {link} from coolify.json?"),
            )?;
            let request = (Method::DELETE, format!("/config/links/{link}"), None);
            let message = format!("Disconnected link {link}. Its resources stay.");
            resource::change_at(&api, ui, request, &message)?;
            Ok(())
        }
    }
}

fn template(command: Template, ui: Ui) -> Result<()> {
    match command {
        Template::Plan(repository) => {
            let (client, label) = crate::client(&repository.api)?;
            let path = format!(
                "/environments/{}/config/template/plan",
                repository.environment
            );
            let body = Value::Object(repository.body());
            let plan = post(client, &label, ui, path, Some(body))?;
            show_plan(ui, &plan);
            if let (false, Some(commit)) = (ui.json(), plan["commit"].as_str()) {
                let next = format!(
                    "Create the resources of this commit with the same flags and: --commit {}",
                    safe(commit)
                );
                if ui.rich() {
                    ui.note(&next);
                } else {
                    errln!("{next}");
                }
            }
            plan_error(&plan)
        }
        Template::Create { repository, commit } => {
            let (client, label) = crate::client(&repository.api)?;
            let path = format!("/environments/{}/config/template", repository.environment);
            let mut body = repository.body();
            put(&mut body, "commit", commit);
            let value = post(client, &label, ui, path, Some(Value::Object(body)))?;
            if ui.json() {
                outln!("{value}");
                return Ok(());
            }
            let resources = value["resources"].as_array().map_or(&[][..], Vec::as_slice);
            let rows: Vec<Vec<String>> = resources
                .iter()
                .map(|r| {
                    ["uuid", "type", "name"]
                        .map(|key| resource::cell(&r[key]))
                        .to_vec()
                })
                .collect();
            let count = match rows.len() {
                1 => "1 resource".to_owned(),
                n => format!("{n} resources"),
            };
            ui.say(Face::Happy, &format!("Created {count}. Nothing deployed."));
            ui.table(&["UUID", "TYPE", "NAME"], &rows);
            Ok(())
        }
    }
}

/// `config export`: the file as Coolify makes it, indented, with its keys
/// in Coolify's order.
fn export(path: String, output: Option<PathBuf>, api: &ApiArgs, ui: Ui) -> Result<()> {
    let (client, label) = crate::client(api)?;
    let raw = ui.check(
        &format!("Exporting coolify.json on {label}…"),
        move || client.send(Method::GET, &path, None),
    )?;
    let text = std::str::from_utf8(&raw)
        .ok()
        .filter(|text| serde_json::from_str::<Value>(text).is_ok_and(|v| v.is_object()))
        .ok_or_else(|| resource::unreadable(&label))?;
    // JSON keeps DEL and the C1 controls as they are; a terminal acts on them.
    let file = crate::ui::json_escaped(&indent(text));
    let Some(output) = output else {
        crate::ui::write_text(&file);
        return Ok(());
    };
    let fail = |e: std::io::Error| {
        Error::config(format!("Couldn't write {}.", output.display())).cause(e.to_string())
    };
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    options
        .open(&output)
        .and_then(|mut f| f.write_all(file.as_bytes()))
        .map_err(fail)?;
    ui.say(
        Face::Happy,
        &format!("Exported to {}.", safe(&output.display().to_string())),
    );
    Ok(())
}

/// Indents valid JSON text with four spaces, and keeps the order of its
/// keys. PHP writes `/` as `\/`; the file gets a plain `/`.
fn indent(text: &str) -> String {
    let mut out = String::with_capacity(text.len() * 2);
    let mut depth = 0usize;
    let mut in_string = false;
    let mut escaped = false;
    let mut chars = text.chars().peekable();
    let newline = |out: &mut String, depth: usize| {
        out.push('\n');
        out.push_str(&"    ".repeat(depth));
    };
    while let Some(c) = chars.next() {
        if in_string {
            if escaped {
                escaped = false;
                if c != '/' {
                    out.push('\\');
                }
                out.push(c);
            } else if c == '\\' {
                escaped = true;
            } else {
                in_string = c != '"';
                out.push(c);
            }
            continue;
        }
        match c {
            '"' => {
                in_string = true;
                out.push(c);
            }
            '{' | '[' => {
                while chars.peek().is_some_and(|c| c.is_whitespace()) {
                    chars.next();
                }
                out.push(c);
                let close = if c == '{' { '}' } else { ']' };
                if chars.peek() == Some(&close) {
                    chars.next();
                    out.push(close);
                } else {
                    depth += 1;
                    newline(&mut out, depth);
                }
            }
            '}' | ']' => {
                depth = depth.saturating_sub(1);
                newline(&mut out, depth);
                out.push(c);
            }
            ',' => {
                out.push(c);
                newline(&mut out, depth);
            }
            ':' => out.push_str(": "),
            c if c.is_whitespace() => {}
            c => out.push(c),
        }
    }
    out.push('\n');
    out
}

fn resume(link: &str, confirm: bool, api: &ApiArgs, ui: Ui) -> Result<()> {
    let (client, label) = crate::client(api)?;
    let query = if confirm { "?confirm=1" } else { "" };
    let path = format!("/config/links/{link}/resume{query}");
    let value = post(client, &label, ui, path, None)?;
    if !confirm {
        show_plan(ui, &value);
        ui.note(&format!(
            "Resume and apply with: coolify config resume {link} --confirm"
        ));
        return plan_error(&value);
    }
    if ui.json() {
        outln!("{value}");
        return revision_error(&value["revision"]);
    }
    show_link(ui, &label, &value["link"])?;
    if value["revision"].is_object() {
        show_revision(ui, &label, &value["revision"])?;
    }
    Ok(())
}

fn revision_action(
    revision: &str,
    action: &str,
    body: Option<Value>,
    api: &ApiArgs,
    ui: Ui,
) -> Result<()> {
    let (client, label) = crate::client(api)?;
    let path = format!("/config/revisions/{revision}/{action}");
    let value = post(client, &label, ui, path, body)?;
    show_revision(ui, &label, &value)
}

fn post(
    client: crate::api::Client,
    label: &str,
    ui: Ui,
    path: String,
    body: Option<Value>,
) -> Result<Value> {
    resource::send(client, label, ui, (Method::POST, path, body))
}

/// A coolify.json file, or stdin for `-`.
fn read_file(path: &str) -> Result<String> {
    resource::read_text(path, MAX_FILE)
}

fn show_link(ui: Ui, label: &str, value: &Value) -> Result<()> {
    resource::show_fields(value, label, ui, &LINK, LINK_FIELDS)
}

/// A revision, its plan at a terminal, and the next step. A failed
/// revision is an error.
fn show_revision(ui: Ui, label: &str, value: &Value) -> Result<()> {
    resource::show_fields(value, label, ui, &REVISION, REVISION_FIELDS)?;
    if ui.rich() && value["plan"].is_object() {
        show_plan(ui, &value["plan"]);
    }
    if value["status"] == "waiting_approval" {
        let uuid = resource::cell(&value["uuid"]);
        if value["approved_at"].is_null() {
            ui.note(&format!("Approve it with: coolify config approve {uuid}"));
        } else {
            ui.note("Approved. Coolify applies it in the background.");
        }
    }
    revision_error(value)
}

fn revision_error(value: &Value) -> Result<()> {
    if value["status"] != "failed" {
        return Ok(());
    }
    let uuid = resource::cell(&value["uuid"]);
    let error = Error::api(format!("Revision {uuid} failed."));
    Err(match value["error"].as_str() {
        Some(reason) => error.hint(reason.chars().take(500).collect::<String>()),
        None => error,
    })
}

/// A plan: the table of its changes, then its warnings and missing values.
/// The errors are the error of the command (see `plan_error`).
fn show_plan(ui: Ui, plan: &Value) {
    if ui.json() {
        outln!("{plan}");
        return;
    }
    let changes = plan["changes"].as_array().map_or(&[][..], Vec::as_slice);
    match changes.len() {
        0 => ui.say(Face::Idle, "No changes."),
        1 => ui.say(Face::Happy, "1 change."),
        n => ui.say(Face::Happy, &format!("{n} changes.")),
    }
    if !changes.is_empty() {
        let rows: Vec<Vec<String>> = changes
            .iter()
            .map(|change| {
                vec![
                    resource::cell(&change["key"]),
                    resource::cell(&change["kind"]),
                    resource::cell(&change["path"]),
                    if change["destructive"] == true {
                        "yes"
                    } else {
                        "no"
                    }
                    .to_owned(),
                ]
            })
            .collect();
        ui.table(&["RESOURCE", "CHANGE", "SETTING", "DESTRUCTIVE"], &rows);
    }
    if plan["removes_all"] == true {
        ui.note("This plan removes all resources of the environment.");
    }
    if plan["destructive"] == true {
        ui.note("This plan has destructive changes, so it waits for approval.");
    }
    let mut problems: Vec<String> = plan["warnings"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|warning| format!("Warning: {}", resource::cell(warning)))
        .collect();
    // PHP sends an empty map as [].
    if let Some(missing) = plan["missing_required"].as_object() {
        for (key, names) in missing {
            let names: Vec<String> = names
                .as_array()
                .into_iter()
                .flatten()
                .map(resource::cell)
                .collect();
            problems.push(format!(
                "Missing required values of {}: {}",
                safe(key),
                names.join(", ")
            ));
        }
    }
    for problem in problems {
        if ui.rich() {
            ui.note(&problem);
        } else {
            errln!("{problem}");
        }
    }
}

/// The errors of a plan, as the error of the command.
fn plan_error(plan: &Value) -> Result<()> {
    let errors = plan["errors"].as_array().map_or(&[][..], Vec::as_slice);
    if errors.is_empty() {
        return Ok(());
    }
    let lines: Vec<String> = errors
        .iter()
        .take(20)
        .map(
            |error| match error["path"].as_str().filter(|p| !p.is_empty()) {
                Some(path) => format!("  {}: {}", safe(path), resource::cell(&error["message"])),
                None => format!("  {}", resource::cell(&error["message"])),
            },
        )
        .collect();
    let count = match errors.len() {
        1 => "1 error".to_owned(),
        n => format!("{n} errors"),
    };
    Err(Error::api(format!(
        "The file has {count}:\n{}",
        lines.join("\n")
    )))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn export_keeps_the_order_and_unescapes_slashes() {
        let raw = r#"{"version":1,"resources":{"web":{"image":"ghcr.io\/acme\/web","ports":[],"env":{},"q":"a\"b\\\/c"}},"a":[1,{"b":null}]}"#;
        assert_eq!(
            indent(raw),
            "{\n    \"version\": 1,\n    \"resources\": {\n        \"web\": {\n            \"image\": \"ghcr.io/acme/web\",\n            \"ports\": [],\n            \"env\": {},\n            \"q\": \"a\\\"b\\\\/c\"\n        }\n    },\n    \"a\": [\n        1,\n        {\n            \"b\": null\n        }\n    ]\n}\n"
        );
        let back: Value = serde_json::from_str(&indent(raw)).unwrap();
        assert_eq!(back, serde_json::from_str::<Value>(raw).unwrap());
    }
}

//! `coolify app previews`: preview deployments of pull requests.

use super::{flags, lines, logs};
use crate::{
    error::Result,
    resource::{self, Column, Noun, Target, col, put},
    ui::Ui,
};
use clap::{Subcommand, ValueEnum};
use serde::Serialize;
use serde_json::{Map, Value};
use ureq::http::Method;

const NOUN: Noun = Noun("preview", "previews");

const COLUMNS: &[Column] = &[
    col("PR", "pull_request_id"),
    col("STATUS", "status"),
    col("DOMAINS", "domains"),
    col("GIT", "git_type"),
    col("URL", "pull_request_html_url"),
    col("UUID", "uuid"),
];

#[derive(Clone, Copy, ValueEnum, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum GitType {
    Github,
    Gitlab,
    Gitea,
    Bitbucket,
}

#[derive(Subcommand)]
pub enum Previews {
    /// List the previews of an application.
    List(Target),
    /// Show the preview of a pull request.
    Get {
        #[command(flatten)]
        target: Target,
        /// The pull request number.
        pr: u32,
    },
    /// Create the preview of a pull request, and deploy it.
    #[command(aliases = ["open", "deploy"])]
    Create {
        #[command(flatten)]
        target: Target,
        /// The pull request number.
        pr: u32,
        /// The pull request URL.
        #[arg(long)]
        url: Option<String>,
        /// Where the pull request is.
        #[arg(long, value_enum)]
        git_type: Option<GitType>,
        /// The commit to deploy (needed for Bitbucket).
        #[arg(long)]
        commit: Option<String>,
        /// The image tag (Docker image applications only).
        #[arg(long)]
        docker_tag: Option<String>,
        /// Build without the build cache.
        #[arg(long)]
        force: bool,
        /// Only create the preview; don't deploy it.
        #[arg(long)]
        no_deploy: bool,
    },
    /// Change the domains of a preview.
    #[command(group(clap::ArgGroup::new("change").required(true).args(["domains", "compose_domain"])))]
    Update {
        #[command(flatten)]
        target: Target,
        /// The pull request number.
        pr: u32,
        /// Domains, comma-separated, with the scheme.
        #[arg(long)]
        domains: Option<String>,
        #[command(flatten)]
        compose: flags::ComposeDomains,
        /// Save the domains even when another resource uses them.
        #[arg(long)]
        force_domain_override: bool,
    },
    /// Delete a preview. It asks first; --yes skips the question.
    Delete {
        #[command(flatten)]
        target: Target,
        /// The pull request number.
        pr: u32,
        /// Don't ask. Needed without a terminal.
        #[arg(long, short, alias = "force", short_alias = 'f')]
        yes: bool,
    },
    /// Show the logs of a preview.
    Logs {
        #[command(flatten)]
        target: Target,
        /// The pull request number.
        pr: u32,
        /// How many lines from the end, or `all`.
        #[arg(long, short = 'n', default_value = "100", value_parser = lines, allow_hyphen_values = true)]
        lines: String,
        /// Keep showing new lines until Ctrl+C.
        #[arg(long, short)]
        follow: bool,
        /// Add a timestamp to each line.
        #[arg(long)]
        show_timestamps: bool,
        /// Only the container of this Docker Compose service.
        #[arg(long)]
        service: Option<String>,
    },
}

fn send(
    target: &Target,
    ui: Ui,
    json: bool,
    request: (Method, String, Option<Map<String, Value>>),
    message: &str,
) -> Result<Value> {
    let (method, suffix, body) = request;
    let (client, label) = crate::client(&target.api)?;
    let path = format!("/applications/{}/previews{suffix}", target.uuid);
    resource::change(
        client,
        &label,
        ui,
        json,
        (method, path, body.map(Value::Object)),
        message,
    )
}

pub fn run(command: Previews, ui: Ui, json: bool) -> Result<()> {
    match command {
        Previews::List(target) => {
            let (client, label) = crate::client(&target.api)?;
            let path = format!("/applications/{}/previews", target.uuid);
            resource::list(client, &label, ui, json, &NOUN, &path, COLUMNS)
        }
        Previews::Get { target, pr } => {
            let (client, label) = crate::client(&target.api)?;
            let path = format!("/applications/{}/previews/{pr}", target.uuid);
            resource::show(client, &label, ui, json, &NOUN, &path, COLUMNS)
        }
        Previews::Create {
            target,
            pr,
            url,
            git_type,
            commit,
            docker_tag,
            force,
            no_deploy,
        } => {
            let mut body = Map::new();
            put(&mut body, "pull_request_id", Some(pr));
            put(&mut body, "pull_request_html_url", url);
            put(&mut body, "git_type", git_type);
            put(&mut body, "commit", commit);
            put(&mut body, "docker_tag", docker_tag);
            put(&mut body, "force", force.then_some(true));
            put(&mut body, "instant_deploy", no_deploy.then_some(false));
            let message = format!("Created the preview of pull request {pr}.");
            let answer = send(
                &target,
                ui,
                json,
                (Method::POST, String::new(), Some(body)),
                &message,
            )?;
            super::print_uuid(ui, json, &answer["deployment_uuid"], "The deployment");
            Ok(())
        }
        Previews::Update {
            target,
            pr,
            domains,
            compose,
            force_domain_override,
        } => {
            let mut body = Map::new();
            put(&mut body, "domains", domains);
            compose.put(&mut body)?;
            put(
                &mut body,
                "force_domain_override",
                force_domain_override.then_some(true),
            );
            let message = format!("Updated the preview of pull request {pr}.");
            send(
                &target,
                ui,
                json,
                (Method::PATCH, format!("/{pr}"), Some(body)),
                &message,
            )?;
            Ok(())
        }
        Previews::Delete { target, pr, yes } => {
            let question = format!("Delete the preview of pull request {pr}?");
            resource::confirm(ui, yes, "app previews delete", &question)?;
            let message = format!("Deleted the preview of pull request {pr}.");
            send(
                &target,
                ui,
                json,
                (Method::DELETE, format!("/{pr}"), None),
                &message,
            )?;
            Ok(())
        }
        Previews::Logs {
            target,
            pr,
            lines,
            follow,
            show_timestamps,
            service,
        } => {
            let (client, label) = crate::client(&target.api)?;
            let mut path = format!(
                "/applications/{}/previews/{pr}/logs?lines={lines}",
                target.uuid
            );
            if show_timestamps {
                path.push_str("&show_timestamps=true");
            }
            if let Some(service) = service {
                path = format!("{path}&service_name={}", resource::encode(&service));
            }
            logs(&client, &label, ui, json, &path, follow)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::COLUMNS;
    use serde_json::Value;

    #[test]
    fn columns_match_openapi() {
        let spec: Value = serde_json::from_str(
            &std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/openapi/coolify.json"))
                .unwrap(),
        )
        .unwrap();
        let schema = &spec["paths"]["/applications/{uuid}/previews"]["get"]["responses"]["200"]["content"]
            ["application/json"]["schema"]["items"];
        let schema = match schema["$ref"].as_str() {
            Some(r) => {
                &spec["components"]["schemas"][r.trim_start_matches("#/components/schemas/")]
            }
            None => schema,
        };
        for c in COLUMNS {
            assert!(
                !schema["properties"][c.key].is_null(),
                "preview has no {}",
                c.key
            );
        }
    }
}

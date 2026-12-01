use crate::{
    ApiArgs,
    api::Client,
    error::Result,
    resource::{self, Column, Noun, Target, col, put},
    ui::{
        Face, Ui,
        theme::{Tone, paint},
    },
};
use clap::Subcommand;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use ureq::http::Method;

const NOUN: Noun = Noun("project", "projects");
const FIELDS: &[Column] = &[
    col("UUID", "uuid"),
    col("Name", "name"),
    col("Description", "description"),
];
/// The list has only these fields: Coolify selects `id`, `name`, and `uuid`
/// (the spec promises more).
const ENVIRONMENTS: &[Column] = &[col("NAME", "name"), col("UUID", "uuid")];
const ENVIRONMENT_FIELDS: &[Column] = &[
    col("Name", "name"),
    col("Description", "description"),
    col("Created", "created_at"),
    col("Updated", "updated_at"),
];

#[derive(Subcommand)]
pub enum Command {
    /// List projects.
    List(ApiArgs),
    /// Show a project.
    Get(Target),
    /// Create a project.
    Create {
        #[arg(long)]
        name: String,
        #[arg(long)]
        description: Option<String>,
        #[command(flatten)]
        api: ApiArgs,
    },
    /// Change a project. Only the given values change.
    #[command(group(clap::ArgGroup::new("change").required(true).multiple(true).args(["name", "description"])))]
    Update {
        #[command(flatten)]
        target: Target,
        #[arg(long)]
        name: Option<String>,
        #[arg(long)]
        description: Option<String>,
    },
    /// Delete a project. It asks first; --yes skips the question.
    Delete {
        #[command(flatten)]
        target: Target,
        /// Don't ask. Needed without a terminal.
        #[arg(long, short, alias = "force", short_alias = 'f')]
        yes: bool,
    },
    /// The environments of a project.
    #[command(subcommand, aliases = ["environment", "env"])]
    Environments(Environments),
    /// Change an environment (the same as `environments update`).
    #[command(group(clap::ArgGroup::new("change").required(true).multiple(true).args(["name", "description"])))]
    UpdateEnvironment {
        #[command(flatten)]
        target: Target,
        /// The environment, by name or UUID.
        environment: String,
        #[arg(long)]
        name: Option<String>,
        #[arg(long)]
        description: Option<String>,
    },
}

#[derive(Subcommand)]
pub enum Environments {
    /// List the environments of a project.
    List(Target),
    /// Show an environment.
    Get {
        #[command(flatten)]
        target: Target,
        /// The environment, by name or UUID.
        environment: String,
    },
    /// Create an environment.
    Create {
        #[command(flatten)]
        target: Target,
        #[arg(long)]
        name: String,
    },
    /// Change an environment. Only the given values change.
    #[command(group(clap::ArgGroup::new("change").required(true).multiple(true).args(["name", "description"])))]
    Update {
        #[command(flatten)]
        target: Target,
        /// The environment, by name or UUID.
        environment: String,
        #[arg(long)]
        name: Option<String>,
        #[arg(long)]
        description: Option<String>,
    },
    /// Delete an empty environment. It asks first; --yes skips the
    /// question.
    Delete {
        #[command(flatten)]
        target: Target,
        /// The environment, by name or UUID.
        environment: String,
        /// Don't ask. Needed without a terminal.
        #[arg(long, short, alias = "force", short_alias = 'f')]
        yes: bool,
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
    let path = format!("/projects/{}{suffix}", target.uuid);
    resource::change(
        client,
        &label,
        ui,
        json,
        (method, path, body.map(Value::Object)),
        message,
    )
}

fn name_and_description(name: Option<String>, description: Option<String>) -> Map<String, Value> {
    let mut body = Map::new();
    put(&mut body, "name", name);
    put(&mut body, "description", description);
    body
}

pub fn run(command: Command, ui: Ui, json: bool) -> Result<()> {
    match command {
        Command::List(api) => {
            let (client, label) = crate::client(&api)?;
            list(client, &label, ui, json)
        }
        Command::Get(target) => {
            let (client, label) = crate::client(&target.api)?;
            let path = format!("/projects/{}", target.uuid);
            resource::show(client, &label, ui, json, &NOUN, &path, FIELDS)
        }
        Command::Create {
            name,
            description,
            api,
        } => {
            let (client, label) = crate::client(&api)?;
            let body = name_and_description(Some(name.clone()), description);
            let request = (
                Method::POST,
                "/projects".to_owned(),
                Some(Value::Object(body)),
            );
            let answer = resource::change(
                client,
                &label,
                ui,
                json,
                request,
                &format!("Created project {name}."),
            )?;
            crate::app::print_uuid(ui, json, &answer["uuid"], "Its UUID");
            Ok(())
        }
        Command::Update {
            target,
            name,
            description,
        } => {
            let body = name_and_description(name, description);
            let message = format!("Updated project {}.", target.uuid);
            send(
                &target,
                ui,
                json,
                (Method::PATCH, String::new(), Some(body)),
                &message,
            )?;
            Ok(())
        }
        Command::Delete { target, yes } => {
            let question = format!("Delete project {}? It must be empty.", target.uuid);
            resource::confirm(ui, yes, "project delete", &question)?;
            send(
                &target,
                ui,
                json,
                (Method::DELETE, String::new(), None),
                &format!("Deleted project {}.", target.uuid),
            )?;
            Ok(())
        }
        Command::Environments(command) => environments(command, ui, json),
        Command::UpdateEnvironment {
            target,
            environment,
            name,
            description,
        } => environments(
            Environments::Update {
                target,
                environment,
                name,
                description,
            },
            ui,
            json,
        ),
    }
}

fn environments(command: Environments, ui: Ui, json: bool) -> Result<()> {
    let env = |name: &str| resource::segment(name);
    match command {
        Environments::List(target) => {
            let (client, label) = crate::client(&target.api)?;
            let path = format!("/projects/{}/environments", target.uuid);
            resource::list(
                client,
                &label,
                ui,
                json,
                &Noun("environment", "environments"),
                &path,
                ENVIRONMENTS,
            )
        }
        Environments::Get {
            target,
            environment,
        } => {
            let (client, label) = crate::client(&target.api)?;
            let path = format!("/projects/{}/{}", target.uuid, env(&environment)?);
            resource::show(
                client,
                &label,
                ui,
                json,
                &Noun("environment", "environments"),
                &path,
                ENVIRONMENT_FIELDS,
            )
        }
        Environments::Create { target, name } => {
            let body = name_and_description(Some(name.clone()), None);
            let message = format!("Created environment {name}.");
            let answer = send(
                &target,
                ui,
                json,
                (Method::POST, "/environments".to_owned(), Some(body)),
                &message,
            )?;
            // Coolify can change the name (`a/b` becomes `a-b`), so the
            // UUID is the sure way to name the new environment.
            resource::print_uuid(ui, json, &answer["uuid"], "Its UUID");
            Ok(())
        }
        Environments::Update {
            target,
            environment,
            name,
            description,
        } => {
            let body = name_and_description(name, description);
            let suffix = format!("/environments/{}", env(&environment)?);
            send(
                &target,
                ui,
                json,
                (Method::PATCH, suffix, Some(body)),
                &format!("Updated environment {environment}."),
            )?;
            Ok(())
        }
        Environments::Delete {
            target,
            environment,
            yes,
        } => {
            let question = format!("Delete environment {environment}? It must be empty.");
            resource::confirm(ui, yes, "project environments delete", &question)?;
            let suffix = format!("/environments/{}", env(&environment)?);
            send(
                &target,
                ui,
                json,
                (Method::DELETE, suffix, None),
                &format!("Deleted environment {environment}."),
            )?;
            Ok(())
        }
    }
}

/// A project from `GET /projects` (API schema `Project`).
#[derive(Deserialize, Serialize)]
pub struct Project {
    pub uuid: String,
    pub name: String,
    /// The schema says string, but Coolify returns null for an empty description.
    pub description: Option<String>,
    /// Other API fields, kept for JSON output.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Lists the projects of the instance that `label` names.
pub fn list(client: Client, label: &str, ui: Ui, json: bool) -> Result<()> {
    let projects: Vec<Project> = ui
        .check(&format!("Looking up projects on {label}…"), move || {
            client.get("/projects")
        })?;
    if json {
        outln!(
            "{}",
            serde_json::to_string(&projects).expect("projects serialize to JSON")
        );
        return Ok(());
    }
    if ui.rich() {
        match projects.len() {
            0 => {
                ui.say(Face::Idle, &format!("No projects on {label} yet."));
                return Ok(());
            }
            1 => ui.say(Face::Happy, &format!("1 project on {label}.")),
            n => ui.say(Face::Happy, &format!("{n} projects on {label}.")),
        }
    }
    let rows: Vec<_> = projects
        .iter()
        .map(|p| {
            let safe = crate::resource::safe;
            let (uuid, name) = (safe(&p.uuid), safe(&p.name));
            let description = safe(p.description.as_deref().unwrap_or(""));
            if ui.rich() {
                vec![name, paint(&uuid, Tone::Dim), description]
            } else {
                vec![uuid, name, description]
            }
        })
        .collect();
    let header: &[&str] = if ui.rich() {
        &["NAME", "UUID", "DESCRIPTION"]
    } else {
        &["UUID", "NAME", "DESCRIPTION"]
    };
    ui.table(header, &rows);
    Ok(())
}
#[cfg(test)]
mod tests {
    use serde_json::Value;

    /// The fields that `Project` reads must exist in the pinned API schema.
    #[test]
    fn project_matches_openapi() {
        let spec: Value = serde_json::from_str(
            &std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/openapi/coolify.json"))
                .unwrap(),
        )
        .unwrap();
        let ok = &spec["paths"]["/projects"]["get"]["responses"]["200"]["content"]["application/json"]
            ["schema"];
        assert_eq!(ok["type"], "array");
        assert_eq!(ok["items"]["$ref"], "#/components/schemas/Project");
        let fields = &spec["components"]["schemas"]["Project"]["properties"];
        for name in ["uuid", "name", "description"] {
            assert_eq!(fields[name]["type"], "string", "{name}");
        }
    }
}

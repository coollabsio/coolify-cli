use crate::{
    ApiArgs,
    error::Result,
    resource::{self, Column, Noun, Target, col, put},
    ui::Ui,
};
use clap::Subcommand;
use serde_json::{Map, Value};
use ureq::http::Method;

const NOUN: Noun = Noun("project", "projects");
const OWNER: resource::Owner = resource::Owner {
    path: "projects",
    command: "project",
};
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
        /// The name of the project.
        #[arg(long)]
        name: String,
        /// The description.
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
        /// The new name.
        #[arg(long)]
        name: Option<String>,
        /// The new description.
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
        /// The new name of the environment.
        #[arg(long)]
        name: Option<String>,
        /// The new description.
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
        /// The name of the environment, for example staging.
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
        /// The new name of the environment.
        #[arg(long)]
        name: Option<String>,
        /// The new description.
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
    target: &mut Target,
    ui: Ui,
    request: (Method, String, Option<Map<String, Value>>),
    message: &str,
) -> Result<Value> {
    let (method, suffix, body) = request;
    let (client, label) = target.connect(&OWNER)?;
    let path = format!("/projects/{}{suffix}", target.uuid);
    let request = (method, path, body.map(Value::Object));
    resource::change(client, &label, ui, request, message)
}

fn name_and_description(name: Option<String>, description: Option<String>) -> Map<String, Value> {
    let mut body = Map::new();
    put(&mut body, "name", name);
    put(&mut body, "description", description);
    body
}

pub fn run(command: Command, ui: Ui) -> Result<()> {
    match command {
        Command::List(api) => {
            let (client, label) = crate::client(&api)?;
            resource::list(client, &label, ui, &NOUN, "/projects", COLUMNS)
        }
        Command::Get(mut target) => {
            let (client, label) = target.connect(&OWNER)?;
            let path = format!("/projects/{}", target.uuid);
            resource::show(client, &label, ui, &NOUN, &path, FIELDS)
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
                request,
                &format!("Created project {name}."),
            )?;
            crate::app::print_uuid(ui, &answer["uuid"], "Its UUID");
            Ok(())
        }
        Command::Update {
            mut target,
            name,
            description,
        } => {
            let body = name_and_description(name, description);
            let message = format!("Updated project {}.", target.uuid);
            send(
                &mut target,
                ui,
                (Method::PATCH, String::new(), Some(body)),
                &message,
            )?;
            Ok(())
        }
        Command::Delete { mut target, yes } => {
            let question = format!("Delete project {}? It must be empty.", target.uuid);
            resource::confirm(ui, yes, "project delete", &question)?;
            let message = format!("Deleted project {}.", target.uuid);
            send(
                &mut target,
                ui,
                (Method::DELETE, String::new(), None),
                &message,
            )?;
            Ok(())
        }
        Command::Environments(command) => environments(command, ui),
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
        ),
    }
}

fn environments(command: Environments, ui: Ui) -> Result<()> {
    let env = |name: &str| resource::segment(name);
    match command {
        Environments::List(mut target) => {
            let (client, label) = target.connect(&OWNER)?;
            let path = format!("/projects/{}/environments", target.uuid);
            resource::list(
                client,
                &label,
                ui,
                &Noun("environment", "environments"),
                &path,
                ENVIRONMENTS,
            )
        }
        Environments::Get {
            mut target,
            environment,
        } => {
            let (client, label) = target.connect(&OWNER)?;
            let path = format!("/projects/{}/{}", target.uuid, env(&environment)?);
            resource::show(
                client,
                &label,
                ui,
                &Noun("environment", "environments"),
                &path,
                ENVIRONMENT_FIELDS,
            )
        }
        Environments::Create { mut target, name } => {
            let body = name_and_description(Some(name.clone()), None);
            let message = format!("Created environment {name}.");
            let answer = send(
                &mut target,
                ui,
                (Method::POST, "/environments".to_owned(), Some(body)),
                &message,
            )?;
            // Coolify can change the name (`a/b` becomes `a-b`), so the
            // UUID is the sure way to name the new environment.
            resource::print_uuid(ui, &answer["uuid"], "Its UUID");
            Ok(())
        }
        Environments::Update {
            mut target,
            environment,
            name,
            description,
        } => {
            let body = name_and_description(name, description);
            let suffix = format!("/environments/{}", env(&environment)?);
            let message = format!("Updated environment {environment}.");
            send(
                &mut target,
                ui,
                (Method::PATCH, suffix, Some(body)),
                &message,
            )?;
            Ok(())
        }
        Environments::Delete {
            mut target,
            environment,
            yes,
        } => {
            let question = format!("Delete environment {environment}? It must be empty.");
            resource::confirm(ui, yes, "project environments delete", &question)?;
            let suffix = format!("/environments/{}", env(&environment)?);
            let message = format!("Deleted environment {environment}.");
            send(&mut target, ui, (Method::DELETE, suffix, None), &message)?;
            Ok(())
        }
    }
}

/// The columns of `project list`.
const COLUMNS: &[Column] = &[
    col("UUID", "uuid"),
    col("NAME", "name"),
    col("DESCRIPTION", "description"),
];

#[cfg(test)]
mod tests {
    use serde_json::Value;

    /// The columns of `project list` must exist in the pinned API schema.
    #[test]
    fn project_matches_openapi() {
        let spec: Value = crate::openapi();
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

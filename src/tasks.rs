//! Scheduled tasks of an application or service: `coolify app task`, and
//! later `service task`.

use crate::{
    error::Result,
    resource::{self, Column, Noun, Owner, Target, col, put},
    ui::Ui,
};
use clap::{Args, Subcommand};
use serde_json::{Map, Value};
use ureq::http::Method;

const NOUN: Noun = Noun("task", "tasks");

const COLUMNS: &[Column] = &[
    col("UUID", "uuid"),
    col("NAME", "name"),
    col("FREQUENCY", "frequency"),
    col("ENABLED", "enabled"),
    col("CONTAINER", "container"),
    col("COMMAND", "command"),
];

const EXECUTIONS: &[Column] = &[
    col("UUID", "uuid"),
    col("STATUS", "status"),
    col("STARTED", "started_at"),
    col("FINISHED", "finished_at"),
    col("DURATION", "duration"),
    col("MESSAGE", "message"),
];

#[derive(Subcommand)]
pub enum Task {
    /// List the scheduled tasks.
    List(Target),
    /// Add a scheduled task.
    Create {
        #[command(flatten)]
        target: Target,
        #[arg(long)]
        name: String,
        /// The command to run.
        #[arg(long)]
        command: String,
        /// When to run it: a cron expression or a word such as daily.
        #[arg(long)]
        frequency: String,
        #[command(flatten)]
        options: Options,
    },
    /// Change a scheduled task. Only the given values change.
    Update {
        #[command(flatten)]
        target: Target,
        #[arg(value_parser = resource::uuid)]
        task: String,
        #[arg(long)]
        name: Option<String>,
        /// The command to run.
        #[arg(long)]
        command: Option<String>,
        /// When to run it: a cron expression or a word such as daily.
        #[arg(long)]
        frequency: Option<String>,
        #[command(flatten)]
        options: Options,
    },
    /// Delete a scheduled task. It asks first; --yes skips the question.
    Delete {
        #[command(flatten)]
        target: Target,
        #[arg(value_parser = resource::uuid)]
        task: String,
        /// Don't ask. Needed without a terminal.
        #[arg(long, short, alias = "force", short_alias = 'f')]
        yes: bool,
    },
    /// List the past runs of a scheduled task.
    Executions {
        #[command(flatten)]
        target: Target,
        #[arg(value_parser = resource::uuid)]
        task: String,
    },
    /// Run a scheduled task now.
    #[command(alias = "execute-task")]
    Execute {
        #[command(flatten)]
        target: Target,
        #[arg(value_parser = resource::uuid)]
        task: String,
    },
}

/// The options of a task; one that isn't given keeps its value.
#[derive(Args)]
pub struct Options {
    /// The container to run the command in.
    #[arg(long)]
    container: Option<String>,
    /// The timeout in seconds.
    #[arg(long)]
    timeout: Option<u32>,
    /// Run the task on its schedule.
    #[arg(long, num_args = 0..=1, default_missing_value = "true", require_equals = true, value_name = "BOOL")]
    enabled: Option<bool>,
    /// Run the command in a shell.
    #[arg(long, num_args = 0..=1, default_missing_value = "true", require_equals = true, value_name = "BOOL")]
    use_shell: Option<bool>,
}

impl Options {
    fn put(&self, body: &mut Map<String, Value>) {
        put(body, "container", self.container.as_ref());
        put(body, "timeout", self.timeout);
        put(body, "enabled", self.enabled);
        put(body, "use_shell", self.use_shell);
    }
}

/// Sends a change to the scheduled tasks of a resource and reports it.
fn change(
    owner: &Owner,
    target: &Target,
    (ui, json): (Ui, bool),
    request: (Method, String, Option<Map<String, Value>>),
    message: &str,
) -> Result<Value> {
    let (method, suffix, body) = request;
    let (client, label) = crate::client(&target.api)?;
    let path = format!("{}/scheduled-tasks{suffix}", owner.base(&target.uuid));
    let request = (method, path, body.map(Value::Object));
    resource::change(client, &label, ui, json, request, message)
}

pub fn run(owner: &Owner, command: Task, ui: Ui, json: bool) -> Result<()> {
    let send = |target: &Target, request, message: &str| {
        change(owner, target, (ui, json), request, message)
    };
    match command {
        Task::List(target) => {
            let (client, label) = crate::client(&target.api)?;
            let path = format!("{}/scheduled-tasks", owner.base(&target.uuid));
            resource::list(client, &label, ui, json, &NOUN, &path, COLUMNS)
        }
        Task::Create {
            target,
            name,
            command,
            frequency,
            options,
        } => {
            let mut body = Map::new();
            put(&mut body, "name", Some(&name));
            put(&mut body, "command", Some(&command));
            put(&mut body, "frequency", Some(&frequency));
            options.put(&mut body);
            let request = (Method::POST, String::new(), Some(body));
            let answer = send(&target, request, &format!("Added task {name}."))?;
            resource::print_uuid(ui, json, &answer["uuid"], "Its UUID");
            Ok(())
        }
        Task::Update {
            target,
            task,
            name,
            command,
            frequency,
            options,
        } => {
            let mut body = Map::new();
            put(&mut body, "name", name);
            put(&mut body, "command", command);
            put(&mut body, "frequency", frequency);
            options.put(&mut body);
            if body.is_empty() {
                crate::needs(
                    &format!("{} task update", owner.command),
                    "a value to change",
                );
            }
            send(
                &target,
                (Method::PATCH, format!("/{task}"), Some(body)),
                &format!("Updated task {task}."),
            )
            .map(drop)
        }
        Task::Delete { target, task, yes } => {
            let question = format!("Delete task {task}?");
            resource::confirm(
                ui,
                yes,
                &format!("{} task delete", owner.command),
                &question,
            )?;
            send(
                &target,
                (Method::DELETE, format!("/{task}"), None),
                &format!("Deleted task {task}."),
            )
            .map(drop)
        }
        Task::Executions { target, task } => {
            let (client, label) = crate::client(&target.api)?;
            let path = format!(
                "{}/scheduled-tasks/{task}/executions",
                owner.base(&target.uuid)
            );
            resource::list(
                client,
                &label,
                ui,
                json,
                &Noun("run", "runs"),
                &path,
                EXECUTIONS,
            )
        }
        Task::Execute { target, task } => send(
            &target,
            (Method::POST, format!("/{task}/execute"), None),
            &format!("Started task {task}."),
        )
        .map(drop),
    }
}

#[cfg(test)]
mod tests {
    use super::{COLUMNS, EXECUTIONS};
    use serde_json::Value;

    #[test]
    fn columns_match_openapi() {
        let spec: Value = serde_json::from_str(
            &std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/openapi/coolify.json"))
                .unwrap(),
        )
        .unwrap();
        let item = |path: &str| {
            let schema = &spec["paths"][path]["get"]["responses"]["200"]["content"]["application/json"]
                ["schema"]["items"];
            match schema["$ref"].as_str() {
                Some(r) => spec["components"]["schemas"]
                    [r.trim_start_matches("#/components/schemas/")]
                .clone(),
                None => schema.clone(),
            }
        };
        let tasks = item("/applications/{uuid}/scheduled-tasks");
        for c in COLUMNS {
            assert!(
                !tasks["properties"][c.key].is_null(),
                "task has no {}",
                c.key
            );
        }
        let runs = item("/applications/{uuid}/scheduled-tasks/{task_uuid}/executions");
        for c in EXECUTIONS {
            assert!(
                !runs["properties"][c.key].is_null(),
                "execution has no {}",
                c.key
            );
        }
    }
}

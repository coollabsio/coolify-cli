//! `coolify shared-env`: variables that every resource of a team, project,
//! environment, or server can use, as `{{team.KEY}}` and so on.

use crate::{
    ApiArgs,
    error::{Error, Result},
    resource::{self, Column, Noun, col, put},
    ui::Ui,
};
use clap::{Args, Subcommand};
use serde_json::{Map, Value};
use ureq::http::Method;

/// The columns of `list`; `--format json` has all fields.
const COLUMNS: &[Column] = &[
    col("ID", "id"),
    col("KEY", "key"),
    col("VALUE", "value"),
    col("COMMENT", "comment"),
];

/// The values of a shared variable; one that isn't given keeps its value.
#[derive(Args)]
pub struct Fields {
    /// The name of the variable, for example `API_KEY`.
    #[arg(long)]
    key: Option<String>,
    /// The value, or `-` to read it from stdin.
    #[arg(long)]
    value: Option<String>,
    /// A comment.
    #[arg(long)]
    comment: Option<String>,
    /// Use the value as it is, without resolving variables in it.
    #[arg(long, num_args = 0..=1, default_missing_value = "true", require_equals = true, value_name = "BOOL")]
    literal: Option<bool>,
    /// The value has more than one line.
    #[arg(long, num_args = 0..=1, default_missing_value = "true", require_equals = true, value_name = "BOOL")]
    multiline: Option<bool>,
    /// Show the value only once, after it is saved.
    #[arg(long, num_args = 0..=1, default_missing_value = "true", require_equals = true, value_name = "BOOL")]
    shown_once: Option<bool>,
}

impl Fields {
    fn body(&self) -> Result<Map<String, Value>> {
        let mut body = Map::new();
        put(&mut body, "key", self.key.as_ref());
        if let Some(value) = &self.value {
            put(&mut body, "value", Some(resource::value_or_stdin(value)?));
        }
        put(&mut body, "comment", self.comment.as_ref());
        put(&mut body, "is_literal", self.literal);
        put(&mut body, "is_multiline", self.multiline);
        put(&mut body, "is_shown_once", self.shown_once);
        Ok(body)
    }
}

/// What to do in a scope.
enum Action {
    List,
    Create(Fields),
    Update(u64, Fields),
    Delete(u64, bool),
}

/// One enum per scope: the same commands, with the scope's arguments
/// first (`project list PROJECT`, `project update PROJECT ID`).
macro_rules! scope {
    ($name:ident, $($owner:ident: $help:literal),*) => {
        #[derive(Subcommand)]
        pub enum $name {
            /// List the shared variables.
            List {
                $(#[doc = $help] $owner: String,)*
                #[command(flatten)]
                api: ApiArgs,
            },
            /// Add a shared variable.
            Create {
                $(#[doc = $help] $owner: String,)*
                #[command(flatten)]
                fields: Fields,
                #[command(flatten)]
                api: ApiArgs,
            },
            /// Change a shared variable, by its ID. Only the given values
            /// change.
            Update {
                $(#[doc = $help] $owner: String,)*
                /// The ID of the variable, from `list`.
                id: u64,
                #[command(flatten)]
                fields: Fields,
                #[command(flatten)]
                api: ApiArgs,
            },
            /// Delete a shared variable, by its ID. It asks first; --yes skips
            /// the question.
            Delete {
                $(#[doc = $help] $owner: String,)*
                /// The ID of the variable, from `list`.
                id: u64,
                /// Don't ask. Needed without a terminal.
                #[arg(long, short, alias = "force", short_alias = 'f')]
                yes: bool,
                #[command(flatten)]
                api: ApiArgs,
            },
        }

        impl $name {
            /// The scope's arguments, the action, and where to find Coolify.
            fn split(self) -> (Vec<String>, Action, ApiArgs) {
                match self {
                    Self::List { $($owner,)* api } => (vec![$($owner),*], Action::List, api),
                    Self::Create { $($owner,)* fields, api } => (vec![$($owner),*], Action::Create(fields), api),
                    Self::Update { $($owner,)* id, fields, api } => (vec![$($owner),*], Action::Update(id, fields), api),
                    Self::Delete { $($owner,)* id, yes, api } => (vec![$($owner),*], Action::Delete(id, yes), api),
                }
            }
        }
    };
}

scope!(Team,);
scope!(Project, project: "The project's UUID.");
scope!(Environment, project: "The project's UUID.", environment: "The environment, by name or UUID.");
scope!(Server, server: "The server's UUID.");

#[derive(Subcommand)]
pub enum SharedEnv {
    /// Variables of the whole team.
    #[command(subcommand)]
    Team(Team),
    /// Variables of a project.
    #[command(subcommand)]
    Project(Project),
    /// Variables of an environment of a project.
    #[command(subcommand)]
    Environment(Environment),
    /// Variables of a server.
    #[command(subcommand)]
    Server(Server),
}

pub fn run(command: SharedEnv, ui: Ui) -> Result<()> {
    let check =
        |owners: &[String], index: usize| resource::uuid(&owners[index]).map_err(Error::config);
    let (base, scope, (_, action, api)) = match command {
        SharedEnv::Team(c) => (String::new(), "team", c.split()),
        SharedEnv::Project(c) => {
            let split = c.split();
            (
                format!("/projects/{}", check(&split.0, 0)?),
                "project",
                split,
            )
        }
        SharedEnv::Environment(c) => {
            let split = c.split();
            let base = format!(
                "/projects/{}/environments/{}",
                check(&split.0, 0)?,
                resource::segment(&split.0[1])?
            );
            (base, "environment", split)
        }
        SharedEnv::Server(c) => {
            let split = c.split();
            (format!("/servers/{}", check(&split.0, 0)?), "server", split)
        }
    };
    let path = if base.is_empty() {
        "/team/envs".to_owned()
    } else {
        format!("{base}/envs")
    };
    act(&path, scope, action, &api, ui)
}

fn act(path: &str, scope: &str, action: Action, api: &ApiArgs, ui: Ui) -> Result<()> {
    let (client, label) = crate::client(api)?;
    match action {
        Action::List => {
            let mut value = resource::fetch(
                client,
                ui,
                &format!("Looking up shared variables on {label}…"),
                path.to_owned(),
            )?;
            resource::hide_variables(ui, &mut value);
            if ui.json() {
                outln!("{value}");
                return Ok(());
            }
            let items = value
                .as_array()
                .ok_or_else(|| crate::resource::unreadable(&label))?;
            resource::table(
                ui,
                &label,
                &Noun("shared variable", "shared variables"),
                items,
                COLUMNS,
            );
            Ok(())
        }
        Action::Create(fields) => {
            let body = fields.body()?;
            if !body.contains_key("key") {
                crate::needs(&format!("shared-env {scope} create"), "--key");
            }
            let key = body["key"].as_str().unwrap_or_default().to_owned();
            let request = (Method::POST, path.to_owned(), Some(Value::Object(body)));
            changed(client, &label, ui, request, &format!("Added {key}."))
        }
        Action::Update(id, fields) => {
            let body = fields.body()?;
            if body.is_empty() {
                crate::needs(&format!("shared-env {scope} update"), "a value to change");
            }
            let request = (
                Method::PATCH,
                format!("{path}/{id}"),
                Some(Value::Object(body)),
            );
            changed(
                client,
                &label,
                ui,
                request,
                &format!("Updated shared variable {id}."),
            )
        }
        Action::Delete(id, yes) => {
            let command = format!("shared-env {scope} delete");
            resource::confirm(ui, yes, &command, &format!("Delete shared variable {id}?"))?;
            let request = (Method::DELETE, format!("{path}/{id}"), None);
            resource::change(
                client,
                &label,
                ui,
                request,
                &format!("Deleted shared variable {id}."),
            )?;
            Ok(())
        }
    }
}

/// Sends a change and reports the answer, with the variable's value hidden.
fn changed(
    client: crate::api::Client,
    label: &str,
    ui: Ui,
    request: (Method, String, Option<Value>),
    message: &str,
) -> Result<()> {
    let mut value = resource::send(client, label, ui, request)?;
    resource::hide_variables(ui, &mut value);
    resource::report(ui, &value, message);
    Ok(())
}

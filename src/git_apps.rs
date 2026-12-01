//! `coolify github`, `gitlab`, and `gitea`: the Git apps that Coolify
//! reads private repositories with. Also `coolify tag`, the team's tags.

use crate::{
    ApiArgs,
    api::Client,
    error::{Error, Result},
    resource::{self, Column, Noun, Target, col, put},
    ui::Ui,
};
use clap::{Args, Subcommand};
use serde_json::{Map, Value};
use ureq::http::Method;

const GITHUB: &[Column] = &[
    col("ID", "id"),
    col("UUID", "uuid"),
    col("NAME", "name"),
    col("ORGANIZATION", "organization"),
    col("APP ID", "app_id"),
    col("SYSTEM WIDE", "is_system_wide"),
];
const GITLAB: &[Column] = &[
    col("ID", "id"),
    col("UUID", "uuid"),
    col("NAME", "name"),
    col("GROUP", "group_name"),
    col("URL", "html_url"),
    col("SYSTEM WIDE", "is_system_wide"),
];
const GITEA: &[Column] = &[
    col("ID", "id"),
    col("UUID", "uuid"),
    col("NAME", "name"),
    col("ORGANIZATION", "organization"),
    col("URL", "html_url"),
    col("CONNECTED", "is_connected"),
];
const TAGS: &[Column] = &[col("UUID", "uuid"), col("NAME", "name")];

/// A Git app by ID or UUID, and where to find Coolify.
#[derive(Args)]
pub struct App {
    /// The app's ID or UUID.
    app: String,
    #[command(flatten)]
    api: ApiArgs,
}

/// Finds an app in the list at `path` by ID or UUID.
fn find(client: &Client, label: &str, ui: Ui, path: &str, app: &str) -> Result<Value> {
    let client = client.clone();
    let list_path = path.to_owned();
    let value: Value = ui.check(&format!("Looking up the app on {label}…"), move || {
        client.get(&list_path)
    })?;
    let mut found = value
        .as_array()
        .ok_or_else(|| Error::api(format!("{label} sent an answer this CLI can't read.")))?
        .iter()
        .find(|item| {
            item["uuid"] == app || item["id"].as_u64().is_some_and(|id| id.to_string() == app)
        })
        .cloned()
        .ok_or_else(|| Error::not_found(format!("There's no app {app} on {label}.")))?;
    if !ui.sensitive() {
        resource::redact(&mut found);
    }
    Ok(found)
}

fn id_of(app: &Value) -> Result<u64> {
    app["id"]
        .as_u64()
        .ok_or_else(|| Error::api("The app has no ID."))
}

/// Takes secrets from flags, or from stdin for `-` (one flag only).
fn secrets(body: &mut Map<String, Value>, pairs: [(&str, Option<&String>); 2]) -> Result<()> {
    if pairs
        .iter()
        .filter(|(_, v)| v.is_some_and(|v| v == "-"))
        .count()
        > 1
    {
        return Err(Error::config("Only one secret can come from stdin."));
    }
    for (key, value) in pairs {
        if let Some(value) = value {
            put(body, key, Some(resource::value_or_stdin(value)?));
        }
    }
    Ok(())
}

// GitHub -----------------------------------------------------------------

#[derive(Subcommand)]
pub enum Github {
    /// List GitHub Apps.
    List(ApiArgs),
    /// Show a GitHub App.
    Get(App),
    /// Add a GitHub App that you created on GitHub. Needs --name,
    /// --html-url, --app-id, --installation-id, --client-id,
    /// --client-secret, and --private-key-uuid.
    Create {
        #[command(flatten)]
        fields: Box<GithubFields>,
        #[command(flatten)]
        api: ApiArgs,
    },
    /// Change a GitHub App. Only the given values change.
    Update {
        #[command(flatten)]
        app: App,
        #[command(flatten)]
        fields: Box<GithubFields>,
    },
    /// Delete a GitHub App. It asks first; --yes skips the question.
    Delete {
        #[command(flatten)]
        app: App,
        /// Don't ask. Needed without a terminal.
        #[arg(long, short, alias = "force", short_alias = 'f')]
        yes: bool,
    },
    /// List the repositories that a GitHub App can read.
    Repos(App),
    /// List the branches of a repository.
    Branches {
        #[command(flatten)]
        app: App,
        /// The repository: owner/name.
        repository: String,
    },
}

/// The fields of a GitHub App; one that isn't given keeps its value.
#[derive(Args)]
pub struct GithubFields {
    #[arg(long)]
    name: Option<String>,
    /// The GitHub URL, for example `https://github.com`.
    #[arg(long)]
    html_url: Option<String>,
    /// The API URL, for example `https://api.github.com`.
    #[arg(long)]
    api_url: Option<String>,
    #[arg(long)]
    organization: Option<String>,
    #[arg(long)]
    app_id: Option<u64>,
    #[arg(long)]
    installation_id: Option<u64>,
    #[arg(long)]
    client_id: Option<String>,
    /// The client secret, or `-` to read it from stdin.
    #[arg(long)]
    client_secret: Option<String>,
    /// The webhook secret, or `-` to read it from stdin.
    #[arg(long)]
    webhook_secret: Option<String>,
    /// The private key of the app in Coolify.
    #[arg(long, value_parser = resource::uuid)]
    private_key_uuid: Option<String>,
    /// The SSH user for Git.
    #[arg(long)]
    custom_user: Option<String>,
    /// The SSH port for Git.
    #[arg(long)]
    custom_port: Option<u16>,
    /// Let every team use the app.
    #[arg(long, num_args = 0..=1, default_missing_value = "true", require_equals = true, value_name = "BOOL")]
    system_wide: Option<bool>,
}

impl GithubFields {
    fn put(&self, body: &mut Map<String, Value>) -> Result<()> {
        put(body, "name", self.name.as_ref());
        put(body, "html_url", self.html_url.as_ref());
        put(body, "api_url", self.api_url.as_ref());
        put(body, "organization", self.organization.as_ref());
        put(body, "app_id", self.app_id);
        put(body, "installation_id", self.installation_id);
        put(body, "client_id", self.client_id.as_ref());
        put(body, "private_key_uuid", self.private_key_uuid.as_ref());
        put(body, "custom_user", self.custom_user.as_ref());
        put(body, "custom_port", self.custom_port);
        put(body, "is_system_wide", self.system_wide);
        secrets(
            body,
            [
                ("client_secret", self.client_secret.as_ref()),
                ("webhook_secret", self.webhook_secret.as_ref()),
            ],
        )
    }
}

fn github_create(fields: &GithubFields, api: &ApiArgs, ui: Ui, json: bool) -> Result<()> {
    let base = "/github-apps";
    let mut body = Map::new();
    fields.put(&mut body)?;
    let missing: Vec<&str> = [
        "name",
        "html_url",
        "app_id",
        "installation_id",
        "client_id",
        "client_secret",
        "webhook_secret",
        "private_key_uuid",
    ]
    .into_iter()
    .filter(|key| !body.contains_key(*key))
    .collect();
    if !missing.is_empty() {
        let flags: Vec<String> = missing
            .iter()
            .map(|k| format!("--{}", k.replace('_', "-")))
            .collect();
        crate::needs("github create", &flags.join(", "));
    }
    let (client, label) = crate::client(api)?;
    let request = (Method::POST, base.to_owned(), Some(Value::Object(body)));
    let answer = resource::change(client, &label, ui, json, request, "Added the GitHub App.")?;
    crate::app::print_uuid(ui, json, &answer["uuid"], "Its UUID");
    Ok(())
}

fn github_repos(app: &App, ui: Ui, json: bool) -> Result<()> {
    let base = "/github-apps";
    let (client, label) = crate::client(&app.api)?;
    let id = id_of(&find(&client, &label, ui, base, &app.app)?)?;
    let value = resource::fetch(
        client,
        ui,
        &format!("Looking up repositories on {label}…"),
        format!("{base}/{id}/repositories"),
    )?;
    // GitHub sends about 80 fields for each repository.
    let columns = &[
        col("NAME", "full_name"),
        col("PRIVATE", "private"),
        col("DEFAULT BRANCH", "default_branch"),
    ];
    if json {
        outln!("{value}");
        return Ok(());
    }
    let items = value["repositories"]
        .as_array()
        .ok_or_else(|| Error::api(format!("{label} sent an answer this CLI can't read.")))?;
    resource::table(
        ui,
        &label,
        &Noun("repository", "repositories"),
        items,
        columns,
    );
    Ok(())
}

fn github_branches(app: &App, repository: &str, ui: Ui, json: bool) -> Result<()> {
    let base = "/github-apps";
    let Some((owner, repo)) = repository.split_once('/') else {
        return Err(Error::config("Give the repository as owner/name."));
    };
    let (client, label) = crate::client(&app.api)?;
    let id = id_of(&find(&client, &label, ui, base, &app.app)?)?;
    let path = format!(
        "{base}/{id}/repositories/{}/{}/branches",
        resource::segment(owner)?,
        resource::segment(repo)?
    );
    let value = resource::fetch(
        client,
        ui,
        &format!("Looking up branches on {label}…"),
        path,
    )?;
    print_list(
        &value,
        "branches",
        ui,
        &label,
        json,
        &Noun("branch", "branches"),
    )
}

pub fn github(command: Github, ui: Ui, json: bool) -> Result<()> {
    let base = "/github-apps";
    match command {
        Github::List(api) => {
            let (client, label) = crate::client(&api)?;
            resource::list(
                client,
                &label,
                ui,
                json,
                &Noun("GitHub App", "GitHub Apps"),
                base,
                GITHUB,
            )
        }
        Github::Get(app) => show(&app, base, GITHUB, ui, json),
        Github::Create { fields, api } => github_create(&fields, &api, ui, json),
        Github::Update { app, fields } => {
            let mut body = Map::new();
            fields.put(&mut body)?;
            change(
                &app,
                base,
                Method::PATCH,
                Some(body),
                "Updated GitHub App",
                ui,
                json,
            )
        }
        Github::Delete { app, yes } => {
            resource::confirm(
                ui,
                yes,
                "github delete",
                &format!("Delete GitHub App {}?", app.app),
            )?;
            change(
                &app,
                base,
                Method::DELETE,
                None,
                "Deleted GitHub App",
                ui,
                json,
            )
        }
        Github::Repos(app) => github_repos(&app, ui, json),
        Github::Branches { app, repository } => github_branches(&app, &repository, ui, json),
    }
}

/// Prints `value[key]`, a list from GitHub, as a table with columns from
/// the data.
fn print_list(
    value: &Value,
    key: &str,
    ui: Ui,
    label: &str,
    json: bool,
    noun: &Noun,
) -> Result<()> {
    if json {
        outln!("{value}");
        return Ok(());
    }
    let items = value[key]
        .as_array()
        .ok_or_else(|| Error::api(format!("{label} sent an answer this CLI can't read.")))?;
    resource::auto_table(ui, label, noun, items);
    Ok(())
}

fn show(app: &App, base: &str, fields: &[Column], ui: Ui, json: bool) -> Result<()> {
    let (client, label) = crate::client(&app.api)?;
    let found = find(&client, &label, ui, base, &app.app)?;
    if json {
        outln!("{found}");
        return Ok(());
    }
    let rows: Vec<Vec<String>> = fields
        .iter()
        .map(|c| {
            vec![
                c.header.to_owned(),
                found[c.key].as_str().map_or_else(
                    || found[c.key].to_string().replace("null", ""),
                    crate::resource::safe,
                ),
            ]
        })
        .collect();
    ui.table(&["FIELD", "VALUE"], &rows);
    Ok(())
}

/// Finds the app's ID, then sends `method` to `{base}/{id}`.
fn change(
    app: &App,
    base: &str,
    method: Method,
    body: Option<Map<String, Value>>,
    verb: &str,
    ui: Ui,
    json: bool,
) -> Result<()> {
    if body.as_ref().is_some_and(Map::is_empty) {
        // `/github-apps` is `coolify github`.
        let group = base.trim_start_matches('/').trim_end_matches("-apps");
        crate::needs(&format!("{group} update"), "a value to change");
    }
    let (client, label) = crate::client(&app.api)?;
    let id = id_of(&find(&client, &label, ui, base, &app.app)?)?;
    let request = (method, format!("{base}/{id}"), body.map(Value::Object));
    resource::change(
        client,
        &label,
        ui,
        json,
        request,
        &format!("{verb} {}.", app.app),
    )?;
    Ok(())
}

// GitLab -----------------------------------------------------------------

#[derive(Subcommand)]
pub enum Gitlab {
    /// List GitLab apps.
    List(ApiArgs),
    /// Show a GitLab app.
    Get(App),
    /// Add a GitLab app.
    Create {
        #[arg(long)]
        name: String,
        /// The GitLab URL, for example `https://gitlab.com`.
        #[arg(long)]
        html_url: String,
        #[command(flatten)]
        fields: Box<GitlabFields>,
        #[command(flatten)]
        api: ApiArgs,
    },
    /// Change a GitLab app. Only the given values change.
    Update {
        #[command(flatten)]
        app: App,
        #[arg(long)]
        name: Option<String>,
        #[arg(long)]
        html_url: Option<String>,
        #[command(flatten)]
        fields: Box<GitlabFields>,
    },
    /// Delete a GitLab app. It asks first; --yes skips the question.
    Delete {
        #[command(flatten)]
        app: App,
        /// Don't ask. Needed without a terminal.
        #[arg(long, short, alias = "force", short_alias = 'f')]
        yes: bool,
    },
}

#[derive(Args)]
pub struct GitlabFields {
    /// The API URL.
    #[arg(long)]
    api_url: Option<String>,
    /// The SSH user for Git.
    #[arg(long)]
    custom_user: Option<String>,
    /// The SSH port for Git.
    #[arg(long)]
    custom_port: Option<u16>,
    /// The GitLab group.
    #[arg(long)]
    group_name: Option<String>,
    #[arg(long)]
    client_id: Option<String>,
    /// The client secret, or `-` to read it from stdin.
    #[arg(long)]
    client_secret: Option<String>,
    /// The webhook token, or `-` to read it from stdin.
    #[arg(long)]
    webhook_token: Option<String>,
    /// The OAuth redirect URI.
    #[arg(long)]
    redirect_uri: Option<String>,
    /// Let every team use the app.
    #[arg(long, num_args = 0..=1, default_missing_value = "true", require_equals = true, value_name = "BOOL")]
    system_wide: Option<bool>,
}

impl GitlabFields {
    fn put(&self, body: &mut Map<String, Value>) -> Result<()> {
        put(body, "api_url", self.api_url.as_ref());
        put(body, "custom_user", self.custom_user.as_ref());
        put(body, "custom_port", self.custom_port);
        put(body, "group_name", self.group_name.as_ref());
        put(body, "client_id", self.client_id.as_ref());
        put(body, "redirect_uri", self.redirect_uri.as_ref());
        put(body, "is_system_wide", self.system_wide);
        secrets(
            body,
            [
                ("client_secret", self.client_secret.as_ref()),
                ("webhook_token", self.webhook_token.as_ref()),
            ],
        )
    }
}

pub fn gitlab(command: Gitlab, ui: Ui, json: bool) -> Result<()> {
    let base = "/gitlab-apps";
    match command {
        Gitlab::List(api) => {
            let (client, label) = crate::client(&api)?;
            resource::list(
                client,
                &label,
                ui,
                json,
                &Noun("GitLab app", "GitLab apps"),
                base,
                GITLAB,
            )
        }
        Gitlab::Get(app) => show(&app, base, GITLAB, ui, json),
        Gitlab::Create {
            name,
            html_url,
            fields,
            api,
        } => {
            let mut body = Map::new();
            put(&mut body, "name", Some(&name));
            put(&mut body, "html_url", Some(&html_url));
            fields.put(&mut body)?;
            let (client, label) = crate::client(&api)?;
            let request = (Method::POST, base.to_owned(), Some(Value::Object(body)));
            let answer = resource::change(
                client,
                &label,
                ui,
                json,
                request,
                &format!("Added GitLab app {name}."),
            )?;
            crate::app::print_uuid(ui, json, &answer["uuid"], "Its UUID");
            Ok(())
        }
        Gitlab::Update {
            app,
            name,
            html_url,
            fields,
        } => {
            let mut body = Map::new();
            put(&mut body, "name", name);
            put(&mut body, "html_url", html_url);
            fields.put(&mut body)?;
            change(
                &app,
                base,
                Method::PATCH,
                Some(body),
                "Updated GitLab app",
                ui,
                json,
            )
        }
        Gitlab::Delete { app, yes } => {
            resource::confirm(
                ui,
                yes,
                "gitlab delete",
                &format!("Delete GitLab app {}?", app.app),
            )?;
            change(
                &app,
                base,
                Method::DELETE,
                None,
                "Deleted GitLab app",
                ui,
                json,
            )
        }
    }
}

#[derive(Subcommand)]
pub enum Gitea {
    /// List Gitea apps.
    List(ApiArgs),
}

pub fn gitea(command: Gitea, ui: Ui, json: bool) -> Result<()> {
    let Gitea::List(api) = command;
    let (client, label) = crate::client(&api)?;
    resource::list(
        client,
        &label,
        ui,
        json,
        &Noun("Gitea app", "Gitea apps"),
        "/gitea-apps",
        GITEA,
    )
}

// Tags -------------------------------------------------------------------

#[derive(Subcommand)]
pub enum Tag {
    /// List the team's tags.
    List(ApiArgs),
    /// Create a tag.
    Create {
        #[arg(long)]
        name: String,
        #[command(flatten)]
        api: ApiArgs,
    },
    /// Rename a tag.
    Update {
        #[command(flatten)]
        target: Target,
        #[arg(long)]
        name: String,
    },
    /// Delete a tag. Resources keep running. It asks first; --yes skips the
    /// question.
    Delete {
        #[command(flatten)]
        target: Target,
        /// Don't ask. Needed without a terminal.
        #[arg(long, short, alias = "force", short_alias = 'f')]
        yes: bool,
    },
}

pub fn tag(command: Tag, ui: Ui, json: bool) -> Result<()> {
    let name_body = |name: &str| {
        let mut body = Map::new();
        put(&mut body, "name", Some(name));
        Some(Value::Object(body))
    };
    match command {
        Tag::List(api) => {
            let (client, label) = crate::client(&api)?;
            resource::list(
                client,
                &label,
                ui,
                json,
                &Noun("tag", "tags"),
                "/tags",
                TAGS,
            )
        }
        Tag::Create { name, api } => {
            let (client, label) = crate::client(&api)?;
            let answer = resource::change(
                client,
                &label,
                ui,
                json,
                (Method::POST, "/tags".into(), name_body(&name)),
                &format!("Created tag {name}."),
            )?;
            crate::app::print_uuid(ui, json, &answer["uuid"], "Its UUID");
            Ok(())
        }
        Tag::Update { target, name } => {
            let (client, label) = crate::client(&target.api)?;
            let request = (
                Method::PATCH,
                format!("/tags/{}", target.uuid),
                name_body(&name),
            );
            resource::change(
                client,
                &label,
                ui,
                json,
                request,
                &format!("Renamed tag {} to {name}.", target.uuid),
            )?;
            Ok(())
        }
        Tag::Delete { target, yes } => {
            resource::confirm(
                ui,
                yes,
                "tag delete",
                &format!("Delete tag {}?", target.uuid),
            )?;
            let (client, label) = crate::client(&target.api)?;
            let request = (Method::DELETE, format!("/tags/{}", target.uuid), None);
            resource::change(
                client,
                &label,
                ui,
                json,
                request,
                &format!("Deleted tag {}.", target.uuid),
            )?;
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{GITEA, GITHUB, GITLAB, TAGS};
    use serde_json::Value;

    #[test]
    fn columns_match_openapi() {
        let spec: Value = serde_json::from_str(
            &std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/openapi/coolify.json"))
                .unwrap(),
        )
        .unwrap();
        for (path, columns) in [
            ("/github-apps", GITHUB),
            ("/gitlab-apps", GITLAB),
            ("/gitea-apps", GITEA),
            ("/tags", TAGS),
        ] {
            let schema = &spec["paths"][path]["get"]["responses"]["200"]["content"]["application/json"]
                ["schema"]["items"];
            let schema = match schema["$ref"].as_str() {
                Some(r) => {
                    &spec["components"]["schemas"][r.trim_start_matches("#/components/schemas/")]
                }
                None => schema,
            };
            for c in columns {
                assert!(
                    !schema["properties"][c.key].is_null(),
                    "{path} has no {}",
                    c.key
                );
            }
        }
    }
}

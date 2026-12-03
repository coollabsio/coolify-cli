//! `coolify app create`: a new application from a Git repository, a
//! Dockerfile, or a Docker image.

use super::{flags, print_uuid};
use crate::{
    ApiArgs,
    error::{Error, Result},
    resource::{self, put},
    ui::Ui,
};
use clap::{Args, Subcommand, ValueEnum};
use serde::Serialize;
use serde_json::{Map, Value};
use ureq::http::Method;

#[derive(Subcommand)]
pub enum Create {
    /// Create an application from a public Git repository.
    #[command(after_help = "\
Example:
  coolify app create public --server-uuid SERVER --project-uuid PROJECT --environment-name production \\
    --git-repository https://github.com/coollabsio/coolify-examples --git-branch main \\
    --build-pack nixpacks --ports-exposes 3000")]
    Public(Box<GitApp>),
    /// Create an application from a private repository, through a GitHub App.
    Github(Box<GithubApp>),
    /// Create an application from a private repository, through a Gitea App.
    Gitea(Box<GiteaApp>),
    /// Create an application from a private repository, with a deploy key.
    DeployKey(Box<KeyApp>),
    /// Create an application from a Dockerfile, without Git.
    Dockerfile(Box<DockerfileApp>),
    /// Create an application from a Docker image, without Git.
    Dockerimage(Box<ImageApp>),
}

/// Where the application goes.
#[derive(Args)]
#[command(next_help_heading = "Where")]
#[command(group(clap::ArgGroup::new("environment").required(true).args(["environment_name", "environment_uuid"])))]
pub struct Place {
    /// The server to deploy to.
    #[arg(long, value_parser = resource::uuid)]
    server_uuid: String,
    /// The project.
    #[arg(long, value_parser = resource::uuid)]
    project_uuid: String,
    /// The environment, by name.
    #[arg(long)]
    environment_name: Option<String>,
    /// The environment, by UUID.
    #[arg(long, value_parser = resource::uuid)]
    environment_uuid: Option<String>,
    /// The destination, when the server has more than one.
    #[arg(long, value_parser = resource::uuid)]
    destination_uuid: Option<String>,
    /// Deploy it right away.
    #[arg(long)]
    instant_deploy: bool,
    /// A tag for the application. Repeat it for more tags.
    #[arg(long)]
    tag: Vec<String>,
    /// Tags for the application, comma-separated.
    #[arg(long, value_delimiter = ',')]
    tags: Vec<String>,
    #[command(flatten)]
    api: ApiArgs,
}

impl Place {
    fn put(&self, body: &mut Map<String, Value>) {
        put(body, "server_uuid", Some(&self.server_uuid));
        put(body, "project_uuid", Some(&self.project_uuid));
        put(body, "environment_name", self.environment_name.as_ref());
        put(body, "environment_uuid", self.environment_uuid.as_ref());
        put(body, "destination_uuid", self.destination_uuid.as_ref());
        put(body, "instant_deploy", self.instant_deploy.then_some(true));
        let tags: Vec<&String> = self.tag.iter().chain(&self.tags).collect();
        put(body, "tags", (!tags.is_empty()).then_some(tags));
    }
}

#[derive(Clone, Copy, ValueEnum, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum BuildPack {
    Nixpacks,
    Railpack,
    Static,
    Dockerfile,
    Dockercompose,
}

/// An application that builds from a Git repository.
#[derive(Args)]
pub struct GitApp {
    #[command(flatten)]
    place: Place,
    /// The repository URL (`owner/repo` for a GitHub or Gitea App).
    #[arg(long, help_heading = "Git")]
    git_repository: String,
    /// The branch.
    #[arg(long, help_heading = "Git")]
    git_branch: String,
    /// How to build it.
    #[arg(long, value_enum, help_heading = "Git")]
    build_pack: BuildPack,
    #[command(flatten)]
    fields: flags::CreateFields,
    #[command(flatten)]
    compose: flags::ComposeDomains,
    #[command(flatten)]
    build: flags::BuildFields,
    #[command(flatten)]
    settings: flags::Settings,
    #[command(flatten)]
    extra: flags::Extra,
}

impl GitApp {
    fn body(&self) -> Result<Map<String, Value>> {
        let mut body = Map::new();
        self.extra.put(&mut body)?;
        self.place.put(&mut body);
        put(&mut body, "git_repository", Some(&self.git_repository));
        put(&mut body, "git_branch", Some(&self.git_branch));
        put(&mut body, "build_pack", Some(self.build_pack));
        self.fields.put(&mut body);
        self.compose.put(&mut body)?;
        self.build.put(&mut body);
        self.settings.put(&mut body);
        Ok(body)
    }
}

#[derive(Args)]
pub struct GithubApp {
    /// The GitHub App that can read the repository.
    #[arg(long, value_parser = resource::uuid, help_heading = "Git")]
    github_app_uuid: String,
    #[command(flatten)]
    app: GitApp,
}

#[derive(Args)]
pub struct GiteaApp {
    /// The Gitea App that can read the repository.
    #[arg(long, value_parser = resource::uuid, help_heading = "Git")]
    gitea_app_uuid: String,
    #[command(flatten)]
    app: GitApp,
}

#[derive(Args)]
pub struct KeyApp {
    /// The private key that can read the repository (a deploy key).
    #[arg(long, value_parser = resource::uuid, help_heading = "Git")]
    private_key_uuid: String,
    #[command(flatten)]
    app: GitApp,
}

#[derive(Args)]
pub struct DockerfileApp {
    #[command(flatten)]
    place: Place,
    /// The Dockerfile content, or `-` to read it from stdin.
    #[arg(long)]
    dockerfile: String,
    #[command(flatten)]
    fields: flags::CreateFields,
    #[command(flatten)]
    settings: flags::Settings,
    #[command(flatten)]
    extra: flags::Extra,
}

#[derive(Args)]
pub struct ImageApp {
    #[command(flatten)]
    place: Place,
    /// The image name, for example ghcr.io/me/shop.
    #[arg(long, alias = "docker-image")]
    docker_registry_image_name: String,
    /// The image tag. The default is latest.
    #[arg(long, alias = "docker-tag")]
    docker_registry_image_tag: Option<String>,
    #[command(flatten)]
    fields: flags::CreateFields,
    #[command(flatten)]
    settings: flags::Settings,
    #[command(flatten)]
    extra: flags::Extra,
}

pub fn run(command: Create, ui: Ui) -> Result<()> {
    let (kind, api, body) = match command {
        Create::Public(app) => ("public", app.place.api.clone(), app.body()?),
        Create::Github(app) => {
            let mut body = app.app.body()?;
            put(&mut body, "github_app_uuid", Some(&app.github_app_uuid));
            ("private-github-app", app.app.place.api.clone(), body)
        }
        Create::Gitea(app) => {
            let mut body = app.app.body()?;
            put(&mut body, "gitea_app_uuid", Some(&app.gitea_app_uuid));
            ("private-gitea-app", app.app.place.api.clone(), body)
        }
        Create::DeployKey(app) => {
            let mut body = app.app.body()?;
            put(&mut body, "private_key_uuid", Some(&app.private_key_uuid));
            ("private-deploy-key", app.app.place.api.clone(), body)
        }
        Create::Dockerfile(app) => {
            app.settings.no_raw_compose("app create dockerfile");
            let mut body = Map::new();
            app.extra.put(&mut body)?;
            app.place.put(&mut body);
            // Coolify wants the Dockerfile base64-encoded.
            let text = dockerfile(&app.dockerfile)?;
            put(
                &mut body,
                "dockerfile",
                Some(resource::base64(text.as_bytes())),
            );
            app.fields.put(&mut body);
            app.settings.put(&mut body);
            ("dockerfile", app.place.api.clone(), body)
        }
        Create::Dockerimage(app) => {
            app.settings.no_raw_compose("app create dockerimage");
            let mut body = Map::new();
            app.extra.put(&mut body)?;
            app.place.put(&mut body);
            put(
                &mut body,
                "docker_registry_image_name",
                Some(&app.docker_registry_image_name),
            );
            put(
                &mut body,
                "docker_registry_image_tag",
                app.docker_registry_image_tag.as_ref(),
            );
            app.fields.put(&mut body);
            app.settings.put(&mut body);
            ("dockerimage", app.place.api.clone(), body)
        }
    };
    let (client, label) = crate::client(&api)?;
    // For a Dockerfile app, Coolify looks for EXPOSE in the encoded text,
    // finds none, and sets port 80 over the given ports. They are set
    // again after the create.
    let ports = (kind == "dockerfile")
        .then(|| body.get("ports_exposes").cloned())
        .flatten();
    let request = (
        Method::POST,
        format!("/applications/{kind}"),
        Some(Value::Object(body)),
    );
    let answer = resource::change(
        client.clone(),
        &label,
        ui,
        request,
        "Created the application.",
    )?;
    if let (Some(ports), Some(uuid)) = (ports, answer["uuid"].as_str()) {
        let uuid = resource::uuid(uuid).map_err(Error::api)?;
        let body = Value::Object(Map::from_iter([("ports_exposes".to_owned(), ports)]));
        let request = (Method::PATCH, format!("/applications/{uuid}"), Some(body));
        resource::send(client, &label, ui, request)?;
    }
    print_uuid(ui, &answer["uuid"], "Its UUID");
    Ok(())
}

/// The Dockerfile text, from stdin for `-`.
fn dockerfile(input: &str) -> Result<String> {
    if input != "-" {
        return Ok(input.to_owned());
    }
    let text = crate::resource::read_text("-", 1 << 20)?;
    if text.trim().is_empty() {
        return Err(Error::config("The Dockerfile on stdin is empty."));
    }
    Ok(text)
}

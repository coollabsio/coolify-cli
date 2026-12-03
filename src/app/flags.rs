//! The body flags of `app update` and `app create`. Each flag maps to one
//! API field; a flag that isn't given leaves the field out. Set a flag to
//! false with `=`: `--is-gzip-enabled=false`.
//!
//! The flag lists follow the Go CLI. `--set key=value` and `--json` reach
//! every other field of the API. Each struct has a `KEYS` list of the API
//! fields it sends; the tests check every key against the pinned API schema.

use crate::{
    error::{Error, Result},
    resource::{self, put},
};
use clap::Args;
use serde_json::{Map, Value, json};

/// The fields of `app update`.
#[derive(Args)]
#[command(next_help_heading = "Application")]
pub struct Fields {
    /// The name.
    #[arg(long)]
    pub name: Option<String>,
    /// The description.
    #[arg(long)]
    pub description: Option<String>,
    /// The Git repository URL.
    #[arg(long)]
    pub git_repository: Option<String>,
    /// The Git branch.
    #[arg(long)]
    pub git_branch: Option<String>,
    /// Domains, comma-separated, with the scheme: `https://a.example.com,https://b.example.com`.
    #[arg(long)]
    pub domains: Option<String>,
    /// The build command.
    #[arg(long)]
    pub build_command: Option<String>,
    /// The start command.
    #[arg(long)]
    pub start_command: Option<String>,
    /// The install command.
    #[arg(long)]
    pub install_command: Option<String>,
    /// The base directory in the repository.
    #[arg(long)]
    pub base_directory: Option<String>,
    /// The publish directory of a static build.
    #[arg(long)]
    pub publish_directory: Option<String>,
    /// The Dockerfile content.
    #[arg(long)]
    pub dockerfile: Option<String>,
    /// The Docker image name.
    #[arg(long, alias = "docker-registry-image-name")]
    pub docker_image: Option<String>,
    /// The Docker image tag.
    #[arg(long, alias = "docker-registry-image-tag")]
    pub docker_tag: Option<String>,
    /// The Dockerfile build stage to use.
    #[arg(long)]
    pub dockerfile_target_build: Option<String>,
    /// The path of the Dockerfile in the repository, such as /api/Dockerfile.
    #[arg(long)]
    pub dockerfile_location: Option<String>,
    /// The commit to build: a full SHA, or HEAD for the newest commit of
    /// the branch.
    #[arg(long)]
    pub git_commit_sha: Option<String>,
    /// Copy the Git repository into the deployment folder on the server, so
    /// the files that a Docker Compose file mounts from it are there.
    #[arg(long, num_args = 0..=1, default_missing_value = "true", require_equals = true, value_name = "BOOL")]
    pub is_preserve_repository_enabled: Option<bool>,
    /// The ports that the app listens on, comma-separated.
    #[arg(long)]
    pub ports_exposes: Option<String>,
    /// Host port mappings, comma-separated: 8080:80.
    #[arg(long)]
    pub ports_mappings: Option<String>,
    /// The health check.
    #[arg(long, num_args = 0..=1, default_missing_value = "true", require_equals = true, value_name = "BOOL")]
    pub health_check_enabled: Option<bool>,
    /// The health check path.
    #[arg(long)]
    pub health_check_path: Option<String>,
}

impl Fields {
    /// Adds the given values to a request body.
    pub fn put(&self, body: &mut Map<String, Value>) {
        put(body, "name", self.name.as_ref());
        put(body, "description", self.description.as_ref());
        put(body, "git_repository", self.git_repository.as_ref());
        put(body, "git_branch", self.git_branch.as_ref());
        put(body, "domains", self.domains.as_ref());
        put(body, "build_command", self.build_command.as_ref());
        put(body, "start_command", self.start_command.as_ref());
        put(body, "install_command", self.install_command.as_ref());
        put(body, "base_directory", self.base_directory.as_ref());
        put(body, "publish_directory", self.publish_directory.as_ref());
        // Coolify wants the Dockerfile base64-encoded.
        put(
            body,
            "dockerfile",
            self.dockerfile
                .as_ref()
                .map(|d| resource::base64(d.as_bytes())),
        );
        put(
            body,
            "docker_registry_image_name",
            self.docker_image.as_ref(),
        );
        put(body, "docker_registry_image_tag", self.docker_tag.as_ref());
        put(
            body,
            "dockerfile_target_build",
            self.dockerfile_target_build.as_ref(),
        );
        put(
            body,
            "dockerfile_location",
            self.dockerfile_location.as_ref(),
        );
        put(
            body,
            "is_preserve_repository_enabled",
            self.is_preserve_repository_enabled.as_ref(),
        );
        put(body, "git_commit_sha", self.git_commit_sha.as_ref());
        put(body, "ports_exposes", self.ports_exposes.as_ref());
        put(body, "ports_mappings", self.ports_mappings.as_ref());
        put(
            body,
            "health_check_enabled",
            self.health_check_enabled.as_ref(),
        );
        put(body, "health_check_path", self.health_check_path.as_ref());
    }

    /// The API keys that these flags set.
    #[cfg(test)]
    pub const KEYS: &[&str] = &[
        "name",
        "description",
        "git_repository",
        "git_branch",
        "domains",
        "build_command",
        "start_command",
        "install_command",
        "base_directory",
        "publish_directory",
        "dockerfile",
        "docker_registry_image_name",
        "docker_registry_image_tag",
        "dockerfile_target_build",
        "dockerfile_location",
        "git_commit_sha",
        "is_preserve_repository_enabled",
        "ports_exposes",
        "ports_mappings",
        "health_check_enabled",
        "health_check_path",
    ];
}

/// The fields of every `app create`.
#[derive(Args)]
#[command(next_help_heading = "Application")]
pub struct CreateFields {
    /// The name.
    #[arg(long)]
    pub name: Option<String>,
    /// The description.
    #[arg(long)]
    pub description: Option<String>,
    /// Domains, comma-separated, with the scheme: `https://a.example.com,https://b.example.com`.
    #[arg(long)]
    pub domains: Option<String>,
    /// The ports that the app listens on, comma-separated: 3000 or 3000,8080.
    #[arg(long)]
    pub ports_exposes: Option<String>,
    /// Host port mappings, comma-separated: 8080:80.
    #[arg(long)]
    pub ports_mappings: Option<String>,
    /// The CPU limit, for example 1.5.
    #[arg(long)]
    pub limits_cpus: Option<String>,
    /// The memory limit, for example 512m.
    #[arg(long)]
    pub limits_memory: Option<String>,
    /// The health check.
    #[arg(long, num_args = 0..=1, default_missing_value = "true", require_equals = true, value_name = "BOOL")]
    pub health_check_enabled: Option<bool>,
    /// The health check path.
    #[arg(long)]
    pub health_check_path: Option<String>,
}

impl CreateFields {
    /// Adds the given values to a request body.
    pub fn put(&self, body: &mut Map<String, Value>) {
        put(body, "name", self.name.as_ref());
        put(body, "description", self.description.as_ref());
        put(body, "domains", self.domains.as_ref());
        put(body, "ports_exposes", self.ports_exposes.as_ref());
        put(body, "ports_mappings", self.ports_mappings.as_ref());
        put(body, "limits_cpus", self.limits_cpus.as_ref());
        put(body, "limits_memory", self.limits_memory.as_ref());
        put(
            body,
            "health_check_enabled",
            self.health_check_enabled.as_ref(),
        );
        put(body, "health_check_path", self.health_check_path.as_ref());
    }

    /// The API keys that these flags set.
    #[cfg(test)]
    pub const KEYS: &[&str] = &[
        "name",
        "description",
        "domains",
        "ports_exposes",
        "ports_mappings",
        "limits_cpus",
        "limits_memory",
        "health_check_enabled",
        "health_check_path",
    ];
}

/// The build fields of the `app create` commands that build from Git.
#[derive(Args)]
#[command(next_help_heading = "Build")]
pub struct BuildFields {
    /// The Dockerfile build stage to use.
    #[arg(long)]
    pub dockerfile_target_build: Option<String>,
    /// Deploy this commit instead of the latest one.
    #[arg(long)]
    pub git_commit_sha: Option<String>,
    /// The path of the Dockerfile in the repository, such as /api/Dockerfile.
    #[arg(long)]
    pub dockerfile_location: Option<String>,
    /// Copy the Git repository into the deployment folder on the server, so
    /// the files that a Docker Compose file mounts from it are there.
    #[arg(long, num_args = 0..=1, default_missing_value = "true", require_equals = true, value_name = "BOOL")]
    pub is_preserve_repository_enabled: Option<bool>,
    /// The build command.
    #[arg(long)]
    pub build_command: Option<String>,
    /// The start command.
    #[arg(long)]
    pub start_command: Option<String>,
    /// The install command.
    #[arg(long)]
    pub install_command: Option<String>,
    /// The base directory in the repository.
    #[arg(long)]
    pub base_directory: Option<String>,
    /// The publish directory of a static build.
    #[arg(long)]
    pub publish_directory: Option<String>,
}

impl BuildFields {
    /// Adds the given values to a request body.
    pub fn put(&self, body: &mut Map<String, Value>) {
        put(
            body,
            "dockerfile_target_build",
            self.dockerfile_target_build.as_ref(),
        );
        put(
            body,
            "dockerfile_location",
            self.dockerfile_location.as_ref(),
        );
        put(
            body,
            "is_preserve_repository_enabled",
            self.is_preserve_repository_enabled.as_ref(),
        );
        put(body, "git_commit_sha", self.git_commit_sha.as_ref());
        put(body, "build_command", self.build_command.as_ref());
        put(body, "start_command", self.start_command.as_ref());
        put(body, "install_command", self.install_command.as_ref());
        put(body, "base_directory", self.base_directory.as_ref());
        put(body, "publish_directory", self.publish_directory.as_ref());
    }

    /// The API keys that these flags set.
    #[cfg(test)]
    pub const KEYS: &[&str] = &[
        "dockerfile_target_build",
        "dockerfile_location",
        "is_preserve_repository_enabled",
        "git_commit_sha",
        "build_command",
        "start_command",
        "install_command",
        "base_directory",
        "publish_directory",
    ];
}

/// Build and runtime settings.
#[derive(Args)]
#[command(next_help_heading = "Settings")]
pub struct Settings {
    /// Build without the build cache.
    #[arg(long, num_args = 0..=1, default_missing_value = "true", require_equals = true, value_name = "BOOL")]
    pub disable_build_cache: Option<bool>,
    /// How many Docker images to keep for rollbacks.
    #[arg(long)]
    pub docker_images_to_keep: Option<u32>,
    /// Pass the source commit to the build.
    #[arg(long, num_args = 0..=1, default_missing_value = "true", require_equals = true, value_name = "BOOL")]
    pub include_source_commit_in_build: Option<bool>,
    /// Add build arguments to the Dockerfile.
    #[arg(long, num_args = 0..=1, default_missing_value = "true", require_equals = true, value_name = "BOOL")]
    pub inject_build_args_to_dockerfile: Option<bool>,
    /// Sort environment variables.
    #[arg(long, num_args = 0..=1, default_missing_value = "true", require_equals = true, value_name = "BOOL")]
    pub is_env_sorting_enabled: Option<bool>,
    /// Git LFS.
    #[arg(long, num_args = 0..=1, default_missing_value = "true", require_equals = true, value_name = "BOOL")]
    pub is_git_lfs_enabled: Option<bool>,
    /// A shallow Git clone.
    #[arg(long, num_args = 0..=1, default_missing_value = "true", require_equals = true, value_name = "BOOL")]
    pub is_git_shallow_clone_enabled: Option<bool>,
    /// Git submodules.
    #[arg(long, num_args = 0..=1, default_missing_value = "true", require_equals = true, value_name = "BOOL")]
    pub is_git_submodules_enabled: Option<bool>,
    /// Gzip compression.
    #[arg(long, num_args = 0..=1, default_missing_value = "true", require_equals = true, value_name = "BOOL")]
    pub is_gzip_enabled: Option<bool>,
    /// Public pull request deployments.
    #[arg(long, num_args = 0..=1, default_missing_value = "true", require_equals = true, value_name = "BOOL")]
    pub is_pr_deployments_public_enabled: Option<bool>,
    /// Preview deployments.
    #[arg(long, num_args = 0..=1, default_missing_value = "true", require_equals = true, value_name = "BOOL")]
    pub is_preview_deployments_enabled: Option<bool>,
    /// Deploy the Docker Compose file as it is.
    #[arg(long, num_args = 0..=1, default_missing_value = "true", require_equals = true, value_name = "BOOL")]
    pub is_raw_compose_deployment_enabled: Option<bool>,
    /// Strip the path prefix.
    #[arg(long, num_args = 0..=1, default_missing_value = "true", require_equals = true, value_name = "BOOL")]
    pub is_stripprefix_enabled: Option<bool>,
    /// Seconds to wait for a container to stop.
    #[arg(long)]
    pub stop_grace_period: Option<u32>,
    /// Docker build secrets for build-time variables.
    #[arg(long, num_args = 0..=1, default_missing_value = "true", require_equals = true, value_name = "BOOL")]
    pub use_build_secrets: Option<bool>,
    /// The log drain.
    #[arg(long, num_args = 0..=1, default_missing_value = "true", require_equals = true, value_name = "BOOL")]
    pub is_log_drain_enabled: Option<bool>,
    /// GPU access.
    #[arg(long, num_args = 0..=1, default_missing_value = "true", require_equals = true, value_name = "BOOL")]
    pub is_gpu_enabled: Option<bool>,
    /// The GPU driver.
    #[arg(long)]
    pub gpu_driver: Option<String>,
    /// How many GPUs.
    #[arg(long)]
    pub gpu_count: Option<String>,
    /// The GPU device IDs.
    #[arg(long)]
    pub gpu_device_ids: Option<String>,
    /// More GPU options.
    #[arg(long)]
    pub gpu_options: Option<String>,
    /// The same container name on every deployment.
    #[arg(long, num_args = 0..=1, default_missing_value = "true", require_equals = true, value_name = "BOOL")]
    pub is_consistent_container_name_enabled: Option<bool>,
    /// A custom internal host name.
    #[arg(long)]
    pub custom_internal_name: Option<String>,
    /// The URL template of preview deployments.
    #[arg(long)]
    pub preview_url_template: Option<String>,
    /// How often a crashed container restarts.
    #[arg(long)]
    pub max_restart_count: Option<u32>,
}

impl Settings {
    /// Adds the given values to a request body.
    pub fn put(&self, body: &mut Map<String, Value>) {
        put(
            body,
            "disable_build_cache",
            self.disable_build_cache.as_ref(),
        );
        put(
            body,
            "docker_images_to_keep",
            self.docker_images_to_keep.as_ref(),
        );
        put(
            body,
            "include_source_commit_in_build",
            self.include_source_commit_in_build.as_ref(),
        );
        put(
            body,
            "inject_build_args_to_dockerfile",
            self.inject_build_args_to_dockerfile.as_ref(),
        );
        put(
            body,
            "is_env_sorting_enabled",
            self.is_env_sorting_enabled.as_ref(),
        );
        put(body, "is_git_lfs_enabled", self.is_git_lfs_enabled.as_ref());
        put(
            body,
            "is_git_shallow_clone_enabled",
            self.is_git_shallow_clone_enabled.as_ref(),
        );
        put(
            body,
            "is_git_submodules_enabled",
            self.is_git_submodules_enabled.as_ref(),
        );
        put(body, "is_gzip_enabled", self.is_gzip_enabled.as_ref());
        put(
            body,
            "is_pr_deployments_public_enabled",
            self.is_pr_deployments_public_enabled.as_ref(),
        );
        put(
            body,
            "is_preview_deployments_enabled",
            self.is_preview_deployments_enabled.as_ref(),
        );
        put(
            body,
            "is_raw_compose_deployment_enabled",
            self.is_raw_compose_deployment_enabled.as_ref(),
        );
        put(
            body,
            "is_stripprefix_enabled",
            self.is_stripprefix_enabled.as_ref(),
        );
        put(body, "stop_grace_period", self.stop_grace_period.as_ref());
        put(body, "use_build_secrets", self.use_build_secrets.as_ref());
        put(
            body,
            "is_log_drain_enabled",
            self.is_log_drain_enabled.as_ref(),
        );
        put(body, "is_gpu_enabled", self.is_gpu_enabled.as_ref());
        put(body, "gpu_driver", self.gpu_driver.as_ref());
        put(body, "gpu_count", self.gpu_count.as_ref());
        put(body, "gpu_device_ids", self.gpu_device_ids.as_ref());
        put(body, "gpu_options", self.gpu_options.as_ref());
        put(
            body,
            "is_consistent_container_name_enabled",
            self.is_consistent_container_name_enabled.as_ref(),
        );
        put(
            body,
            "custom_internal_name",
            self.custom_internal_name.as_ref(),
        );
        put(
            body,
            "preview_url_template",
            self.preview_url_template.as_ref(),
        );
        put(body, "max_restart_count", self.max_restart_count.as_ref());
    }

    /// The API keys that these flags set.
    #[cfg(test)]
    pub const KEYS: &[&str] = &[
        "disable_build_cache",
        "docker_images_to_keep",
        "include_source_commit_in_build",
        "inject_build_args_to_dockerfile",
        "is_env_sorting_enabled",
        "is_git_lfs_enabled",
        "is_git_shallow_clone_enabled",
        "is_git_submodules_enabled",
        "is_gzip_enabled",
        "is_pr_deployments_public_enabled",
        "is_preview_deployments_enabled",
        "is_raw_compose_deployment_enabled",
        "is_stripprefix_enabled",
        "stop_grace_period",
        "use_build_secrets",
        "is_log_drain_enabled",
        "is_gpu_enabled",
        "gpu_driver",
        "gpu_count",
        "gpu_device_ids",
        "gpu_options",
        "is_consistent_container_name_enabled",
        "custom_internal_name",
        "preview_url_template",
        "max_restart_count",
    ];
}

impl Settings {
    /// Ends with a usage error if the raw compose flag is set: Coolify
    /// takes it only for Docker Compose applications.
    pub fn no_raw_compose(&self, command: &str) {
        if self.is_raw_compose_deployment_enabled.is_some() {
            crate::conflict(
                command,
                "--is-raw-compose-deployment-enabled is only for Docker Compose applications",
            );
        }
    }
}

/// The domains of Docker Compose services.
#[derive(Args)]
#[command(next_help_heading = "Application")]
pub struct ComposeDomains {
    /// The domains of one Docker Compose service: `SERVICE=URL[,URL]`.
    /// Repeat it for more services.
    #[arg(long, value_name = "SERVICE=URLS", conflicts_with = "domains")]
    pub compose_domain: Vec<String>,
}

impl ComposeDomains {
    /// Adds `docker_compose_domains` to a request body when it is given.
    pub fn put(&self, body: &mut Map<String, Value>) -> Result<()> {
        if self.compose_domain.is_empty() {
            return Ok(());
        }
        let domains = self
            .compose_domain
            .iter()
            .map(|value| {
                let (name, domain) = value
                    .split_once('=')
                    .filter(|(name, _)| !name.trim().is_empty())
                    .ok_or_else(|| {
                        Error::config(format!("--compose-domain {value} needs SERVICE=URL."))
                    })?;
                Ok(json!({ "name": name.trim(), "domain": domain.trim() }))
            })
            .collect::<Result<Vec<_>>>()?;
        body.insert("docker_compose_domains".to_owned(), Value::Array(domains));
        Ok(())
    }
}

/// The fields of applications, services, and databases that are numbers
/// in the API. A test checks the list against the spec.
const NUMBER_FIELDS: &[&str] = &[
    "database_backup_retention_amount_locally",
    "database_backup_retention_amount_s3",
    "database_backup_retention_days_locally",
    "database_backup_retention_days_s3",
    "database_backup_retention_max_storage_locally",
    "database_backup_retention_max_storage_s3",
    "docker_images_to_keep",
    "health_check_interval",
    "health_check_retries",
    "health_check_return_code",
    "health_check_start_period",
    "health_check_timeout",
    "http_basic_auth_argon2id_memory_cost",
    "http_basic_auth_argon2id_time_cost",
    "http_basic_auth_bcrypt_cost",
    "id",
    "limits_cpu_shares",
    "limits_memory_swappiness",
    "max_restart_count",
    "missing_backup_notification_days",
    "public_port",
    "public_port_timeout",
    "pull_request_id",
    "replicas",
    "rolling_update_drain_seconds",
    "sticky_session_max_age",
    "stop_grace_period",
    "timeout",
];

/// `key=value` for `--set`. A number stays a number only for a field that
/// is one: Coolify refuses `limits_cpus=2` as a number, because that field
/// is text.
fn set_field(input: &str) -> std::result::Result<(String, Value), String> {
    let (key, value) = crate::call::typed_field(input)?;
    Ok(match value {
        Value::Number(number) if !NUMBER_FIELDS.contains(&key.as_str()) => {
            (key, Value::String(number.to_string()))
        }
        value => (key, value),
    })
}

/// The fields that have no flag of their own.
#[derive(Args)]
#[command(next_help_heading = "More fields")]
pub struct Extra {
    /// Any other API field, `key=value`. true, false, and null keep their
    /// JSON type, and so does a number for a field that is a number.
    /// Repeat it for more fields.
    #[arg(long, value_name = "KEY=VALUE", value_parser = set_field)]
    pub set: Vec<(String, Value)>,
    /// Fields as a JSON object, or `-` to read it from stdin.
    #[arg(long, value_name = "JSON")]
    pub json: Option<String>,
}

impl Extra {
    /// Adds the values to a request body. `--json` comes first, so the
    /// flags win over it.
    pub fn put(&self, body: &mut Map<String, Value>) -> Result<()> {
        if let Some(json) = &self.json {
            body.extend(resource::json_object(json)?);
        }
        body.extend(self.set.iter().cloned());
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::{BuildFields, CreateFields, Fields, Settings};
    use serde_json::Value;

    fn body(path: &str, method: &str) -> Value {
        let spec: Value = crate::openapi();
        spec["paths"][path][method]["requestBody"]["content"]["application/json"]["schema"]
            ["properties"]
            .clone()
    }

    fn check(path: &str, method: &str, keys: &[&[&str]]) {
        let fields = body(path, method);
        assert!(fields.is_object(), "{path} has no body");
        for key in keys.iter().copied().flatten() {
            assert!(!fields[key].is_null(), "{method} {path} has no {key}");
        }
    }

    /// The `KEYS` lists are what `put` sends: with every flag given, the
    /// body has exactly those fields. The other tests check `KEYS` against
    /// the API schema, so a wrong field name in `put` can't hide.
    #[test]
    fn put_sends_exactly_the_listed_keys() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("file");
        std::fs::write(&file, "x").unwrap();
        let mut body = serde_json::Map::new();
        crate::with_every_flag::<Fields>(&file).put(&mut body);
        assert_eq!(crate::body_keys(&body), crate::sorted(Fields::KEYS));
        let mut body = serde_json::Map::new();
        crate::with_every_flag::<CreateFields>(&file).put(&mut body);
        assert_eq!(crate::body_keys(&body), crate::sorted(CreateFields::KEYS));
        let mut body = serde_json::Map::new();
        crate::with_every_flag::<BuildFields>(&file).put(&mut body);
        assert_eq!(crate::body_keys(&body), crate::sorted(BuildFields::KEYS));
        let mut body = serde_json::Map::new();
        crate::with_every_flag::<Settings>(&file).put(&mut body);
        assert_eq!(crate::body_keys(&body), crate::sorted(Settings::KEYS));
    }

    /// Every flag sets a field that its endpoint accepts.
    #[test]
    fn set_keeps_numbers_only_for_number_fields() {
        use serde_json::json;
        assert_eq!(
            super::set_field("limits_cpus=2"),
            Ok(("limits_cpus".into(), json!("2")))
        );
        assert_eq!(
            super::set_field("ports_exposes=3000"),
            Ok(("ports_exposes".into(), json!("3000")))
        );
        assert_eq!(
            super::set_field("health_check_retries=5"),
            Ok(("health_check_retries".into(), json!(5)))
        );
        assert_eq!(
            super::set_field("is_static=true"),
            Ok(("is_static".into(), json!(true)))
        );
        // The list is the number fields of the spec, no more and no less.
        let spec: Value = crate::openapi();
        let mut numbers = std::collections::BTreeSet::new();
        for (path, item) in spec["paths"].as_object().unwrap() {
            if !["/applications", "/services", "/databases"]
                .iter()
                .any(|p| path.starts_with(p))
            {
                continue;
            }
            for operation in item.as_object().unwrap().values() {
                let properties = &operation["requestBody"]["content"]["application/json"]["schema"]
                    ["properties"];
                for (key, schema) in properties.as_object().into_iter().flatten() {
                    let kind = match &schema["type"] {
                        Value::Array(kinds) => kinds
                            .iter()
                            .find(|k| *k != "null")
                            .cloned()
                            .unwrap_or_default(),
                        kind => kind.clone(),
                    };
                    if kind == "integer" || kind == "number" {
                        numbers.insert(key.clone());
                    }
                }
            }
        }
        let listed: std::collections::BTreeSet<String> = super::NUMBER_FIELDS
            .iter()
            .map(|k| (*k).to_owned())
            .collect();
        assert_eq!(listed, numbers);
    }

    #[test]
    fn keys_match_openapi() {
        const COMPOSE: &[&str] = &["docker_compose_domains"];
        check(
            "/applications/{uuid}",
            "patch",
            &[Fields::KEYS, Settings::KEYS, COMPOSE],
        );
        for kind in [
            "public",
            "private-github-app",
            "private-gitea-app",
            "private-deploy-key",
        ] {
            let path = format!("/applications/{kind}");
            check(
                &path,
                "post",
                &[
                    CreateFields::KEYS,
                    BuildFields::KEYS,
                    Settings::KEYS,
                    COMPOSE,
                ],
            );
        }
        for kind in ["dockerfile", "dockerimage"] {
            check(
                &format!("/applications/{kind}"),
                "post",
                &[CreateFields::KEYS, Settings::KEYS],
            );
        }
    }
}

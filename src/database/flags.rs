//! The body flags of `database create` and `database update`. Each flag
//! maps to one API field; a flag that isn't given leaves the field out.
//! Engine flags (`--postgres-*`, `--mysql-*`, …) only fit their engine;
//! `create` checks that before it sends anything. Without a password flag,
//! Coolify generates the password.
//!
//! Each struct has a `KEYS` list of the API fields it sends; the tests check
//! every key against the pinned API schema.

// The help texts name products (MariaDB, ClickHouse); backticks would show in --help.
// `put` is one line per field, so its length is the length of the table.
#![allow(clippy::doc_markdown, clippy::too_many_lines)]

use crate::{
    error::Result,
    resource::{base64, put},
};
use clap::Args;
use serde_json::{Map, Value};

/// A configuration file, from stdin for `-`, base64-encoded.
fn conf(path: &str) -> Result<String> {
    Ok(base64(&crate::resource::read_bytes(path, 1 << 20)?))
}

/// The fields of `database create`.
#[derive(Args)]
pub struct CreateFields {
    /// The name.
    #[arg(long)]
    pub name: Option<String>,
    /// The description.
    #[arg(long)]
    pub description: Option<String>,
    /// The Docker image, for example postgres:17-alpine.
    #[arg(long)]
    pub image: Option<String>,
    /// Reach the database from the internet.
    #[arg(long, num_args = 0..=1, default_missing_value = "true", require_equals = true, value_name = "BOOL")]
    pub is_public: Option<bool>,
    /// The public port.
    #[arg(long)]
    pub public_port: Option<u32>,
    /// The timeout of the public proxy, in seconds.
    #[arg(long)]
    pub public_port_timeout: Option<u32>,
    /// The memory limit, for example 512m.
    #[arg(long)]
    pub limits_memory: Option<String>,
    /// The memory and swap limit.
    #[arg(long)]
    pub limits_memory_swap: Option<String>,
    /// The swappiness, 0 to 100.
    #[arg(long)]
    pub limits_memory_swappiness: Option<u32>,
    /// The memory reservation.
    #[arg(long)]
    pub limits_memory_reservation: Option<String>,
    /// The CPU limit, for example 1.5.
    #[arg(long)]
    pub limits_cpus: Option<String>,
    /// The CPUs to use, for example 0-2.
    #[arg(long)]
    pub limits_cpuset: Option<String>,
    /// The CPU shares.
    #[arg(long)]
    pub limits_cpu_shares: Option<u32>,
    /// The PostgreSQL user.
    #[arg(long)]
    pub postgres_user: Option<String>,
    /// The PostgreSQL password.
    #[arg(long)]
    pub postgres_password: Option<String>,
    /// The PostgreSQL database.
    #[arg(long)]
    pub postgres_db: Option<String>,
    /// Arguments for initdb.
    #[arg(long)]
    pub postgres_initdb_args: Option<String>,
    /// The host auth method.
    #[arg(long)]
    pub postgres_host_auth_method: Option<String>,
    /// A postgresql.conf file, or `-` for stdin.
    #[arg(long, value_name = "FILE")]
    pub postgres_conf: Option<String>,
    /// The ClickHouse admin user.
    #[arg(long)]
    pub clickhouse_admin_user: Option<String>,
    /// The ClickHouse admin password.
    #[arg(long)]
    pub clickhouse_admin_password: Option<String>,
    /// The InfluxDB admin user.
    #[arg(long)]
    pub influxdb_admin_user: Option<String>,
    /// The InfluxDB admin password.
    #[arg(long)]
    pub influxdb_admin_password: Option<String>,
    /// The InfluxDB admin API token.
    #[arg(long)]
    pub influxdb_admin_token: Option<String>,
    /// The first InfluxDB organization.
    #[arg(long)]
    pub influxdb_org: Option<String>,
    /// The first InfluxDB bucket.
    #[arg(long)]
    pub influxdb_bucket: Option<String>,
    /// The DragonFly password.
    #[arg(long)]
    pub dragonfly_password: Option<String>,
    /// The Redis password.
    #[arg(long)]
    pub redis_password: Option<String>,
    /// A redis.conf file, or `-` for stdin.
    #[arg(long, value_name = "FILE")]
    pub redis_conf: Option<String>,
    /// The KeyDB password.
    #[arg(long)]
    pub keydb_password: Option<String>,
    /// A keydb.conf file, or `-` for stdin.
    #[arg(long, value_name = "FILE")]
    pub keydb_conf: Option<String>,
    /// The MariaDB user.
    #[arg(long)]
    pub mariadb_user: Option<String>,
    /// The MariaDB password.
    #[arg(long)]
    pub mariadb_password: Option<String>,
    /// The MariaDB root password.
    #[arg(long)]
    pub mariadb_root_password: Option<String>,
    /// The MariaDB database.
    #[arg(long)]
    pub mariadb_database: Option<String>,
    /// A MariaDB configuration file, or `-` for stdin.
    #[arg(long, value_name = "FILE")]
    pub mariadb_conf: Option<String>,
    /// The MySQL user.
    #[arg(long)]
    pub mysql_user: Option<String>,
    /// The MySQL password.
    #[arg(long)]
    pub mysql_password: Option<String>,
    /// The MySQL root password.
    #[arg(long)]
    pub mysql_root_password: Option<String>,
    /// The MySQL database.
    #[arg(long)]
    pub mysql_database: Option<String>,
    /// A MySQL configuration file, or `-` for stdin.
    #[arg(long, value_name = "FILE")]
    pub mysql_conf: Option<String>,
    /// The MongoDB root user.
    #[arg(long)]
    pub mongo_root_username: Option<String>,
    /// The MongoDB root password.
    #[arg(long)]
    pub mongo_root_password: Option<String>,
    /// The MongoDB database.
    #[arg(long)]
    pub mongo_database: Option<String>,
    /// A mongod.conf file, or `-` for stdin.
    #[arg(long, value_name = "FILE")]
    pub mongo_conf: Option<String>,
    /// The SQLite database file names, comma-separated.
    #[arg(long)]
    pub sqlite_databases: Option<String>,
}

impl CreateFields {
    /// Adds the given values to a request body; files are read and
    /// base64-encoded, as the API wants them.
    pub fn put(&self, body: &mut Map<String, Value>) -> Result<()> {
        put(body, "name", self.name.as_ref());
        put(body, "description", self.description.as_ref());
        put(body, "image", self.image.as_ref());
        put(body, "is_public", self.is_public.as_ref());
        put(body, "public_port", self.public_port.as_ref());
        put(
            body,
            "public_port_timeout",
            self.public_port_timeout.as_ref(),
        );
        put(body, "limits_memory", self.limits_memory.as_ref());
        put(body, "limits_memory_swap", self.limits_memory_swap.as_ref());
        put(
            body,
            "limits_memory_swappiness",
            self.limits_memory_swappiness.as_ref(),
        );
        put(
            body,
            "limits_memory_reservation",
            self.limits_memory_reservation.as_ref(),
        );
        put(body, "limits_cpus", self.limits_cpus.as_ref());
        put(body, "limits_cpuset", self.limits_cpuset.as_ref());
        put(body, "limits_cpu_shares", self.limits_cpu_shares.as_ref());
        put(body, "postgres_user", self.postgres_user.as_ref());
        put(body, "postgres_password", self.postgres_password.as_ref());
        put(body, "postgres_db", self.postgres_db.as_ref());
        put(
            body,
            "postgres_initdb_args",
            self.postgres_initdb_args.as_ref(),
        );
        put(
            body,
            "postgres_host_auth_method",
            self.postgres_host_auth_method.as_ref(),
        );
        if let Some(file) = &self.postgres_conf {
            put(body, "postgres_conf", Some(conf(file)?));
        }
        put(
            body,
            "clickhouse_admin_user",
            self.clickhouse_admin_user.as_ref(),
        );
        put(
            body,
            "clickhouse_admin_password",
            self.clickhouse_admin_password.as_ref(),
        );
        put(
            body,
            "influxdb_admin_user",
            self.influxdb_admin_user.as_ref(),
        );
        put(
            body,
            "influxdb_admin_password",
            self.influxdb_admin_password.as_ref(),
        );
        put(
            body,
            "influxdb_admin_token",
            self.influxdb_admin_token.as_ref(),
        );
        put(body, "influxdb_org", self.influxdb_org.as_ref());
        put(body, "influxdb_bucket", self.influxdb_bucket.as_ref());
        put(body, "dragonfly_password", self.dragonfly_password.as_ref());
        put(body, "redis_password", self.redis_password.as_ref());
        if let Some(file) = &self.redis_conf {
            put(body, "redis_conf", Some(conf(file)?));
        }
        put(body, "keydb_password", self.keydb_password.as_ref());
        if let Some(file) = &self.keydb_conf {
            put(body, "keydb_conf", Some(conf(file)?));
        }
        put(body, "mariadb_user", self.mariadb_user.as_ref());
        put(body, "mariadb_password", self.mariadb_password.as_ref());
        put(
            body,
            "mariadb_root_password",
            self.mariadb_root_password.as_ref(),
        );
        put(body, "mariadb_database", self.mariadb_database.as_ref());
        if let Some(file) = &self.mariadb_conf {
            put(body, "mariadb_conf", Some(conf(file)?));
        }
        put(body, "mysql_user", self.mysql_user.as_ref());
        put(body, "mysql_password", self.mysql_password.as_ref());
        put(
            body,
            "mysql_root_password",
            self.mysql_root_password.as_ref(),
        );
        put(body, "mysql_database", self.mysql_database.as_ref());
        if let Some(file) = &self.mysql_conf {
            put(body, "mysql_conf", Some(conf(file)?));
        }
        put(
            body,
            "mongo_initdb_root_username",
            self.mongo_root_username.as_ref(),
        );
        put(
            body,
            "mongo_initdb_root_password",
            self.mongo_root_password.as_ref(),
        );
        put(body, "mongo_initdb_database", self.mongo_database.as_ref());
        if let Some(file) = &self.mongo_conf {
            put(body, "mongo_conf", Some(conf(file)?));
        }
        put(body, "sqlite_databases", self.sqlite_databases.as_ref());
        Ok(())
    }

    /// The API keys that these flags set.
    #[cfg(test)]
    pub const KEYS: &[&str] = &[
        "name",
        "description",
        "image",
        "is_public",
        "public_port",
        "public_port_timeout",
        "limits_memory",
        "limits_memory_swap",
        "limits_memory_swappiness",
        "limits_memory_reservation",
        "limits_cpus",
        "limits_cpuset",
        "limits_cpu_shares",
        "postgres_user",
        "postgres_password",
        "postgres_db",
        "postgres_initdb_args",
        "postgres_host_auth_method",
        "postgres_conf",
        "clickhouse_admin_user",
        "clickhouse_admin_password",
        "influxdb_admin_user",
        "influxdb_admin_password",
        "influxdb_admin_token",
        "influxdb_org",
        "influxdb_bucket",
        "dragonfly_password",
        "redis_password",
        "redis_conf",
        "keydb_password",
        "keydb_conf",
        "mariadb_user",
        "mariadb_password",
        "mariadb_root_password",
        "mariadb_database",
        "mariadb_conf",
        "mysql_user",
        "mysql_password",
        "mysql_root_password",
        "mysql_database",
        "mysql_conf",
        "mongo_initdb_root_username",
        "mongo_initdb_root_password",
        "mongo_initdb_database",
        "mongo_conf",
        "sqlite_databases",
    ];
}

/// The fields of `database update`.
#[derive(Args)]
pub struct UpdateFields {
    /// The name.
    #[arg(long)]
    pub name: Option<String>,
    /// The description.
    #[arg(long)]
    pub description: Option<String>,
    /// The Docker image, for example postgres:17-alpine.
    #[arg(long)]
    pub image: Option<String>,
    /// Reach the database from the internet.
    #[arg(long, num_args = 0..=1, default_missing_value = "true", require_equals = true, value_name = "BOOL")]
    pub is_public: Option<bool>,
    /// The public port.
    #[arg(long)]
    pub public_port: Option<u32>,
    /// The timeout of the public proxy, in seconds.
    #[arg(long)]
    pub public_port_timeout: Option<u32>,
    /// The memory limit, for example 512m.
    #[arg(long)]
    pub limits_memory: Option<String>,
    /// The memory and swap limit.
    #[arg(long)]
    pub limits_memory_swap: Option<String>,
    /// The swappiness, 0 to 100.
    #[arg(long)]
    pub limits_memory_swappiness: Option<u32>,
    /// The memory reservation.
    #[arg(long)]
    pub limits_memory_reservation: Option<String>,
    /// The CPU limit, for example 1.5.
    #[arg(long)]
    pub limits_cpus: Option<String>,
    /// The CPUs to use, for example 0-2.
    #[arg(long)]
    pub limits_cpuset: Option<String>,
    /// The CPU shares.
    #[arg(long)]
    pub limits_cpu_shares: Option<u32>,
    /// The health check.
    #[arg(long, num_args = 0..=1, default_missing_value = "true", require_equals = true, value_name = "BOOL")]
    pub health_check_enabled: Option<bool>,
    /// Seconds between health checks.
    #[arg(long)]
    pub health_check_interval: Option<u32>,
    /// The health check timeout in seconds.
    #[arg(long)]
    pub health_check_timeout: Option<u32>,
    /// Failed checks before the database is unhealthy.
    #[arg(long)]
    pub health_check_retries: Option<u32>,
    /// Seconds before the first health check.
    #[arg(long)]
    pub health_check_start_period: Option<u32>,
    /// The log drain.
    #[arg(long, num_args = 0..=1, default_missing_value = "true", require_equals = true, value_name = "BOOL")]
    pub is_log_drain_enabled: Option<bool>,
    /// The predefined `COOLIFY_*` variables.
    #[arg(long, num_args = 0..=1, default_missing_value = "true", require_equals = true, value_name = "BOOL")]
    pub include_coolify_default_variables: Option<bool>,
    /// Hide every variable value in logs.
    #[arg(long, num_args = 0..=1, default_missing_value = "true", require_equals = true, value_name = "BOOL")]
    pub redact_all_env_values_in_logs: Option<bool>,
    /// The PostgreSQL user.
    #[arg(long)]
    pub postgres_user: Option<String>,
    /// The PostgreSQL password.
    #[arg(long)]
    pub postgres_password: Option<String>,
    /// The PostgreSQL database.
    #[arg(long)]
    pub postgres_db: Option<String>,
    /// Arguments for initdb.
    #[arg(long)]
    pub postgres_initdb_args: Option<String>,
    /// The host auth method.
    #[arg(long)]
    pub postgres_host_auth_method: Option<String>,
    /// A postgresql.conf file, or `-` for stdin.
    #[arg(long, value_name = "FILE")]
    pub postgres_conf: Option<String>,
    /// The ClickHouse admin user.
    #[arg(long)]
    pub clickhouse_admin_user: Option<String>,
    /// The ClickHouse admin password.
    #[arg(long)]
    pub clickhouse_admin_password: Option<String>,
    /// The InfluxDB admin user.
    #[arg(long)]
    pub influxdb_admin_user: Option<String>,
    /// The InfluxDB admin password.
    #[arg(long)]
    pub influxdb_admin_password: Option<String>,
    /// The InfluxDB admin API token.
    #[arg(long)]
    pub influxdb_admin_token: Option<String>,
    /// The first InfluxDB organization.
    #[arg(long)]
    pub influxdb_org: Option<String>,
    /// The first InfluxDB bucket.
    #[arg(long)]
    pub influxdb_bucket: Option<String>,
    /// The DragonFly password.
    #[arg(long)]
    pub dragonfly_password: Option<String>,
    /// The Redis password.
    #[arg(long)]
    pub redis_password: Option<String>,
    /// A redis.conf file, or `-` for stdin.
    #[arg(long, value_name = "FILE")]
    pub redis_conf: Option<String>,
    /// The KeyDB password.
    #[arg(long)]
    pub keydb_password: Option<String>,
    /// A keydb.conf file, or `-` for stdin.
    #[arg(long, value_name = "FILE")]
    pub keydb_conf: Option<String>,
    /// The MariaDB user.
    #[arg(long)]
    pub mariadb_user: Option<String>,
    /// The MariaDB password.
    #[arg(long)]
    pub mariadb_password: Option<String>,
    /// The MariaDB root password.
    #[arg(long)]
    pub mariadb_root_password: Option<String>,
    /// The MariaDB database.
    #[arg(long)]
    pub mariadb_database: Option<String>,
    /// A MariaDB configuration file, or `-` for stdin.
    #[arg(long, value_name = "FILE")]
    pub mariadb_conf: Option<String>,
    /// The MySQL user.
    #[arg(long)]
    pub mysql_user: Option<String>,
    /// The MySQL password.
    #[arg(long)]
    pub mysql_password: Option<String>,
    /// The MySQL root password.
    #[arg(long)]
    pub mysql_root_password: Option<String>,
    /// The MySQL database.
    #[arg(long)]
    pub mysql_database: Option<String>,
    /// A MySQL configuration file, or `-` for stdin.
    #[arg(long, value_name = "FILE")]
    pub mysql_conf: Option<String>,
    /// The MongoDB root user.
    #[arg(long)]
    pub mongo_root_username: Option<String>,
    /// The MongoDB root password.
    #[arg(long)]
    pub mongo_root_password: Option<String>,
    /// The MongoDB database.
    #[arg(long)]
    pub mongo_database: Option<String>,
    /// A mongod.conf file, or `-` for stdin.
    #[arg(long, value_name = "FILE")]
    pub mongo_conf: Option<String>,
    /// The SQLite database file names, comma-separated.
    #[arg(long)]
    pub sqlite_databases: Option<String>,
}

impl UpdateFields {
    /// Adds the given values to a request body; files are read and
    /// base64-encoded, as the API wants them.
    pub fn put(&self, body: &mut Map<String, Value>) -> Result<()> {
        put(body, "name", self.name.as_ref());
        put(body, "description", self.description.as_ref());
        put(body, "image", self.image.as_ref());
        put(body, "is_public", self.is_public.as_ref());
        put(body, "public_port", self.public_port.as_ref());
        put(
            body,
            "public_port_timeout",
            self.public_port_timeout.as_ref(),
        );
        put(body, "limits_memory", self.limits_memory.as_ref());
        put(body, "limits_memory_swap", self.limits_memory_swap.as_ref());
        put(
            body,
            "limits_memory_swappiness",
            self.limits_memory_swappiness.as_ref(),
        );
        put(
            body,
            "limits_memory_reservation",
            self.limits_memory_reservation.as_ref(),
        );
        put(body, "limits_cpus", self.limits_cpus.as_ref());
        put(body, "limits_cpuset", self.limits_cpuset.as_ref());
        put(body, "limits_cpu_shares", self.limits_cpu_shares.as_ref());
        put(
            body,
            "health_check_enabled",
            self.health_check_enabled.as_ref(),
        );
        put(
            body,
            "health_check_interval",
            self.health_check_interval.as_ref(),
        );
        put(
            body,
            "health_check_timeout",
            self.health_check_timeout.as_ref(),
        );
        put(
            body,
            "health_check_retries",
            self.health_check_retries.as_ref(),
        );
        put(
            body,
            "health_check_start_period",
            self.health_check_start_period.as_ref(),
        );
        put(
            body,
            "is_log_drain_enabled",
            self.is_log_drain_enabled.as_ref(),
        );
        put(
            body,
            "include_coolify_default_variables",
            self.include_coolify_default_variables.as_ref(),
        );
        put(
            body,
            "redact_all_env_values_in_logs",
            self.redact_all_env_values_in_logs.as_ref(),
        );
        put(body, "postgres_user", self.postgres_user.as_ref());
        put(body, "postgres_password", self.postgres_password.as_ref());
        put(body, "postgres_db", self.postgres_db.as_ref());
        put(
            body,
            "postgres_initdb_args",
            self.postgres_initdb_args.as_ref(),
        );
        put(
            body,
            "postgres_host_auth_method",
            self.postgres_host_auth_method.as_ref(),
        );
        if let Some(file) = &self.postgres_conf {
            put(body, "postgres_conf", Some(conf(file)?));
        }
        put(
            body,
            "clickhouse_admin_user",
            self.clickhouse_admin_user.as_ref(),
        );
        put(
            body,
            "clickhouse_admin_password",
            self.clickhouse_admin_password.as_ref(),
        );
        put(
            body,
            "influxdb_admin_user",
            self.influxdb_admin_user.as_ref(),
        );
        put(
            body,
            "influxdb_admin_password",
            self.influxdb_admin_password.as_ref(),
        );
        put(
            body,
            "influxdb_admin_token",
            self.influxdb_admin_token.as_ref(),
        );
        put(body, "influxdb_org", self.influxdb_org.as_ref());
        put(body, "influxdb_bucket", self.influxdb_bucket.as_ref());
        put(body, "dragonfly_password", self.dragonfly_password.as_ref());
        put(body, "redis_password", self.redis_password.as_ref());
        if let Some(file) = &self.redis_conf {
            put(body, "redis_conf", Some(conf(file)?));
        }
        put(body, "keydb_password", self.keydb_password.as_ref());
        if let Some(file) = &self.keydb_conf {
            put(body, "keydb_conf", Some(conf(file)?));
        }
        put(body, "mariadb_user", self.mariadb_user.as_ref());
        put(body, "mariadb_password", self.mariadb_password.as_ref());
        put(
            body,
            "mariadb_root_password",
            self.mariadb_root_password.as_ref(),
        );
        put(body, "mariadb_database", self.mariadb_database.as_ref());
        if let Some(file) = &self.mariadb_conf {
            put(body, "mariadb_conf", Some(conf(file)?));
        }
        put(body, "mysql_user", self.mysql_user.as_ref());
        put(body, "mysql_password", self.mysql_password.as_ref());
        put(
            body,
            "mysql_root_password",
            self.mysql_root_password.as_ref(),
        );
        put(body, "mysql_database", self.mysql_database.as_ref());
        if let Some(file) = &self.mysql_conf {
            put(body, "mysql_conf", Some(conf(file)?));
        }
        put(
            body,
            "mongo_initdb_root_username",
            self.mongo_root_username.as_ref(),
        );
        put(
            body,
            "mongo_initdb_root_password",
            self.mongo_root_password.as_ref(),
        );
        put(body, "mongo_initdb_database", self.mongo_database.as_ref());
        if let Some(file) = &self.mongo_conf {
            put(body, "mongo_conf", Some(conf(file)?));
        }
        put(body, "sqlite_databases", self.sqlite_databases.as_ref());
        Ok(())
    }

    /// The API keys that these flags set.
    #[cfg(test)]
    pub const KEYS: &[&str] = &[
        "name",
        "description",
        "image",
        "is_public",
        "public_port",
        "public_port_timeout",
        "limits_memory",
        "limits_memory_swap",
        "limits_memory_swappiness",
        "limits_memory_reservation",
        "limits_cpus",
        "limits_cpuset",
        "limits_cpu_shares",
        "health_check_enabled",
        "health_check_interval",
        "health_check_timeout",
        "health_check_retries",
        "health_check_start_period",
        "is_log_drain_enabled",
        "include_coolify_default_variables",
        "redact_all_env_values_in_logs",
        "postgres_user",
        "postgres_password",
        "postgres_db",
        "postgres_initdb_args",
        "postgres_host_auth_method",
        "postgres_conf",
        "clickhouse_admin_user",
        "clickhouse_admin_password",
        "influxdb_admin_user",
        "influxdb_admin_password",
        "influxdb_admin_token",
        "influxdb_org",
        "influxdb_bucket",
        "dragonfly_password",
        "redis_password",
        "redis_conf",
        "keydb_password",
        "keydb_conf",
        "mariadb_user",
        "mariadb_password",
        "mariadb_root_password",
        "mariadb_database",
        "mariadb_conf",
        "mysql_user",
        "mysql_password",
        "mysql_root_password",
        "mysql_database",
        "mysql_conf",
        "mongo_initdb_root_username",
        "mongo_initdb_root_password",
        "mongo_initdb_database",
        "mongo_conf",
        "sqlite_databases",
    ];
}

/// The engine that an engine field belongs to: `postgres_user` belongs to
/// `postgresql`. Fields of every engine return `None`.
pub fn engine_of(key: &str) -> Option<&'static str> {
    [
        ("postgres_", "postgresql"),
        ("clickhouse_", "clickhouse"),
        ("influxdb_", "influxdb"),
        ("dragonfly_", "dragonfly"),
        ("redis_", "redis"),
        ("keydb_", "keydb"),
        ("mariadb_", "mariadb"),
        ("mysql_", "mysql"),
        ("mongo_", "mongodb"),
        ("sqlite_", "sqlite"),
    ]
    .into_iter()
    .find(|(prefix, _)| key.starts_with(prefix))
    .map(|(_, engine)| engine)
}

#[cfg(test)]
mod tests {
    use super::{CreateFields, UpdateFields, engine_of};
    use serde_json::Value;

    fn properties(spec: &Value, path: &str, method: &str) -> Value {
        spec["paths"][path][method]["requestBody"]["content"]["application/json"]["schema"]["properties"]
            .clone()
    }

    /// The `KEYS` lists are what `put` sends: with every flag given, the
    /// body has exactly those fields.
    #[test]
    fn put_sends_exactly_the_listed_keys() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("file.conf");
        std::fs::write(&file, "x").unwrap();
        let mut body = serde_json::Map::new();
        crate::with_every_flag::<CreateFields>(&file)
            .put(&mut body)
            .unwrap();
        assert_eq!(crate::body_keys(&body), crate::sorted(CreateFields::KEYS));
        let mut body = serde_json::Map::new();
        crate::with_every_flag::<UpdateFields>(&file)
            .put(&mut body)
            .unwrap();
        assert_eq!(crate::body_keys(&body), crate::sorted(UpdateFields::KEYS));
    }

    /// Every flag sets a field that its endpoint accepts: engine fields in
    /// their engine's create body, the others in every create body (the
    /// public port fields except for SQLite).
    #[test]
    fn keys_match_openapi() {
        let spec: Value = crate::openapi();
        let engines = [
            "postgresql",
            "clickhouse",
            "influxdb",
            "dragonfly",
            "redis",
            "keydb",
            "mariadb",
            "mysql",
            "mongodb",
            "sqlite",
        ];
        for key in CreateFields::KEYS {
            for engine in engines {
                let fields = properties(&spec, &format!("/databases/{engine}"), "post");
                let applies = match engine_of(key) {
                    Some(owner) => owner == engine,
                    None => {
                        !(engine == "sqlite"
                            && (key.starts_with("is_public") || key.starts_with("public_port")))
                    }
                };
                // Coolify's controller takes these two on create (its
                // allowed fields for MongoDB); the spec leaves them out.
                let unlisted =
                    matches!(*key, "mongo_initdb_root_password" | "mongo_initdb_database");
                if applies && !unlisted {
                    assert!(!fields[key].is_null(), "create {engine} has no {key}");
                }
            }
        }
        let update = properties(&spec, "/databases/{uuid}", "patch");
        for key in UpdateFields::KEYS {
            assert!(!update[key].is_null(), "update has no {key}");
        }
    }
}

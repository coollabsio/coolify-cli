//! The config file of the Go CLI (`~/.config/coolify/config.json`).
//!
//! Both CLIs share the file, so a write keeps every field this CLI does not
//! know, and writes `default` only when it is true, like Go's `omitempty`.

use crate::{
    error::{Error, Result},
    ui::Ui,
};
use console::style;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::{
    collections::HashSet,
    env,
    fs::File,
    io::{self, Write},
    path::{Path, PathBuf},
};
use tempfile::NamedTempFile;

pub fn path() -> Result<PathBuf> {
    #[cfg(windows)]
    let base = env::var_os("APPDATA")
        .map(PathBuf::from)
        .or_else(|| env::var_os("USERPROFILE").map(|p| PathBuf::from(p).join("AppData/Roaming")));
    #[cfg(not(windows))]
    let base = env::var_os("HOME")
        .map(PathBuf::from)
        .map(|p| p.join(".config"));
    base.filter(|p| p.is_absolute())
        .map(|p| p.join("coolify/config.json"))
        .ok_or_else(|| Error::config("cannot locate the Coolify config directory"))
}

/// One saved Coolify instance. There is no `Debug`, so the token cannot be
/// printed by accident.
#[derive(Deserialize, Serialize)]
pub struct Instance {
    pub name: String,
    pub fqdn: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub token: Option<String>,
    #[serde(default, skip_serializing_if = "is_false")]
    pub default: bool,
    #[serde(flatten)]
    extra: Map<String, Value>,
}

#[allow(clippy::trivially_copy_pass_by_ref)] // serde passes a reference.
fn is_false(value: &bool) -> bool {
    !value
}

#[derive(Deserialize, Serialize)]
pub struct Config {
    instances: Vec<Instance>,
    #[serde(flatten)]
    extra: Map<String, Value>,
}

/// The public part of a context, without the token.
#[derive(Serialize)]
pub struct Summary<'a> {
    name: &'a str,
    fqdn: &'a str,
    default: bool,
}

impl<'a> From<&'a Instance> for Summary<'a> {
    fn from(row: &'a Instance) -> Self {
        Self {
            name: &row.name,
            fqdn: &row.fqdn,
            default: row.default,
        }
    }
}

impl Config {
    pub fn load(path: &Path) -> Result<Self> {
        let file = File::open(path).map_err(|e| {
            Error::config(if e.kind() == io::ErrorKind::NotFound {
                format!(
                    "no Coolify config at {}; this CLI cannot add contexts yet, so add one with the legacy Go CLI (coolify context add)",
                    path.display()
                )
            } else {
                format!("cannot open Coolify config: {e}")
            })
        })?;
        // serde_json messages can quote values, such as a misplaced token.
        // Report only the position of the problem.
        let cfg: Self = serde_json::from_reader(io::BufReader::new(file)).map_err(|e| {
            Error::config(format!(
                "invalid Coolify config ({:?} error at line {}, column {})",
                e.classify(),
                e.line(),
                e.column()
            ))
        })?;
        let mut names = HashSet::new();
        for row in &cfg.instances {
            let name = &row.name;
            if name.trim().is_empty() || name.chars().any(char::is_control) || !names.insert(name) {
                return Err(Error::config("empty, invalid, or duplicate context name"));
            }
            check_url(&row.fqdn)?;
        }
        Ok(cfg)
    }

    pub fn instances(&self) -> &[Instance] {
        &self.instances
    }

    pub fn select(&self, name: Option<&str>) -> Result<&Instance> {
        if let Some(name) = name {
            return self
                .instances
                .iter()
                .find(|r| r.name == name)
                .ok_or_else(|| {
                    Error::config(format!("context '{name}' not found"))
                        .hint("List the saved contexts with: coolify context list")
                });
        }
        let mut defaults = self.instances.iter().filter(|r| r.default);
        let row = defaults.next().ok_or_else(|| {
            Error::config("no default context configured")
                .hint("Choose one with: coolify context use <name>")
        })?;
        if defaults.next().is_some() {
            return Err(Error::config("multiple default contexts")
                .hint("Choose one with: coolify context use <name>"));
        }
        Ok(row)
    }

    /// Makes `name` the only default context and saves the file atomically.
    pub fn switch(path: &Path, name: &str) -> Result<Self> {
        // Resolve a linked config once so atomic replacement preserves the link.
        let path = path
            .canonicalize()
            .map_err(|e| Error::config(format!("cannot open Coolify config: {e}")))?;
        let dir = path
            .parent()
            .ok_or_else(|| Error::config("missing config directory"))?;
        // Lock a stable sibling: replacing the config changes its file
        // identity. The lock file stays, because deleting it would let two
        // writers lock different files.
        let lock = File::options()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(path.with_extension("json.lock"))
            .map_err(|e| Error::config(format!("cannot open config lock: {e}")))?;
        lock.lock()
            .map_err(|e| Error::config(format!("cannot lock config: {e}")))?;
        let mut cfg = Self::load(&path)?;
        cfg.select(Some(name))?;
        let mut changed = false;
        for row in &mut cfg.instances {
            let wanted = row.name == name;
            changed |= row.default != wanted;
            row.default = wanted;
        }
        if changed {
            let mut tmp = NamedTempFile::new_in(dir)
                .map_err(|e| Error::config(format!("cannot create private config file: {e}")))?;
            serde_json::to_writer_pretty(&mut tmp, &cfg)
                .map_err(|_| Error::config("cannot write config JSON"))?;
            tmp.write_all(b"\n")
                .and_then(|()| tmp.as_file().sync_all())
                .map_err(|e| Error::config(format!("cannot flush config: {e}")))?;
            tmp.persist(&path)
                .map_err(|e| Error::config(format!("cannot replace config: {}", e.error)))?;
        }
        Ok(cfg)
    }
}

/// Accepts only an HTTP(S) base URL with a host and no credentials, query, or
/// fragment, so the token goes only to the host that the user sees.
pub fn check_url(url: &str) -> Result<()> {
    let uri: ureq::http::Uri = url
        .parse()
        .map_err(|_| Error::config("invalid context URL"))?;
    if !matches!(uri.scheme_str(), Some("https" | "http"))
        || uri.host().is_none()
        || url.contains(['@', '?', '#', '\\'])
        || url.chars().any(char::is_control)
    {
        return Err(Error::config(
            "expected an HTTP(S) context URL without credentials, query, or fragment",
        ));
    }
    Ok(())
}

pub fn print(ui: Ui, rows: &[Summary], json: bool) {
    if json {
        println!(
            "{}",
            serde_json::to_string(rows).expect("contexts serialize to JSON")
        );
        return;
    }
    let cells: Vec<_> = rows
        .iter()
        .map(|row| {
            let default = match (ui.rich(), row.default) {
                (true, true) => style("●").green().to_string(),
                (true, false) => String::new(),
                (false, default) => default.to_string(),
            };
            vec![row.name.to_owned(), row.fqdn.to_owned(), default]
        })
        .collect();
    ui.table(&["NAME", "URL", "DEFAULT"], &cells);
}

use serde_json::{Value, json};
use std::{
    collections::HashSet,
    env,
    fs::File,
    io::Write,
    path::{Path, PathBuf},
};
use tempfile::NamedTempFile;

use crate::error::{Error, Result};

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
        .ok_or_else(|| Error::Config("cannot locate the Coolify config directory".into()))
}

pub struct Config(Value);

impl Config {
    pub fn load(path: &Path) -> Result<Self> {
        let file = File::open(path)
            .map_err(|e| Error::Config(format!("cannot open Coolify config: {e}")))?;
        let doc: Value = serde_json::from_reader(file)
            .map_err(|_| Error::Config("invalid config JSON".into()))?;
        let rows = doc["instances"]
            .as_array()
            .ok_or_else(|| Error::Config("expected an instances array".into()))?;
        let mut names = HashSet::new();
        for row in rows {
            let name = row["name"]
                .as_str()
                .ok_or_else(|| Error::Config("missing context name".into()))?;
            if name.trim().is_empty() || name.chars().any(char::is_control) || !names.insert(name) {
                return Err(Error::Config(
                    "empty, invalid, or duplicate context name".into(),
                ));
            }
            let host = row["fqdn"]
                .as_str()
                .ok_or_else(|| Error::Config("missing context URL".into()))?;
            let uri: ureq::http::Uri = host
                .parse()
                .map_err(|_| Error::Config("invalid context URL".into()))?;
            if !matches!(uri.scheme_str(), Some("https" | "http"))
                || uri.host().is_none()
                || host.contains(['@', '?', '#', '\\'])
                || host.chars().any(char::is_control)
            {
                return Err(Error::Config(
                    "expected an HTTP(S) context URL without credentials, query, or fragment"
                        .into(),
                ));
            }
            if row.get("default").is_some_and(|v| !v.is_boolean()) {
                return Err(Error::Config("invalid context default flag".into()));
            }
        }
        Ok(Self(doc))
    }

    pub fn rows(&self) -> &[Value] {
        self.0["instances"].as_array().expect("validated on load")
    }

    pub fn select(&self, name: Option<&str>) -> Result<&Value> {
        if let Some(name) = name {
            return self
                .rows()
                .iter()
                .find(|r| r["name"] == name)
                .ok_or_else(|| Error::Config(format!("context '{name}' not found")));
        }
        let mut defaults = self.rows().iter().filter(|r| r["default"] == true);
        let row = defaults
            .next()
            .ok_or_else(|| Error::Config("no default context configured".into()))?;
        if defaults.next().is_some() {
            return Err(Error::Config(
                "multiple default contexts; select one with context use".into(),
            ));
        }
        Ok(row)
    }

    pub fn switch(path: &Path, name: &str) -> Result<Value> {
        // Resolve a linked config once so atomic replacement preserves the link.
        let path = path
            .canonicalize()
            .map_err(|e| Error::Config(format!("cannot open Coolify config: {e}")))?;
        let dir = path
            .parent()
            .ok_or_else(|| Error::Config("missing config directory".into()))?;
        // Lock a stable sibling: replacing the config changes its file identity.
        let lock = File::options()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(path.with_extension("json.lock"))
            .map_err(|e| Error::Config(format!("cannot open config lock: {e}")))?;
        lock.lock()
            .map_err(|e| Error::Config(format!("cannot lock config: {e}")))?;
        let mut cfg = Self::load(&path)?;
        let mut selected = summary(cfg.select(Some(name))?);
        selected["default"] = Value::Bool(true);
        let mut changed = false;
        for row in cfg.0["instances"]
            .as_array_mut()
            .expect("validated on load")
        {
            let wanted = row["name"] == name;
            if wanted != (row["default"] == true) {
                row["default"] = Value::Bool(wanted);
                changed = true;
            }
        }
        if changed {
            let mut tmp = NamedTempFile::new_in(dir)
                .map_err(|e| Error::Config(format!("cannot create private config file: {e}")))?;
            serde_json::to_writer_pretty(&mut tmp, &cfg.0)
                .map_err(|_| Error::Config("cannot write config JSON".into()))?;
            tmp.write_all(b"\n")
                .and_then(|()| tmp.as_file().sync_all())
                .map_err(|e| Error::Config(format!("cannot flush config: {e}")))?;
            tmp.persist(&path)
                .map_err(|e| Error::Config(format!("cannot replace config: {}", e.error)))?;
        }
        Ok(selected)
    }
}

pub fn summary(row: &Value) -> Value {
    json!({"name": row["name"], "fqdn": row["fqdn"], "default": row["default"] == true})
}

pub fn print_rows(rows: &[Value], json: bool) {
    if json {
        println!("{}", Value::Array(rows.to_vec()));
    } else {
        println!("NAME\tURL\tDEFAULT");
        for row in rows {
            println!(
                "{}\t{}\t{}",
                row["name"].as_str().unwrap(),
                row["fqdn"].as_str().unwrap(),
                row["default"]
            );
        }
    }
}

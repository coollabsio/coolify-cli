//! The config file of the Go CLI (`~/.config/coolify/config.json`).
//!
//! Both CLIs share the file, so a write keeps every field this CLI does not
//! know, and writes `default` only when it is true, like Go's `omitempty`.

use crate::{
    error::{Error, Result},
    ui::Ui,
};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::{
    collections::HashSet,
    env,
    fs::{self, File},
    io::{self, Write},
    path::{Path, PathBuf},
};
use tempfile::NamedTempFile;

/// The file that names the context of a folder and of the folders in it
/// (`{"context": "production"}`). `deploy FOLDER` writes it too.
pub const FOLDER_FILE: &str = ".coolify.json";

/// The context that the nearest `.coolify.json` names, from `dir` up, and
/// the path of that file. The nearest file wins, also when it names no
/// context. A file that the CLI can't read is an error: a silent fallback
/// could send a command to the wrong Coolify.
pub fn folder_context(dir: &Path) -> Result<Option<(PathBuf, String)>> {
    use std::io::Read;
    let Some(path) = dir
        .ancestors()
        .map(|dir| dir.join(FOLDER_FILE))
        .find(|path| path.is_file())
    else {
        return Ok(None);
    };
    let unreadable = |cause: String| {
        Error::config(format!("Couldn't read {}.", path.display()))
            .hint("It names the context of this folder: fix it, or remove it.")
            .cause(cause)
    };
    let mut text = String::new();
    File::open(&path)
        .and_then(|file| file.take(1 << 16).read_to_string(&mut text))
        .map_err(|e| unreadable(e.to_string()))?;
    let value: Value = serde_json::from_str(&text).map_err(|e| unreadable(e.to_string()))?;
    match value.get("context") {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(name)) if !name.trim().is_empty() => Ok(Some((path, name.clone()))),
        Some(_) => Err(unreadable(
            "\"context\" isn't the name of a context.".to_owned(),
        )),
    }
}

pub fn path() -> Result<PathBuf> {
    #[cfg(windows)]
    let base = env::var_os("APPDATA").map(PathBuf::from).or_else(|| {
        env::var_os("USERPROFILE").map(|p| PathBuf::from(p).join("AppData").join("Roaming"))
    });
    #[cfg(not(windows))]
    let base = env::var_os("HOME")
        .map(PathBuf::from)
        .map(|p| p.join(".config"));
    base.filter(|p| p.is_absolute())
        // One part at a time: Windows paths then have only `\`.
        .map(|p| p.join("coolify").join("config.json"))
        .ok_or_else(|| {
            let variable = if cfg!(windows) { "APPDATA" } else { "HOME" };
            Error::config("Can't find the Coolify config folder.").hint(format!(
                "Set {variable} to your home folder, or use COOLIFY_URL and COOLIFY_TOKEN."
            ))
        })
}

/// Opens a config file for reading. Only a regular file is read: a pipe
/// or a device in its place would make every command wait without end.
pub fn open(path: &Path) -> io::Result<File> {
    if !fs::metadata(path)?.is_file() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "it isn't a regular file",
        ));
    }
    File::open(path)
}

/// One saved Coolify instance. There is no `Debug`, so the token cannot be
/// printed by accident.
#[derive(Clone, Deserialize, Serialize)]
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

impl Instance {
    pub fn new(name: String, fqdn: String, token: String) -> Self {
        Self {
            name,
            fqdn,
            token: Some(token),
            default: false,
            extra: Map::new(),
        }
    }
}

/// New values for a context; `None` keeps the old one.
pub struct Edit {
    pub name: Option<String>,
    pub url: Option<String>,
    pub token: Option<String>,
    /// The address that the new token was checked against. The check runs
    /// before the config is locked, so another command can change the
    /// address of the context in that time. The token is then not saved:
    /// it would be sent to an address that it was not checked for.
    pub checked_at: Option<String>,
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
        let file = open(path).map_err(|e| {
            if e.kind() == io::ErrorKind::NotFound {
                Error::config(format!("No contexts yet (nothing at {}).", path.display()))
                    .hint("Add one with coolify context add.")
            } else if e.kind() == io::ErrorKind::InvalidInput {
                Error::config(format!("{} isn't a regular file.", path.display()))
                    .hint("Move it away, then add your contexts again.")
            } else {
                Error::config(format!("Couldn't open {}.", path.display())).cause(e.to_string())
            }
        })?;
        // serde_json messages can quote values, such as a misplaced token.
        // Report only the position of the problem.
        let cfg: Self = serde_json::from_reader(io::BufReader::new(file)).map_err(|e| {
            Error::config(format!(
                "{} isn't a valid Coolify config ({:?} error at line {}, column {}).",
                path.display(),
                e.classify(),
                e.line(),
                e.column()
            ))
            .hint("Fix the file, or move it away and add your contexts again.")
        })?;
        // One bad context stops every command, so the error says which
        // file and which context to fix.
        let broken = |problem: String| {
            Error::config(format!("{}: {problem}", path.display()))
                .hint("Fix that context in the file, or delete it there.")
        };
        let mut names = HashSet::new();
        for (index, row) in cfg.instances.iter().enumerate() {
            if check_name(&row.name).is_err() {
                return Err(broken(format!(
                    "context {} has a name that can't be used.",
                    index + 1
                )));
            }
            if !names.insert(&row.name) {
                return Err(broken(format!("two contexts are called {}.", row.name)));
            }
            if check_url(&row.fqdn).is_err() {
                return Err(broken(format!(
                    "the address of context {} isn't an http:// or https:// URL.",
                    row.name
                )));
            }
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
                    Error::config(format!("There's no context called {name}."))
                        .hint("See them all with coolify context list.")
                });
        }
        let mut defaults = self.instances.iter().filter(|r| r.default);
        let row = defaults.next().ok_or_else(|| {
            Error::config("No context is active.").hint("Pick one with coolify context use.")
        })?;
        if defaults.next().is_some() {
            return Err(Error::config("More than one context is marked active.")
                .hint("Pick one with coolify context use."));
        }
        Ok(row)
    }

    /// Loads the config, or an empty one if the file does not exist yet.
    fn load_or_empty(path: &Path) -> Result<Self> {
        match path.try_exists() {
            Ok(false) => Ok(Self {
                instances: Vec::new(),
                extra: Map::new(),
            }),
            _ => Self::load(path),
        }
    }

    /// Makes `name` the only default context.
    pub fn switch(path: &Path, name: &str) -> Result<Self> {
        Self::update(path, |cfg| {
            cfg.select(Some(name))?;
            let mut changed = false;
            for row in &mut cfg.instances {
                let wanted = row.name == name;
                changed |= row.default != wanted;
                row.default = wanted;
            }
            Ok(changed)
        })
    }

    /// Adds a context. It becomes the default when `make_default` is set or
    /// when there is no default yet.
    pub fn add(path: &Path, mut row: Instance, make_default: bool) -> Result<Self> {
        check_name(&row.name)?;
        check_url(&row.fqdn)?;
        Self::update(path, |cfg| {
            if cfg.instances.iter().any(|r| r.name == row.name) {
                return Err(
                    Error::config(format!("You already have one called {}.", row.name))
                        .hint("Pick another name."),
                );
            }
            row.default = make_default || !cfg.instances.iter().any(|r| r.default);
            if row.default {
                for other in &mut cfg.instances {
                    other.default = false;
                }
            }
            cfg.instances.push(row);
            Ok(true)
        })
    }

    /// Deletes a context. When it was the active one, the first context
    /// left becomes active, like the Go CLI does. Returns the name of that
    /// context.
    pub fn remove(path: &Path, name: &str) -> Result<Option<String>> {
        let mut active = None;
        Self::update(path, |cfg| {
            cfg.select(Some(name))?;
            cfg.instances.retain(|r| r.name != name);
            if !cfg.instances.iter().any(|r| r.default)
                && let Some(first) = cfg.instances.first_mut()
            {
                first.default = true;
                active = Some(first.name.clone());
            }
            Ok(true)
        })?;
        Ok(active)
    }

    /// Changes the name, address, or token of a context.
    pub fn edit(path: &Path, name: &str, edit: Edit) -> Result<Self> {
        if let Some(new) = &edit.name {
            check_name(new)?;
        }
        if let Some(url) = &edit.url {
            check_url(url)?;
        }
        Self::update(path, |cfg| {
            cfg.select(Some(name))?;
            if let Some(new) = edit.name.as_deref().filter(|new| *new != name)
                && cfg.instances.iter().any(|r| r.name == new)
            {
                return Err(Error::config(format!("You already have one called {new}."))
                    .hint("Pick another name."));
            }
            let row = cfg
                .instances
                .iter_mut()
                .find(|r| r.name == name)
                .expect("select found the context");
            if edit.checked_at.as_ref().is_some_and(|url| *url != row.fqdn) {
                return Err(Error::config(format!(
                    "The address of {name} changed while the token was checked."
                ))
                .hint("Nothing was saved. Run the command again."));
            }
            // A token belongs to one Coolify. A new host with the old token
            // would send the token to a server that it wasn't made for.
            if let Some(url) = &edit.url
                && edit.token.is_none()
                && !crate::api::host_of(url).eq_ignore_ascii_case(&crate::api::host_of(&row.fqdn))
            {
                return Err(Error::config(format!(
                    "{name} has a token for {}, not for {}.",
                    crate::api::host_of(&row.fqdn),
                    crate::api::host_of(url)
                ))
                .hint("Give the token of the new address too, with --token. Nothing was saved."));
            }
            if let Some(new) = edit.name {
                row.name = new;
            }
            if let Some(url) = edit.url {
                row.fqdn = url;
            }
            if let Some(token) = edit.token {
                row.token = Some(token);
            }
            Ok(true)
        })
    }

    /// Changes the config under a lock, and saves it atomically when
    /// `change` returns true.
    fn update(path: &Path, change: impl FnOnce(&mut Self) -> Result<bool>) -> Result<Self> {
        let (path, _lock) = lock(path)?;
        let mut cfg = Self::load_or_empty(&path)?;
        if change(&mut cfg)? {
            write_private(&path, &cfg)?;
        }
        Ok(cfg)
    }
}

/// Prepares a change of the JSON file at `path`: creates its folder,
/// resolves a link once (so the atomic replacement keeps the link), and
/// locks a sibling file until the returned lock is dropped.
pub fn lock(path: &Path) -> Result<(PathBuf, File)> {
    let dir = path
        .parent()
        .ok_or_else(|| Error::config("The config folder is missing."))?;
    create_private_dir(dir)?;
    let path = match path.try_exists() {
        Ok(true) => path.canonicalize().map_err(|e| {
            Error::config(format!("Couldn't open {}.", path.display())).cause(e.to_string())
        })?,
        _ => path.to_owned(),
    };
    // Lock a stable sibling: replacing the file changes its identity. The
    // lock file stays, because deleting it would let two writers lock
    // different files.
    let lock = File::options()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(path.with_extension("json.lock"))
        .map_err(|e| Error::config("Couldn't open the config lock file.").cause(e.to_string()))?;
    // Another coolify holds the lock only for a moment. A lock that stays
    // (a stopped process) must not make this one wait without end.
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    loop {
        match lock.try_lock() {
            Ok(()) => break,
            Err(fs::TryLockError::WouldBlock) if std::time::Instant::now() < deadline => {
                std::thread::sleep(std::time::Duration::from_millis(50));
            }
            Err(fs::TryLockError::WouldBlock) => {
                return Err(
                    Error::config("Another coolify command is changing the config.")
                        .hint("Try again when it is done."),
                );
            }
            Err(fs::TryLockError::Error(e)) => {
                return Err(Error::config("Couldn't lock the config.").cause(e.to_string()));
            }
        }
    }
    Ok((path, lock))
}

/// Writes `value` as JSON to `path` atomically: a temporary file in the
/// same folder, readable only by the user, replaces the old file.
pub fn write_private(path: &Path, value: &impl Serialize) -> Result<()> {
    let dir = path
        .parent()
        .ok_or_else(|| Error::config("The config folder is missing."))?;
    create_private_dir(dir)?;
    let mut tmp = NamedTempFile::new_in(dir)
        .map_err(|e| Error::config("Couldn't create the config file.").cause(e.to_string()))?;
    serde_json::to_writer_pretty(&mut tmp, value)
        .map_err(|_| Error::config("Couldn't write the config."))?;
    tmp.write_all(b"\n")
        .and_then(|()| tmp.as_file().sync_all())
        .map_err(|e| Error::config("Couldn't save the config.").cause(e.to_string()))?;
    // Windows refuses to replace a file while another program has it open:
    // a second `coolify` that reads it, or a virus scanner. That lasts
    // milliseconds, so try again for up to a second.
    let mut tries = 0;
    loop {
        match tmp.persist(path) {
            Ok(_) => return Ok(()),
            Err(e)
                if cfg!(windows)
                    && e.error.kind() == io::ErrorKind::PermissionDenied
                    && tries < 50 =>
            {
                tries += 1;
                tmp = e.file;
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
            Err(e) => {
                return Err(
                    Error::config("Couldn't replace the config file.").cause(e.error.to_string())
                );
            }
        }
    }
}

/// Creates the config folder, readable only by the user on Unix.
fn create_private_dir(dir: &Path) -> Result<()> {
    let mut builder = fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    builder.create(dir).map_err(|e| {
        Error::config(format!("Couldn't create {}.", dir.display())).cause(e.to_string())
    })
}

/// A context name must be visible text without control characters.
pub fn check_name(name: &str) -> Result<()> {
    if name.trim().is_empty() || name.chars().any(char::is_control) {
        return Err(Error::config("A context name needs some visible text."));
    }
    Ok(())
}

/// Accepts only an HTTP(S) base URL with a host and no credentials, query, or
/// fragment, so the token goes only to the host that the user sees.
pub fn check_url(url: &str) -> Result<()> {
    let uri: ureq::http::Uri = url
        .parse()
        .map_err(|_| Error::config("That doesn't look like a URL."))?;
    // `host:8000x` parses, but the port is dropped: the request would go
    // to the default port.
    let bad_port = uri.authority().is_some_and(|authority| {
        let after_host = &authority.as_str()[uri.host().map_or(0, str::len)..];
        !after_host.is_empty() && uri.port_u16().is_none_or(|port| port == 0)
    });
    if !matches!(uri.scheme_str(), Some("https" | "http"))
        || uri.host().is_none()
        || bad_port
        || url.contains(['@', '?', '#', '\\'])
        || url.chars().any(char::is_control)
    {
        return Err(Error::config("That doesn't look like a Coolify address.")
            .hint("Use just the address, like https://coolify.example.com."));
    }
    Ok(())
}

pub fn print(ui: Ui, rows: &[Summary], json: bool) {
    if json {
        outln!(
            "{}",
            serde_json::to_string(rows).expect("contexts serialize to JSON")
        );
        return;
    }
    let cells: Vec<_> = rows
        .iter()
        .map(|row| {
            let default = match (ui.rich(), row.default) {
                (true, true) => "active".to_owned(),
                (true, false) => String::new(),
                (false, default) => default.to_string(),
            };
            vec![row.name.to_owned(), row.fqdn.to_owned(), default]
        })
        .collect();
    let header: &[&str] = if ui.rich() {
        &["NAME", "URL", ""]
    } else {
        &["NAME", "URL", "DEFAULT"]
    };
    ui.table(header, &cells);
}

#[cfg(test)]
mod tests {
    use super::check_url;

    #[test]
    fn urls_need_a_real_port() {
        for good in [
            "https://a.example",
            "http://127.0.0.1:8000",
            "https://[::1]:8443",
            "https://a.example:443/",
        ] {
            assert!(check_url(good).is_ok(), "{good}");
        }
        // A port that isn't a number would be dropped, and the request
        // would go to the default port.
        for bad in [
            "http://127.0.0.1:8000x",
            "http://a.example:",
            "http://a.example:0x10",
            "http://a.example:0",
            "http://a.example:99999",
        ] {
            assert!(check_url(bad).is_err(), "{bad}");
        }
    }
}

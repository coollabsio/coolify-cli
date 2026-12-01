//! CLI preferences, such as the style. They live in `cli.json` next to the
//! shared `config.json`, because the Go CLI drops fields that it does not
//! know when it saves `config.json`.

use crate::{
    config,
    error::{Error, Result},
    ui::Style,
};
use serde::Deserialize;
use serde_json::{Map, Value};
use std::{
    io::{self, Read},
    path::{Path, PathBuf},
};

#[derive(Deserialize)]
struct Prefs {
    #[serde(default)]
    style: Option<String>,
}

pub fn path() -> Result<PathBuf> {
    Ok(config::path()?.with_file_name("cli.json"))
}

fn read(path: &Path) -> io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    config::open(path)?.read_to_end(&mut bytes)?;
    Ok(bytes)
}

fn load() -> Option<Prefs> {
    let bytes = read(&path().ok()?).ok()?;
    serde_json::from_slice(&bytes).ok()
}

/// The saved style. A missing or broken file means that none is saved.
pub fn saved_style() -> Option<Style> {
    Style::parse(load()?.style.as_deref()?)
}

/// Saves the style and keeps every other field, also ones of a newer
/// version. A file that isn't a JSON object stays as it is.
pub fn save_style(style: Style) -> Result<()> {
    let (path, _lock) = config::lock(&path()?)?;
    let mut doc = match read(&path) {
        Ok(bytes) => match serde_json::from_slice::<Value>(&bytes) {
            Ok(Value::Object(doc)) => doc,
            _ => {
                return Err(Error::config(format!(
                    "{} isn't a JSON object, so the style wasn't saved.",
                    path.display()
                ))
                .hint("Fix or delete the file, then try again."));
            }
        },
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Map::new(),
        Err(e) => {
            return Err(
                Error::config(format!("Couldn't read {}.", path.display())).cause(e.to_string())
            );
        }
    };
    doc.insert("style".to_owned(), Value::String(style.name().to_owned()));
    config::write_private(&path, &doc)
}

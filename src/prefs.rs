//! CLI preferences, such as the style. They live in `cli.json` next to the
//! shared `config.json`, because the Go CLI drops fields that it does not
//! know when it saves `config.json`.

use crate::{config, error::Result, ui::Style};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::{fs, path::PathBuf};

#[derive(Default, Deserialize, Serialize)]
struct Prefs {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    style: Option<String>,
    /// Fields of newer versions, kept as they are.
    #[serde(flatten)]
    extra: Map<String, Value>,
}

pub fn path() -> Result<PathBuf> {
    Ok(config::path()?.with_file_name("cli.json"))
}

fn load() -> Option<Prefs> {
    let bytes = fs::read(path().ok()?).ok()?;
    serde_json::from_slice(&bytes).ok()
}

/// The saved style. A missing or broken file means that none is saved.
pub fn saved_style() -> Option<Style> {
    Style::parse(load()?.style.as_deref()?)
}

pub fn save_style(style: Style) -> Result<()> {
    let mut prefs = load().unwrap_or_default();
    prefs.style = Some(style.name().to_owned());
    config::write_private(&path()?, &prefs)
}

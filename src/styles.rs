//! `coolify style`: choose how the CLI looks at a terminal.

use crate::{
    error::{Error, Result},
    prefs,
    ui::{Face, Style, Ui, prompt::Session, style},
};
use serde_json::json;
use std::env;

/// Where the style in use comes from.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Source {
    Flag,
    Env,
    Saved,
    Default,
}

impl Source {
    fn name(self) -> &'static str {
        match self {
            Self::Flag => "flag",
            Self::Env => "env",
            Self::Saved => "saved",
            Self::Default => "default",
        }
    }
}

fn names() -> String {
    Style::ALL.map(Style::name).join(", ")
}

/// The style in use, where it comes from, and the warning for an unknown
/// `COOLIFY_STYLE`, if any.
#[derive(Clone, Copy)]
pub struct Current {
    pub style: Style,
    pub source: Source,
}

/// Precedence: `--style`, then `COOLIFY_STYLE`, then the saved style, then
/// the default. An unknown `COOLIFY_STYLE` is ignored with a warning: the
/// look must never stop a command from working.
pub fn resolve(flag: Option<Style>) -> (Current, Option<Error>) {
    if let Some(style) = flag {
        return (
            Current {
                style,
                source: Source::Flag,
            },
            None,
        );
    }
    let mut warning = None;
    if let Ok(value) = env::var("COOLIFY_STYLE")
        && !value.trim().is_empty()
    {
        match Style::parse(&value) {
            Some(style) => {
                return (
                    Current {
                        style,
                        source: Source::Env,
                    },
                    None,
                );
            }
            None => {
                warning = Some(
                    Error::config(format!(
                        "COOLIFY_STYLE is set to an unknown style: {}, so it is ignored.",
                        value.trim()
                    ))
                    .hint(format!("Use one of: {}.", names())),
                );
            }
        }
    }
    let current = prefs::saved_style().map_or(
        Current {
            style: Style::default(),
            source: Source::Default,
        },
        |style| Current {
            style,
            source: Source::Saved,
        },
    );
    (current, warning)
}

/// Shows, lists, or sets the style. Without a name at a terminal, it opens
/// a picker with a live preview.
pub fn run(
    ui: Ui,
    json: bool,
    name: Option<Style>,
    list: bool,
    current: Current,
    warning: Option<&Error>,
) -> Result<()> {
    // The style command always reports an ignored COOLIFY_STYLE, so the
    // typo can be found; other commands warn only at a terminal.
    if let Some(warning) = warning
        && !ui.rich()
    {
        ui.warn(warning);
    }
    if list {
        print_list(ui, json, current.style);
        return Ok(());
    }
    let chosen = match name {
        Some(style) => style,
        None if ui.can_prompt() => pick(ui, current.style)?,
        None => {
            print_current(ui, json, current);
            return Ok(());
        }
    };
    prefs::save_style(chosen)?;
    if json {
        outln!("{}", json!({ "style": chosen.name() }));
    } else if ui.rich() {
        // Answer in the new style, so the user sees it at once.
        let ui = ui.with_style(chosen);
        ui.say(Face::Happy, &format!("Style set to {}.", chosen.name()));
        if current.source == Source::Env {
            ui.note("COOLIFY_STYLE is set in this shell, so it still wins here.");
        }
        outln!();
    } else {
        outln!("Style set to {}.", chosen.name());
    }
    Ok(())
}

fn pick(ui: Ui, current: Style) -> Result<Style> {
    let items: Vec<(String, String)> = Style::ALL
        .iter()
        .map(|s| (s.name().to_owned(), s.about().to_owned()))
        .collect();
    let initial = Style::ALL.iter().position(|s| *s == current).unwrap_or(0);
    let preview = |i: usize| style::sample(Style::ALL[i], ui);
    let mut session = Session::start(ui)?;
    let index = session.select(
        "style",
        "Which style do you like?",
        &items,
        initial,
        Some(&preview),
    )?;
    Ok(Style::ALL[index])
}

fn print_current(ui: Ui, json: bool, Current { style, source }: Current) {
    if json {
        outln!(
            "{}",
            json!({ "style": style.name(), "source": source.name() })
        );
    } else if ui.rich() {
        ui.say(
            Face::Idle,
            &format!("You're using the {} style.", style.name()),
        );
        ui.note("Change it with coolify style <name>, or see them all with coolify style --list.");
    } else {
        outln!("{}", style.name());
    }
}

fn print_list(ui: Ui, json: bool, current: Style) {
    if json {
        let rows: Vec<_> = Style::ALL
            .iter()
            .map(
                |s| json!({ "name": s.name(), "description": s.about(), "current": *s == current }),
            )
            .collect();
        outln!("{}", serde_json::Value::Array(rows));
        return;
    }
    let rows: Vec<Vec<String>> = Style::ALL
        .iter()
        .map(|s| {
            let mark = match (ui.rich(), *s == current) {
                (true, true) => "current".to_owned(),
                (true, false) => String::new(),
                (false, current) => current.to_string(),
            };
            vec![s.name().to_owned(), s.about().to_owned(), mark]
        })
        .collect();
    if ui.rich() {
        ui.say(Face::Idle, "Pick one with coolify style <name>.");
        ui.table(&["NAME", "DESCRIPTION", ""], &rows);
        outln!();
    } else {
        ui.table(&["NAME", "DESCRIPTION", "CURRENT"], &rows);
    }
}

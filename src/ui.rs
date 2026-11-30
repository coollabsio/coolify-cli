//! Terminal output.
//!
//! Rich output (the Coolify look from `theme`, spinners, prompts) is only for
//! a person at a terminal. Pipes, files, CI, `TERM=dumb`, and `--format json`
//! get plain output that stays stable for scripts and agents. Decoration goes
//! to stderr; stdout carries only data. `console` turns colors off for
//! `NO_COLOR` and `CLICOLOR=0`.

use crate::{
    error::{Error, Kind, Result},
    theme::{self, Badge, CHECK, INDENT},
};
use console::{Alignment, measure_text_width, pad_str, style};
use std::{env, io::IsTerminal};

#[derive(Clone, Copy)]
pub struct Ui {
    rich: bool,
    interactive: bool,
    verbose: bool,
    errors: ErrorStyle,
}

/// How errors print on stderr.
#[derive(Clone, Copy, PartialEq, Eq)]
enum ErrorStyle {
    /// One JSON line, for `--format json`.
    Json,
    /// An error badge, colors, and the hint under it: stderr is a terminal.
    Styled,
    /// `error:` and `hint:` lines.
    Plain,
}

impl Ui {
    pub fn new(json: bool, verbose: bool) -> Self {
        let off = |name| env::var(name).is_ok_and(|v| !v.is_empty() && v != "0" && v != "false");
        let plain_env = off("CI") || env::var("TERM").is_ok_and(|t| t == "dumb");
        let stderr = std::io::stderr().is_terminal();
        let ui = Self {
            rich: !json && !plain_env && stderr && std::io::stdout().is_terminal(),
            interactive: !plain_env && stderr && std::io::stdin().is_terminal(),
            verbose,
            errors: if json {
                ErrorStyle::Json
            } else if !plain_env && stderr {
                ErrorStyle::Styled
            } else {
                ErrorStyle::Plain
            },
        };
        if ui.rich || ui.interactive {
            cliclack::set_theme(theme::CoolifyTheme);
        }
        ui
    }

    /// A person can answer prompts: stdin and stderr are terminals.
    pub fn interactive(self) -> bool {
        self.interactive
    }

    pub fn rich(self) -> bool {
        self.rich
    }

    /// The ` coolify ` badge line that starts a rich command.
    pub fn header(self, subtitle: &str) {
        if self.rich || self.interactive {
            eprintln!("{}", theme::header(subtitle));
        }
    }

    /// Prints rows on stdout: aligned columns when rich, else the stable
    /// tab-separated format with a header line.
    pub fn table(self, header: &[&str], rows: &[Vec<String>]) {
        print!("{}", render_table(header, rows, self.rich));
    }

    /// Shows a spinner on stderr while `work` runs. Rich only.
    pub fn spin<T>(self, message: &str, work: impl FnOnce() -> Result<T>) -> Result<T> {
        if !self.rich {
            return work();
        }
        let spinner = cliclack::spinner();
        spinner.start(message);
        let result = work();
        spinner.clear();
        result
    }

    /// Confirms a finished action on stderr. Rich only: plain output prints
    /// the changed data on stdout instead.
    pub fn success(self, message: &str) {
        if self.rich {
            eprintln!(
                "{INDENT}{} {message}\n",
                style(CHECK).for_stderr().green().bold()
            );
        }
    }

    /// A rounded card with key and value rows on stderr. Rich only.
    pub fn card(self, title: &str, rows: &[(&str, String)]) {
        if self.rich {
            eprint!("{}", theme::card(title, rows));
        }
    }

    /// Suggests the next command on stderr. Rich only.
    pub fn next(self, command: &str) {
        if self.rich {
            eprintln!(
                "\n{} {}\n",
                theme::label("next", Badge::Done),
                theme::accent().apply_to(command)
            );
        }
    }

    /// Prints an error and its next step on stderr in the right format.
    pub fn error(self, error: &Error) {
        match self.errors {
            ErrorStyle::Json => eprintln!("{}", error.to_json(self.verbose)),
            // The prompt already shows "Cancelled." in its footer.
            ErrorStyle::Styled if error.kind() == Kind::Cancelled => {}
            ErrorStyle::Styled => {
                eprintln!(
                    "\n{} {}",
                    theme::label("error", Badge::Error),
                    style(error).for_stderr().bold()
                );
                if let Some(hint) = error.next_step() {
                    eprintln!("{INDENT}{}", theme::dim().apply_to(hint));
                }
                if let (true, Some(cause)) = (self.verbose, error.raw_cause()) {
                    eprintln!(
                        "{INDENT}{}",
                        theme::dim().apply_to(format!("cause: {cause}"))
                    );
                }
                eprintln!();
            }
            ErrorStyle::Plain => {
                eprintln!("error: {error}");
                if let Some(hint) = error.next_step() {
                    eprintln!("hint: {hint}");
                }
                if let (true, Some(cause)) = (self.verbose, error.raw_cause()) {
                    eprintln!("cause: {cause}");
                }
            }
        }
    }
}

/// Maps an interrupted prompt (Ctrl-C or Esc) to a cancelled error.
pub fn answer<T>(result: std::io::Result<T>) -> Result<T> {
    result.map_err(|e| match e.kind() {
        std::io::ErrorKind::Interrupted => Error::new(Kind::Cancelled, "cancelled"),
        _ => Error::config(format!("cannot read the answer: {e}")),
    })
}

/// Writes a prompt as `label\tQuestion` for the label column of the theme.
pub fn ask(label: &str, question: &str) -> String {
    format!("{label}\t{question}")
}

fn render_table(header: &[&str], rows: &[Vec<String>], rich: bool) -> String {
    let mut out = String::new();
    if !rich {
        out.push_str(&header.join("\t"));
        out.push('\n');
        for row in rows {
            out.push_str(&row.join("\t"));
            out.push('\n');
        }
        return out;
    }
    let widths: Vec<usize> = (0..header.len())
        .map(|i| {
            rows.iter()
                .map(|row| measure_text_width(&row[i]))
                .chain([header[i].len()])
                .max()
                .unwrap_or(0)
        })
        .collect();
    let line = |cells: Vec<String>| {
        let last = cells.len() - 1;
        let mut text = cells
            .iter()
            .enumerate()
            .map(|(i, cell)| {
                if i == last {
                    cell.clone()
                } else {
                    pad_str(cell, widths[i], Alignment::Left, None).into_owned()
                }
            })
            .collect::<Vec<_>>()
            .join("   ");
        text.truncate(text.trim_end().len());
        format!("  {text}\n")
    };
    out.push_str(&line(
        header.iter().map(|h| style(h).dim().to_string()).collect(),
    ));
    for row in rows {
        out.push_str(&line(row.clone()));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::render_table;

    fn rows() -> Vec<Vec<String>> {
        vec![
            vec!["a".into(), "https://a.example".into(), "true".into()],
            vec!["longer".into(), "https://b".into(), "false".into()],
        ]
    }

    #[test]
    fn plain_table_is_tab_separated() {
        assert_eq!(
            render_table(&["NAME", "URL", "DEFAULT"], &rows(), false),
            "NAME\tURL\tDEFAULT\na\thttps://a.example\ttrue\nlonger\thttps://b\tfalse\n"
        );
    }

    #[test]
    fn rich_table_aligns_columns() {
        console::set_colors_enabled(false);
        assert_eq!(
            render_table(&["NAME", "URL", "DEFAULT"], &rows(), true),
            "  NAME     URL                 DEFAULT\n\
             \x20 a        https://a.example   true\n\
             \x20 longer   https://b           false\n"
        );
    }
}

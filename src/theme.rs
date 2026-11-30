//! The Coolify look for rich terminal output: a purple badge header, a label
//! column with a badge per step, and answers and status lines that line up
//! in one column.
//!
//! ```text
//!  coolify  v0.1.0 · Add a context
//!
//!     name  What should we call this instance?
//!           prod
//!
//!      url  Where does Coolify run?
//!           https://coolify.example.com
//! ```

use cliclack::{StringCursor, Theme, ThemeState};
use console::{Color, Emoji, Style, StyledObject, measure_text_width, style};
use std::fmt::Write;

/// Width of the label column, badge included.
pub const LABEL_WIDTH: usize = 9;
/// Answers, status lines, and lists start here: the label column and a space.
pub const INDENT: &str = "          ";

pub const CHECK: Emoji = Emoji("✓", "v");
pub const CROSS: Emoji = Emoji("✗", "x");
pub const DOT: Emoji = Emoji("●", "*");
pub const RING: Emoji = Emoji("○", "o");
const WARN: Emoji = Emoji("▲", "!");

/// Coolify purple (`coollabs` in Coolify's CSS, #6B16ED) as a background.
/// Uses true color only where the terminal says it supports it.
fn purple() -> Color {
    if console::true_colors_enabled_stderr() {
        Color::TrueColor(107, 22, 237)
    } else {
        Color::Color256(57)
    }
}

/// A strong red for the error badge. The terminal's own red is pink in many
/// themes, which makes white text hard to read.
fn red() -> Color {
    if console::true_colors_enabled_stderr() {
        Color::TrueColor(220, 38, 38)
    } else {
        Color::Color256(160)
    }
}

/// A lighter purple for text, readable on dark and light backgrounds.
pub fn accent() -> Style {
    let color = if console::true_colors_enabled_stderr() {
        Color::TrueColor(159, 107, 255)
    } else {
        Color::Color256(135)
    };
    Style::new().for_stderr().fg(color)
}

pub fn dim() -> Style {
    Style::new().for_stderr().dim()
}

/// A label badge, right-aligned in the label column, for example `  name `.
/// `active` badges are white on purple; finished ones are purple text.
pub fn label(text: &str, kind: Badge) -> String {
    let badge = format!(" {text} ");
    let styled = match kind {
        Badge::Active => Style::new()
            .for_stderr()
            .bg(purple())
            .white()
            .bold()
            .apply_to(&badge),
        Badge::Done => accent().apply_to(&badge),
        Badge::Error => Style::new()
            .for_stderr()
            .bg(red())
            .white()
            .bold()
            .apply_to(&badge),
        Badge::Muted => dim().apply_to(&badge),
    };
    let pad = LABEL_WIDTH.saturating_sub(measure_text_width(&badge));
    format!("{}{styled}", " ".repeat(pad))
}

#[derive(Clone, Copy)]
pub enum Badge {
    Active,
    Done,
    Error,
    Muted,
}

/// The header line: ` coolify ` on purple, then a dim subtitle.
pub fn header(subtitle: &str) -> String {
    let brand = Style::new()
        .for_stderr()
        .bg(purple())
        .white()
        .bold()
        .apply_to(" coolify ");
    format!("\n{brand}  {}\n", dim().apply_to(subtitle))
}

/// A rounded card with a title and aligned key and value rows.
pub fn card(title: &str, rows: &[(&str, String)]) -> String {
    let key_width = rows.iter().map(|(k, _)| k.len()).max().unwrap_or(0);
    let lines: Vec<String> = rows
        .iter()
        .map(|(key, value)| format!("{}  {value}", dim().apply_to(format!("{key:<key_width$}"))))
        .collect();
    // Inner width: the widest row or the title, with two spaces each side.
    let inner = lines
        .iter()
        .map(|l| measure_text_width(l))
        .chain([measure_text_width(title) + 1])
        .max()
        .unwrap_or(0)
        + 4;
    let bar = |s: String| dim().apply_to(s);
    let mut out = String::new();
    let _ = writeln!(
        out,
        " {}{}{}",
        bar("╭─ ".into()),
        style(title).for_stderr().bold(),
        bar(format!(
            " {}╮",
            "─".repeat(inner - 3 - measure_text_width(title))
        ))
    );
    for line in &lines {
        let fill = inner - 2 - measure_text_width(line);
        let _ = writeln!(
            out,
            " {}  {line}{}{}",
            bar("│".into()),
            " ".repeat(fill),
            bar("│".into())
        );
    }
    let _ = writeln!(out, " {}", bar(format!("╰{}╯", "─".repeat(inner))));
    out
}

/// Splits a prompt written as `label\tQuestion`.
fn split(prompt: &str) -> (&str, &str) {
    prompt.split_once('\t').unwrap_or(("", prompt))
}

pub struct CoolifyTheme;

impl CoolifyTheme {
    fn styled<'a>(state: &ThemeState, text: &'a str) -> StyledObject<&'a str> {
        match state {
            ThemeState::Submit | ThemeState::Cancel => dim().apply_to(text),
            _ => Style::new().for_stderr().apply_to(text),
        }
    }

    fn indent_lines(text: &str) -> String {
        text.lines()
            .fold(String::new(), |acc, line| format!("{acc}{INDENT}{line}\n"))
    }
}

impl Theme for CoolifyTheme {
    fn format_intro(&self, title: &str) -> String {
        format!("{title}\n")
    }

    fn format_outro(&self, message: &str) -> String {
        format!("{message}\n")
    }

    fn format_outro_cancel(&self, message: &str) -> String {
        format!("{INDENT}{}\n", style(message).for_stderr().red())
    }

    fn format_header(&self, state: &ThemeState, prompt: &str) -> String {
        let (text, question) = split(prompt);
        let badge = match state {
            ThemeState::Active => Badge::Active,
            ThemeState::Error(_) => Badge::Error,
            ThemeState::Submit => Badge::Done,
            ThemeState::Cancel => Badge::Muted,
        };
        let question = match state {
            ThemeState::Active | ThemeState::Error(_) => {
                style(question).for_stderr().bold().to_string()
            }
            _ => question.to_owned(),
        };
        format!("{} {question}\n", label(text, badge))
    }

    fn format_footer_with_message(&self, state: &ThemeState, _message: &str) -> String {
        match state {
            ThemeState::Error(err) => format!(
                "{INDENT}{}\n",
                style(format!("{WARN} {err}")).for_stderr().yellow()
            ),
            ThemeState::Cancel => format!("{INDENT}{}\n\n", dim().apply_to("Cancelled.")),
            _ => "\n".into(),
        }
    }

    fn format_input(&self, state: &ThemeState, cursor: &StringCursor) -> String {
        let text = match state {
            ThemeState::Active | ThemeState::Error(_) => {
                self.cursor_with_style(cursor, &Style::new().for_stderr())
            }
            _ => Self::styled(state, &cursor.to_string()).to_string(),
        };
        Self::indent_lines(&text)
    }

    fn format_placeholder(&self, state: &ThemeState, cursor: &StringCursor) -> String {
        let text = match state {
            ThemeState::Active | ThemeState::Error(_) => self.cursor_with_style(cursor, &dim()),
            ThemeState::Cancel => String::new(),
            ThemeState::Submit => dim().apply_to(cursor.to_string()).to_string(),
        };
        Self::indent_lines(&text)
    }

    fn password_mask(&self) -> char {
        '•'
    }

    fn format_select_item(
        &self,
        state: &ThemeState,
        selected: bool,
        label: &str,
        hint: &str,
    ) -> String {
        match state {
            ThemeState::Cancel | ThemeState::Submit if !selected => String::new(),
            ThemeState::Cancel | ThemeState::Submit => {
                format!("{INDENT}{}\n", dim().apply_to(label))
            }
            _ if selected => format!(
                "{INDENT}{} {}  {}\n",
                accent().apply_to(DOT),
                style(label).for_stderr().bold(),
                dim().apply_to(hint)
            ),
            _ => format!(
                "{INDENT}{} {}  {}\n",
                dim().apply_to(RING),
                label,
                dim().apply_to(hint)
            ),
        }
    }

    fn format_confirm(&self, state: &ThemeState, confirm: bool) -> String {
        match state {
            ThemeState::Submit | ThemeState::Cancel => format!(
                "{INDENT}{}\n",
                dim().apply_to(if confirm { "Yes" } else { "No" })
            ),
            _ => {
                let item = |text: &str, on: bool| {
                    if on {
                        format!(
                            "{} {}",
                            accent().apply_to(DOT),
                            style(text).for_stderr().bold()
                        )
                    } else {
                        format!("{} {}", dim().apply_to(RING), dim().apply_to(text))
                    }
                };
                format!(
                    "{INDENT}{}  {}\n",
                    item("Yes", confirm),
                    item("No", !confirm)
                )
            }
        }
    }

    fn format_progress_start(&self, template: &str, _grouped: bool, _last: bool) -> String {
        format!("{INDENT}{{spinner:.magenta}} {template}")
    }

    fn format_progress_with_state(
        &self,
        msg: &str,
        _grouped: bool,
        _last: bool,
        state: &ThemeState,
    ) -> String {
        match state {
            ThemeState::Active => msg.to_owned(),
            ThemeState::Submit => format!(
                "{INDENT}{} {msg}\n",
                style(CHECK).for_stderr().green().bold()
            ),
            _ => format!("{INDENT}{} {msg}\n", style(CROSS).for_stderr().red().bold()),
        }
    }

    fn format_log(&self, text: &str, symbol: &str) -> String {
        format!("{INDENT}{symbol} {text}\n\n")
    }

    fn info_symbol(&self) -> String {
        accent().apply_to(DOT).to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::{Badge, card, label};

    #[test]
    fn labels_are_right_aligned() {
        console::set_colors_enabled_stderr(false);
        assert_eq!(label("name", Badge::Active), "    name ");
        assert_eq!(label("default", Badge::Done), " default ");
    }

    #[test]
    fn card_lines_have_equal_width() {
        console::set_colors_enabled_stderr(false);
        let out = card(
            "prod",
            &[
                ("URL", "https://coolify.example.com".into()),
                ("Default", "yes".into()),
            ],
        );
        let widths: Vec<usize> = out.lines().map(console::measure_text_width).collect();
        assert!(widths.windows(2).all(|w| w[0] == w[1]), "{out}");
        assert!(out.starts_with(" ╭─ prod "), "{out}");
    }
}

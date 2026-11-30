//! Colors and links. Color belongs to the mascot and the input arrow; all
//! other text is bright or dim.

use std::{env, sync::OnceLock};
use unicode_width::UnicodeWidthStr;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tone {
    /// #a78bfa: the mascot, the `›` arrow, the cursor.
    Purple,
    /// #fafafa: the mascot's message and what the user types.
    Bright,
    /// #5f5f6b: questions, hints, collapsed answers.
    Dim,
    /// #fb7185: the problem face and the arrow of a field with an error.
    Rose,
    /// #c4b5fd, underlined: links.
    Link,
    /// #4ade80: the check mark of a finished task.
    Green,
}

/// A step label in the label column, like `  token `.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Badge {
    /// White on violet: the question being asked.
    Active,
    /// Purple text: an answered question.
    Done,
    /// White on rose: an answer that needs fixing.
    Error,
}

/// The label column: badges are right-aligned in these cells, and step
/// content starts one cell after it.
pub const LABEL_WIDTH: usize = 9;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Colors {
    Off,
    Ansi256,
    TrueColor,
}

struct Settings {
    colors: Colors,
    /// OSC 8 links: only on a terminal, because the escape codes would
    /// show up in a file or pipe.
    links: bool,
}

static SETTINGS: OnceLock<Settings> = OnceLock::new();

fn on(name: &str) -> bool {
    env::var(name).is_ok_and(|v| !v.is_empty() && v != "0" && v != "false")
}

/// Decides colors once at startup. Rich output gets colors unless
/// `NO_COLOR` is set; plain output gets them only with `CLICOLOR_FORCE`.
pub fn init(rich: bool) {
    let no_color = env::var_os("NO_COLOR").is_some_and(|v| !v.is_empty());
    let truecolor = matches!(env::var("COLORTERM").as_deref(), Ok("truecolor" | "24bit"))
        || env::var_os("WT_SESSION").is_some();
    let colors = match (rich || on("CLICOLOR_FORCE"), no_color, truecolor) {
        (true, false, true) => Colors::TrueColor,
        (true, false, false) => Colors::Ansi256,
        _ => Colors::Off,
    };
    let _ = SETTINGS.set(Settings {
        colors,
        links: rich,
    });
}

fn settings() -> &'static Settings {
    SETTINGS.get_or_init(|| Settings {
        colors: Colors::Off,
        links: false,
    })
}

fn rgb(tone: Tone) -> ((u8, u8, u8), u8) {
    match tone {
        Tone::Purple => ((167, 139, 250), 141),
        Tone::Bright => ((250, 250, 250), 255),
        Tone::Dim => ((95, 95, 107), 59),
        Tone::Rose => ((251, 113, 133), 204),
        Tone::Link => ((196, 181, 253), 183),
        Tone::Green => ((74, 222, 128), 114),
    }
}

fn color(rgb: (u8, u8, u8), n: u8, layer: u8) -> Option<String> {
    let (r, g, b) = rgb;
    match settings().colors {
        Colors::Off => None,
        Colors::TrueColor => Some(format!("{layer}8;2;{r};{g};{b}")),
        Colors::Ansi256 => Some(format!("{layer}8;5;{n}")),
    }
}

/// Bold and colored, for names like the `coolify` next to the mascot.
pub fn strong(text: &str, tone: Tone) -> String {
    let (rgb, n) = rgb(tone);
    match color(rgb, n, 3) {
        Some(fg) => format!("\x1b[1;{fg}m{text}\x1b[0m"),
        None => text.to_owned(),
    }
}

/// Bold text on a colored background, without padding: `[ERROR]` on
/// rose, or a done tag in purple text.
pub fn flag(text: &str, kind: Badge) -> String {
    let fg = color((250, 250, 250), 255, 3);
    let bg = match kind {
        Badge::Active => color((124, 58, 237), 92, 4),
        Badge::Error => color((225, 29, 72), 161, 4),
        Badge::Done => return paint(text, Tone::Purple),
    };
    match (bg, fg) {
        (Some(bg), Some(fg)) => format!("\x1b[1;{fg};{bg}m{text}\x1b[0m"),
        _ => text.to_owned(),
    }
}

/// White on violet, like a tag: ` Coolify `.
pub fn chip(text: &str) -> String {
    match (color((124, 58, 237), 92, 4), color((250, 250, 250), 255, 3)) {
        (Some(bg), Some(fg)) => format!("\x1b[1;{fg};{bg}m {text} \x1b[0m"),
        _ => format!(" {text} "),
    }
}

/// A step label, right-aligned in the label column and followed by one
/// space, so the step text starts right after it.
pub fn badge(text: &str, kind: Badge) -> String {
    let cell = format!(" {text} ");
    let pad = " ".repeat(LABEL_WIDTH.saturating_sub(cell.width()));
    let styled = match kind {
        Badge::Done => paint(&cell, Tone::Purple),
        Badge::Active | Badge::Error => {
            let bg = if kind == Badge::Active {
                color((124, 58, 237), 92, 4)
            } else {
                color((225, 29, 72), 161, 4)
            };
            match (bg, color((250, 250, 250), 255, 3)) {
                (Some(bg), Some(fg)) => format!("\x1b[1;{fg};{bg}m{cell}\x1b[0m"),
                _ => cell,
            }
        }
    };
    format!("{pad}{styled} ")
}

/// Colors `text`, or returns it unchanged when colors are off.
pub fn paint(text: &str, tone: Tone) -> String {
    let ((r, g, b), n) = rgb(tone);
    let color = match settings().colors {
        Colors::Off => return text.to_owned(),
        Colors::TrueColor => format!("38;2;{r};{g};{b}"),
        Colors::Ansi256 => format!("38;5;{n}"),
    };
    let underline = if tone == Tone::Link { "4;" } else { "" };
    format!("\x1b[{underline}{color}m{text}\x1b[0m")
}

/// A clickable OSC 8 link on a terminal, else the plain text.
pub fn link(url: &str, text: &str) -> String {
    if !settings().links || url.chars().any(char::is_control) {
        return text.to_owned();
    }
    format!(
        "\x1b]8;;{url}\x1b\\{}\x1b]8;;\x1b\\",
        paint(text, Tone::Link)
    )
}

/// Display width in terminal cells, without color and link escape codes.
pub fn width(text: &str) -> usize {
    let mut plain = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if c != '\x1b' {
            plain.push(c);
            continue;
        }
        match chars.next() {
            // CSI: ends with a letter.
            Some('[') => {
                for c in chars.by_ref() {
                    if c.is_ascii_alphabetic() {
                        break;
                    }
                }
            }
            // OSC: ends with ESC \ or BEL.
            Some(']') => {
                while let Some(c) = chars.next() {
                    if c == '\x07' || (c == '\x1b' && chars.next_if_eq(&'\\').is_some()) {
                        break;
                    }
                }
            }
            _ => {}
        }
    }
    plain.width()
}

#[cfg(test)]
mod tests {
    use super::width;

    #[test]
    fn badges_fill_the_label_column() {
        use super::{Badge, LABEL_WIDTH, badge};
        for kind in [Badge::Active, Badge::Done, Badge::Error] {
            assert_eq!(width(&badge("token", kind)), LABEL_WIDTH + 1);
            assert_eq!(width(&badge("url", kind)), LABEL_WIDTH + 1);
        }
        assert_eq!(badge("url", Badge::Done), "     url  ");
    }

    #[test]
    fn width_ignores_escape_codes() {
        assert_eq!(width("\x1b[38;2;1;2;3m( •_•)\x1b[0m"), 6);
        assert_eq!(
            width("\x1b]8;;https://a.example\x1b\\link\x1b]8;;\x1b\\ ↗"),
            6
        );
        assert_eq!(width("(⌐■_■)"), 6);
    }
}

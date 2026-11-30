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
}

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
    }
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
    fn width_ignores_escape_codes() {
        assert_eq!(width("\x1b[38;2;1;2;3m( •_•)\x1b[0m"), 6);
        assert_eq!(
            width("\x1b]8;;https://a.example\x1b\\link\x1b]8;;\x1b\\ ↗"),
            6
        );
        assert_eq!(width("(⌐■_■)"), 6);
    }
}

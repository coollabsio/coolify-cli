//! The cloud style, after Cloudflare's Wrangler: a version header with a
//! rule under it, `?` prompts, `✔ Question … answer` lines, emoji status
//! lines, and a red `[ERROR]` tag.

use super::{FIX, Look, Question, SPIN_DOTS, Style, View, aligned, cause_line, link, rows, status};
use crate::ui::{
    Face, Ui,
    theme::{Badge, Tone, flag, paint, strong},
};
use std::time::Duration;

const S: Style = Style::Cloud;

pub(super) struct Cloud;

fn g(ui: Ui, unicode: &'static str, ascii: &'static str) -> &'static str {
    S.g(ui, unicode, ascii)
}

/// `✘ [ERROR] message`, with the tag white on rose.
fn error_line(ui: Ui, message: &str) -> String {
    format!(
        "{} {} {}",
        paint(g(ui, "✘", "x"), Tone::Rose),
        flag("[ERROR]", Badge::Error),
        paint(message, Tone::Bright)
    )
}

impl Look for Cloud {
    fn column(&self) -> usize {
        2
    }

    fn frame_time(&self) -> Duration {
        Duration::from_millis(80)
    }

    fn spinner(&self, ui: Ui, frame: usize) -> &'static str {
        S.spin(ui, &SPIN_DOTS, frame)
    }

    fn say(&self, ui: Ui, face: Face, text: &str) -> String {
        let symbol = match face {
            Face::Problem => return error_line(ui, text),
            Face::Cancelled => (g(ui, "▲", "!"), Tone::Dim),
            Face::Found | Face::Happy => (g(ui, "✔", "v"), Tone::Green),
            _ => (g(ui, "›", ">"), Tone::Dim),
        };
        status(S, symbol, text)
    }

    fn step(&self, ui: Ui, question: &Question, view: &View) -> Vec<String> {
        let ask = |tone: Tone, rest: &str| {
            format!(
                "{} {}{} {} {rest}",
                strong("?", tone),
                paint(question.text, Tone::Bright),
                link(S, ui, question),
                paint(ui.arrow(), Tone::Dim)
            )
        };
        match view {
            View::Editing(body) => vec![ask(Tone::Purple, body)],
            View::Checking {
                answer,
                frame,
                message,
            } => vec![
                ask(Tone::Purple, &paint(answer, Tone::Bright)),
                format!(
                    "{} {}",
                    super::spinner(S, ui, *frame),
                    paint(message, Tone::Dim)
                ),
            ],
            View::Problem {
                input,
                message,
                cause,
            } => {
                let mut lines = vec![
                    ask(Tone::Rose, input),
                    format!("{}   {}", error_line(ui, message), paint(FIX, Tone::Dim)),
                ];
                lines.extend(cause_line(S, ui, *cause));
                lines
            }
            View::Done { answer, .. } => vec![format!(
                "{} {} {} {}",
                paint(g(ui, "✔", "v"), Tone::Green),
                paint(question.text, Tone::Bright),
                paint(g(ui, "…", "..."), Tone::Dim),
                paint(answer, Tone::Dim)
            )],
        }
    }

    fn select(
        &self,
        ui: Ui,
        question: &Question,
        items: &[(String, String)],
        selected: usize,
    ) -> Vec<String> {
        let mut lines = vec![format!(
            "{} {} {} {}",
            strong("?", Tone::Purple),
            paint(question.text, Tone::Bright),
            paint(ui.arrow(), Tone::Dim),
            paint("Use the arrow keys and press Enter", Tone::Dim)
        )];
        lines.extend(rows(items, selected, "  ", g(ui, "❯", ">"), " "));
        lines
    }

    /// ` ⛅ Coolify 0.1.0`, a rule under it, then the message.
    fn banner(&self, ui: Ui, _face: &str, _tone: Tone, message: &str) -> Vec<String> {
        let title = format!("{} Coolify {}", g(ui, "⛅", "~"), env!("CARGO_PKG_VERSION"));
        let rule = g(ui, "─", "-").repeat(crate::ui::theme::width(&title) + 2);
        vec![
            format!(" {}", strong(&title, Tone::Bright)),
            paint(&rule, Tone::Purple),
            paint(message, Tone::Bright),
        ]
    }

    fn closing(&self, ui: Ui, message: &str) -> Vec<String> {
        vec![format!(
            "{} {}",
            g(ui, "✅", "[ok]"),
            strong(message, Tone::Bright)
        )]
    }

    fn checklist(&self, ui: Ui, title: &str, items: &[String]) -> Vec<String> {
        let mut lines = vec![
            String::new(),
            format!("{} {}", g(ui, "✨", "*"), strong(title, Tone::Bright)),
        ];
        lines.extend(items.iter().map(|item| {
            format!(
                "   {} {}",
                paint(g(ui, "•", "-"), Tone::Dim),
                paint(item, Tone::Dim)
            )
        }));
        lines
    }

    fn next(&self, ui: Ui, commands: &[(&str, &str)]) -> Vec<String> {
        let mut lines = vec![String::new()];
        lines.extend(aligned(commands).into_iter().map(|command| {
            format!(
                "{} {} {command}",
                g(ui, "👉", "->"),
                paint("Next:", Tone::Dim),
            )
        }));
        lines.push(String::new());
        lines
    }
}

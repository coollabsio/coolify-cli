//! The emoji style, after the Vue CLI: an emoji in front of every line, a
//! moon-phase spinner, and a party at the end.

use super::{FIX, Look, Question, Style, View, aligned, cause_line, link, rows, status};
use crate::ui::{
    Face, Ui,
    theme::{Tone, paint, strong},
};
use std::time::Duration;

const S: Style = Style::Emoji;

pub(super) struct Emoji;

fn g(ui: Ui, unicode: &'static str, ascii: &'static str) -> &'static str {
    S.g(ui, unicode, ascii)
}

/// The emoji of a step, by its label.
fn icon(ui: Ui, label: &str) -> &'static str {
    match label {
        "url" => g(ui, "🌐", "@"),
        "token" => g(ui, "🔑", "#"),
        "name" => g(ui, "📝", "~"),
        "style" => g(ui, "🎨", "*"),
        "use" => g(ui, "🔀", ">"),
        _ => g(ui, "💬", "?"),
    }
}

fn symbol(ui: Ui, face: Face) -> (&'static str, Tone) {
    match face {
        Face::Problem => (g(ui, "💥", "x"), Tone::Rose),
        Face::Cancelled => (g(ui, "💤", "-"), Tone::Dim),
        Face::Found | Face::Happy => (g(ui, "✅", "v"), Tone::Green),
        _ => (g(ui, "💬", "*"), Tone::Purple),
    }
}

/// Where text after an emoji starts: two cells for the emoji, one space.
fn pad() -> String {
    " ".repeat(S.column())
}

impl Look for Emoji {
    fn column(&self) -> usize {
        3
    }

    fn frame_time(&self) -> Duration {
        Duration::from_millis(100)
    }

    fn spinner(&self, ui: Ui, frame: usize) -> &'static str {
        S.spin(ui, &["🌑", "🌒", "🌓", "🌔", "🌕", "🌖", "🌗", "🌘"], frame)
    }

    fn say(&self, ui: Ui, face: Face, text: &str) -> String {
        status(S, symbol(ui, face), text)
    }

    fn step(&self, ui: Ui, question: &Question, view: &View) -> Vec<String> {
        let head = format!(
            "{} {}{}",
            icon(ui, question.label),
            paint(question.text, Tone::Bright),
            link(S, ui, question)
        );
        match view {
            View::Editing(body) => {
                vec![format!("{head} {} {body}", paint(ui.arrow(), Tone::Purple))]
            }
            View::Checking {
                answer,
                frame,
                message,
            } => vec![
                format!("{head} {}", paint(answer, Tone::Bright)),
                format!(
                    "{}{} {}",
                    pad(),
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
                    format!("{head} {} {input}", paint(ui.arrow(), Tone::Rose)),
                    format!(
                        "{}{} {}   {}",
                        pad(),
                        g(ui, "💥", "x"),
                        paint(message, Tone::Bright),
                        paint(FIX, Tone::Dim)
                    ),
                ];
                lines.extend(cause_line(S, ui, *cause));
                lines
            }
            View::Done { answer, .. } => vec![format!("{head} {}", paint(answer, Tone::Dim))],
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
            "{} {}",
            icon(ui, question.label),
            paint(question.text, Tone::Bright)
        )];
        lines.extend(rows(items, selected, &S.pad(), ui.arrow(), " "));
        lines
    }

    fn banner(&self, ui: Ui, _face: &str, _tone: Tone, message: &str) -> Vec<String> {
        vec![
            strong(
                &format!("Coolify CLI v{}", env!("CARGO_PKG_VERSION")),
                Tone::Purple,
            ),
            format!("{} {}", g(ui, "✨", "*"), paint(message, Tone::Bright)),
        ]
    }

    fn closing(&self, ui: Ui, message: &str) -> Vec<String> {
        vec![format!(
            "{} {}",
            g(ui, "🚀", "^"),
            strong(message, Tone::Bright)
        )]
    }

    fn checklist(&self, ui: Ui, title: &str, items: &[String]) -> Vec<String> {
        let mut lines = vec![
            String::new(),
            format!("{} {}", g(ui, "🎉", "*"), strong(title, Tone::Bright)),
        ];
        lines.extend(items.iter().map(|item| {
            format!(
                "{}{} {}",
                pad(),
                paint(g(ui, "✔", "v"), Tone::Green),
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
                paint("Next:", Tone::Dim)
            )
        }));
        lines.push(String::new());
        lines
    }
}

//! The receipt style, like a printed shop receipt: rules of `=`, answers
//! on dotted leaders, checkboxes, a status total, and a thank-you line.
//! It is ASCII on every terminal, like a thermal printer.
//!
//! ```text
//! ============================================
//!                   COOLIFY
//! ============================================
//! URL ............. coolify.example.com
//! TOKEN ........... ********3f9a
//! ```

use super::{FIX, Look, Question, Style, View, cause_line, link, status};
use crate::ui::{
    Face, Ui,
    theme::{self, Tone, paint, strong},
};
use std::time::Duration;

const S: Style = Style::Receipt;

pub(super) struct Receipt;
/// The paper width.
pub(super) const WIDTH: usize = 44;
/// Values start at this column, after the label and its dots.
const VALUE_AT: usize = 18;

fn rule(ch: &str) -> String {
    paint(&ch.repeat(WIDTH), Tone::Dim)
}

fn center(text: &str) -> String {
    let pad = WIDTH.saturating_sub(theme::width(text)) / 2;
    format!("{}{text}", " ".repeat(pad))
}

/// `LABEL ......... value`
fn row(label: &str, value: &str, tone: Tone) -> String {
    let label = label.to_uppercase();
    let dots = VALUE_AT.saturating_sub(label.len() + 2).max(3);
    format!(
        "{} {} {value}",
        paint(&label, tone),
        paint(&".".repeat(dots), Tone::Dim)
    )
}

/// The question as a small printed note above its line.
fn note(ui: Ui, question: &Question) -> String {
    format!(
        "{}{}",
        paint(&format!("# {}", question.text), Tone::Dim),
        link(S, ui, question)
    )
}

fn symbol(face: Face) -> (&'static str, Tone) {
    match face {
        Face::Problem => ("ERR", Tone::Rose),
        Face::Cancelled => ("VOID", Tone::Dim),
        Face::Found | Face::Happy => ("OK", Tone::Green),
        _ => ("--", Tone::Purple),
    }
}

impl Look for Receipt {
    fn column(&self) -> usize {
        5
    }

    fn frame_time(&self) -> Duration {
        Duration::from_millis(250)
    }

    fn ascii_only(&self) -> bool {
        true
    }

    fn spinner(&self, _ui: Ui, frame: usize) -> &'static str {
        const FRAMES: [&str; 4] = ["   ", ".  ", ".. ", "..."];
        FRAMES[frame % FRAMES.len()]
    }

    fn say(&self, _ui: Ui, face: Face, text: &str) -> String {
        status(S, symbol(face), text)
    }

    fn step(&self, ui: Ui, question: &Question, view: &View) -> Vec<String> {
        match view {
            View::Editing(body) => {
                vec![note(ui, question), row(question.label, body, Tone::Purple)]
            }
            View::Checking {
                answer,
                frame,
                message,
            } => vec![
                note(ui, question),
                row(question.label, &paint(answer, Tone::Bright), Tone::Purple),
                format!(
                    "  {} {}",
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
                    note(ui, question),
                    row(question.label, input, Tone::Rose),
                    format!(
                        "  {} {}   {}",
                        paint("ERR", Tone::Rose),
                        paint(message, Tone::Bright),
                        paint(FIX, Tone::Dim)
                    ),
                ];
                lines.extend(cause_line(S, ui, *cause));
                lines
            }
            View::Done { answer, .. } => {
                vec![row(question.label, &paint(answer, Tone::Dim), Tone::Bright)]
            }
        }
    }

    fn select(
        &self,
        ui: Ui,
        question: &Question,
        items: &[(String, String)],
        selected: usize,
    ) -> Vec<String> {
        let width = items.iter().map(|(l, _)| l.len()).max().unwrap_or(0);
        let mut lines = vec![note(ui, question)];
        lines.extend(items.iter().enumerate().map(|(i, (name, detail))| {
            let name = format!("{name:<width$}");
            if i == selected {
                format!(
                    "  {} {}   {}",
                    paint("[x]", Tone::Purple),
                    paint(&name, Tone::Bright),
                    paint(detail, Tone::Dim)
                )
            } else {
                format!(
                    "  {} {}   {}",
                    paint("[ ]", Tone::Dim),
                    paint(&name, Tone::Dim),
                    paint(detail, Tone::Dim)
                )
            }
        }));
        lines
    }

    fn banner(&self, _ui: Ui, _face: &str, _tone: Tone, message: &str) -> Vec<String> {
        vec![
            rule("="),
            center(&strong("COOLIFY", Tone::Purple)),
            center(&paint(message, Tone::Bright)),
            rule("="),
        ]
    }

    fn closing(&self, _ui: Ui, message: &str) -> Vec<String> {
        vec![
            rule("="),
            center(&strong(message, Tone::Bright)),
            center(&paint("Thank you for shipping with Coolify.", Tone::Dim)),
            rule("="),
        ]
    }

    fn checklist(&self, _ui: Ui, title: &str, items: &[String]) -> Vec<String> {
        let status = title.trim_end_matches('.').to_uppercase();
        let gap = WIDTH.saturating_sub("STATUS".len() + status.len());
        let mut lines = vec![
            rule("-"),
            format!(
                "{}{}{}",
                strong("STATUS", Tone::Bright),
                " ".repeat(gap),
                strong(&status, Tone::Green)
            ),
        ];
        lines.extend(
            items
                .iter()
                .map(|item| format!("  {} {}", paint("*", Tone::Purple), paint(item, Tone::Dim))),
        );
        lines
    }

    fn next(&self, _ui: Ui, commands: &[(&str, &str)]) -> Vec<String> {
        let mut lines = vec![rule("-")];
        lines.extend(commands.iter().map(|(cmd, about)| {
            format!(
                "{}  {}",
                row("next", &paint(cmd, Tone::Bright), Tone::Bright),
                paint(about, Tone::Dim)
            )
        }));
        lines
    }
}

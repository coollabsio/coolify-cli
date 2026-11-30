//! The tree style, like a file tree: each step is a branch, its answer
//! hangs off it, and the flow ends at the last elbow.
//!
//! ```text
//! coolify  Hey, let's connect a Coolify instance.
//! │
//! ├─ url    Where does it live?
//! │  └─ coolify.example.com ✓
//! │
//! ╰─ You're all set. example is live.
//! ```

use super::{FIX, Look, Question, Style, View, aligned, cause_line, link, status};
use crate::ui::{
    Face, Ui,
    theme::{Tone, paint, strong},
};
use std::time::Duration;

const S: Style = Style::Tree;

pub(super) struct Tree;

fn g(ui: Ui, unicode: &'static str, ascii: &'static str) -> &'static str {
    S.g(ui, unicode, ascii)
}

fn pipe(ui: Ui) -> String {
    paint(g(ui, "│", "|"), Tone::Dim)
}

/// `├─ label  Question`
fn branch(ui: Ui, question: &Question, tone: Tone, text: Tone) -> String {
    format!(
        "{} {} {}{}",
        paint(g(ui, "├─", "|-"), tone),
        paint(&format!("{:<6}", question.label), tone),
        paint(question.text, text),
        link(S, ui, question)
    )
}

/// A child line under a branch: `│  ├─ text`, or `│  └─ text` for the last.
fn child(ui: Ui, last: bool, text: &str) -> String {
    let joint = if last {
        g(ui, "└─", "`-")
    } else {
        g(ui, "├─", "|-")
    };
    format!("{}  {} {text}", pipe(ui), paint(joint, Tone::Dim))
}

fn symbol(ui: Ui, face: Face) -> (&'static str, Tone) {
    match face {
        Face::Problem => (g(ui, "✗", "x"), Tone::Rose),
        Face::Cancelled => (g(ui, "–", "-"), Tone::Dim),
        Face::Found | Face::Happy => (g(ui, "✓", "v"), Tone::Green),
        _ => (g(ui, "•", "*"), Tone::Purple),
    }
}

impl Look for Tree {
    fn column(&self) -> usize {
        2
    }

    fn frame_time(&self) -> Duration {
        Duration::from_millis(100)
    }

    fn spinner(&self, ui: Ui, frame: usize) -> &'static str {
        S.spin(ui, &["⠁", "⠂", "⠄", "⡀", "⢀", "⠠", "⠐", "⠈"], frame)
    }

    fn gap(&self, ui: Ui) -> Option<String> {
        Some(pipe(ui))
    }

    fn say(&self, ui: Ui, face: Face, text: &str) -> String {
        status(S, symbol(ui, face), text)
    }

    fn step(&self, ui: Ui, question: &Question, view: &View) -> Vec<String> {
        match view {
            View::Editing(body) => vec![
                branch(ui, question, Tone::Purple, Tone::Bright),
                child(
                    ui,
                    true,
                    &format!("{} {body}", paint(ui.arrow(), Tone::Purple)),
                ),
            ],
            View::Checking {
                answer,
                frame,
                message,
            } => vec![
                branch(ui, question, Tone::Purple, Tone::Bright),
                child(ui, false, &paint(answer, Tone::Bright)),
                child(
                    ui,
                    true,
                    &format!(
                        "{} {}",
                        super::spinner(S, ui, *frame),
                        paint(message, Tone::Dim)
                    ),
                ),
            ],
            View::Problem {
                input,
                message,
                cause,
            } => {
                let mut lines = vec![
                    branch(ui, question, Tone::Rose, Tone::Bright),
                    child(ui, false, &format!("{input}   {}", paint(FIX, Tone::Dim))),
                    child(
                        ui,
                        true,
                        &format!(
                            "{} {}",
                            paint(g(ui, "✗", "x"), Tone::Rose),
                            paint(message, Tone::Bright)
                        ),
                    ),
                ];
                lines.extend(cause_line(S, ui, *cause));
                lines
            }
            View::Done { answer, .. } => vec![
                branch(ui, question, Tone::Purple, Tone::Dim),
                child(
                    ui,
                    true,
                    &format!(
                        "{} {}",
                        paint(answer, Tone::Dim),
                        paint(g(ui, "✓", "v"), Tone::Green)
                    ),
                ),
            ],
        }
    }

    fn select(
        &self,
        ui: Ui,
        question: &Question,
        items: &[(String, String)],
        selected: usize,
    ) -> Vec<String> {
        let width = items
            .iter()
            .map(|(l, _)| l.chars().count())
            .max()
            .unwrap_or(0);
        let mut lines = vec![branch(ui, question, Tone::Purple, Tone::Bright)];
        lines.extend(items.iter().enumerate().map(|(i, (name, detail))| {
            let name = format!("{name:<width$}");
            let text = if i == selected {
                format!(
                    "{} {}   {}",
                    paint(ui.arrow(), Tone::Purple),
                    paint(&name, Tone::Bright),
                    paint(detail, Tone::Dim)
                )
            } else {
                format!(
                    "  {}   {}",
                    paint(&name, Tone::Dim),
                    paint(detail, Tone::Dim)
                )
            };
            child(ui, i + 1 == items.len(), &text)
        }));
        lines
    }

    /// The root of the tree: `coolify  message`.
    fn banner(&self, _ui: Ui, _face: &str, _tone: Tone, message: &str) -> Vec<String> {
        vec![format!(
            "{}  {}",
            strong("coolify", Tone::Purple),
            paint(message, Tone::Dim)
        )]
    }

    fn closing(&self, ui: Ui, message: &str) -> Vec<String> {
        vec![format!(
            "{} {}",
            paint(g(ui, "╰─", "`-"), Tone::Purple),
            strong(message, Tone::Bright)
        )]
    }

    fn checklist(&self, ui: Ui, title: &str, items: &[String]) -> Vec<String> {
        let mut lines = vec![format!(
            "{} {} {}",
            paint(g(ui, "├─", "|-"), Tone::Green),
            paint(g(ui, "✓", "v"), Tone::Green),
            strong(title, Tone::Bright)
        )];
        lines.extend(
            items
                .iter()
                .enumerate()
                .map(|(i, item)| child(ui, i + 1 == items.len(), &paint(item, Tone::Dim))),
        );
        lines.push(pipe(ui));
        lines
    }

    fn next(&self, ui: Ui, commands: &[(&str, &str)]) -> Vec<String> {
        let mut lines: Vec<String> = aligned(commands)
            .into_iter()
            .map(|command| {
                format!(
                    "{} {} {command}",
                    paint(g(ui, "├─", "|-"), Tone::Purple),
                    paint(&format!("{:<6}", "next"), Tone::Purple),
                )
            })
            .collect();
        lines.push(pipe(ui));
        lines
    }
}

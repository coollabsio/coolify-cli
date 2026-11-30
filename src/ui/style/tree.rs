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

use super::{FIX, Question, Style, View, cause_line, link};
use crate::ui::{
    Face, Ui,
    theme::{Tone, paint, strong},
};

const S: Style = Style::Tree;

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

pub(super) fn symbol(ui: Ui, face: Face) -> (&'static str, Tone) {
    match face {
        Face::Problem => (g(ui, "✗", "x"), Tone::Rose),
        Face::Cancelled => (g(ui, "–", "-"), Tone::Dim),
        Face::Found | Face::Happy => (g(ui, "✓", "v"), Tone::Green),
        _ => (g(ui, "•", "*"), Tone::Purple),
    }
}

pub(super) fn gap(ui: Ui) -> String {
    pipe(ui)
}

pub(super) fn step(ui: Ui, question: &Question, view: &View) -> Vec<String> {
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

pub(super) fn select(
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
pub(super) fn banner(message: &str) -> Vec<String> {
    vec![format!(
        "{}  {}",
        strong("coolify", Tone::Purple),
        paint(message, Tone::Dim)
    )]
}

pub(super) fn closing(ui: Ui, message: &str) -> Vec<String> {
    vec![format!(
        "{} {}",
        paint(g(ui, "╰─", "`-"), Tone::Purple),
        strong(message, Tone::Bright)
    )]
}

pub(super) fn checklist(ui: Ui, title: &str, items: &[String]) -> Vec<String> {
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

pub(super) fn next(
    ui: Ui,
    command: impl Fn(&(&str, &str)) -> String,
    commands: &[(&str, &str)],
) -> Vec<String> {
    let mut lines: Vec<String> = commands
        .iter()
        .map(|c| {
            format!(
                "{} {} {}",
                paint(g(ui, "├─", "|-"), Tone::Purple),
                paint(&format!("{:<6}", "next"), Tone::Purple),
                command(c)
            )
        })
        .collect();
    lines.push(pipe(ui));
    lines
}

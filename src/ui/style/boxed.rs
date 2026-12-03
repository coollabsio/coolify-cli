//! The boxed style, after the Netlify CLI and Nuxt's `nuxi`: rounded boxes
//! for the opening, the checklist, and the closing, and `◈` steps.

use super::{FIX, Look, Question, Style, View, aligned, cause_line, link, rows, status};
use crate::ui::{
    Face, Ui,
    theme::{self, Tone, paint, strong},
};
use std::time::Duration;

const S: Style = Style::Boxed;

pub(super) struct Boxed;
/// Boxes are at least this wide inside, so short messages look balanced.
const MIN_WIDTH: usize = 40;

fn g(ui: Ui, unicode: &'static str, ascii: &'static str) -> &'static str {
    S.g(ui, unicode, ascii)
}

/// A rounded box around `lines`, with an optional title in the top border.
fn frame(ui: Ui, title: Option<&str>, lines: &[String], tone: Tone) -> Vec<String> {
    let (tl, tr, bl, br, h, v) = if S.unicode(ui) {
        ("╭", "╮", "╰", "╯", "─", "│")
    } else {
        ("+", "+", "+", "+", "-", "|")
    };
    let title_width = title.map_or(0, |t| theme::width(t) + 3);
    let inner = lines
        .iter()
        .map(|l| theme::width(l))
        .chain([title_width, MIN_WIDTH])
        .max()
        .unwrap_or(MIN_WIDTH)
        + 2;
    let top = match title {
        Some(title) => format!(
            "{}{} {}",
            paint(&format!("{tl}{h} "), tone),
            strong(title, Tone::Bright),
            paint(&format!("{}{tr}", h.repeat(inner - title_width)), tone)
        ),
        None => paint(&format!("{tl}{}{tr}", h.repeat(inner)), tone),
    };
    let mut out = vec![top];
    out.extend(lines.iter().map(|line| {
        let fill = " ".repeat(inner - 2 - theme::width(line));
        format!("{} {line}{fill} {}", paint(v, tone), paint(v, tone))
    }));
    out.push(paint(&format!("{bl}{}{br}", h.repeat(inner)), tone));
    out
}

fn symbol(ui: Ui, face: Face) -> (&'static str, Tone) {
    match face {
        Face::Problem => (g(ui, "✖", "x"), Tone::Rose),
        Face::Cancelled => (g(ui, "■", "-"), Tone::Dim),
        Face::Found | Face::Happy => (g(ui, "✔", "v"), Tone::Green),
        _ => (g(ui, "◈", "*"), Tone::Purple),
    }
}

impl Look for Boxed {
    fn column(&self) -> usize {
        2
    }

    fn frame_time(&self) -> Duration {
        Duration::from_millis(80)
    }

    fn spinner(&self, ui: Ui, frame: usize) -> &'static str {
        S.spin(ui, &["⣾", "⣽", "⣻", "⢿", "⡿", "⣟", "⣯", "⣷"], frame)
    }

    fn say(&self, ui: Ui, face: Face, text: &str) -> String {
        status(S, symbol(ui, face), text)
    }

    fn step(&self, ui: Ui, question: &Question, view: &View) -> Vec<String> {
        let head = |tone: Tone| {
            format!(
                "{} {}{}",
                paint(g(ui, "◈", "*"), tone),
                paint(question.text, Tone::Bright),
                link(S, ui, question)
            )
        };
        match view {
            View::Editing(body) => vec![
                head(Tone::Purple),
                format!("  {} {body}", paint(ui.arrow(), Tone::Purple)),
            ],
            View::Checking {
                answer,
                frame,
                message,
            } => vec![
                head(Tone::Purple),
                format!("  {}", paint(answer, Tone::Bright)),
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
                    head(Tone::Rose),
                    format!(
                        "  {} {input}   {}",
                        paint(ui.arrow(), Tone::Rose),
                        paint(FIX, Tone::Dim)
                    ),
                    format!(
                        "  {} {}",
                        paint(g(ui, "✖", "x"), Tone::Rose),
                        paint(message, Tone::Bright)
                    ),
                ];
                lines.extend(cause_line(S, ui, *cause));
                lines
            }
            View::Done { answer, .. } => vec![format!(
                "{} {} {}",
                paint(g(ui, "✔", "v"), Tone::Green),
                paint(question.text, Tone::Bright),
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
            "{} {}",
            paint(g(ui, "◈", "*"), Tone::Purple),
            paint(question.text, Tone::Bright)
        )];
        lines.extend(rows(items, selected, &S.pad(), ui.arrow(), " "));
        lines
    }

    fn banner(&self, ui: Ui, _face: &str, _tone: Tone, message: &str) -> Vec<String> {
        frame(
            ui,
            Some("Coolify"),
            &[paint(message, Tone::Bright)],
            Tone::Purple,
        )
    }

    fn closing(&self, ui: Ui, message: &str) -> Vec<String> {
        frame(ui, None, &[strong(message, Tone::Bright)], Tone::Green)
    }

    fn checklist(&self, ui: Ui, title: &str, items: &[String]) -> Vec<String> {
        let lines: Vec<String> = items
            .iter()
            .map(|item| {
                format!(
                    "{} {}",
                    paint(g(ui, "✔", "v"), Tone::Green),
                    paint(item, Tone::Dim)
                )
            })
            .collect();
        let mut out = vec![String::new()];
        out.extend(frame(ui, Some(title), &lines, Tone::Purple));
        out
    }

    fn next(&self, _ui: Ui, commands: &[(&str, &str)]) -> Vec<String> {
        let mut lines: Vec<String> = aligned(commands)
            .into_iter()
            .map(|command| format!("  {} {command}", paint("Next:", Tone::Dim)))
            .collect();
        lines.push(String::new());
        lines
    }
}

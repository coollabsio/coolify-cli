//! The boxed style, after the Netlify CLI and Nuxt's `nuxi`: rounded boxes
//! for the opening, the checklist, and the closing, and `◈` steps.

use super::{FIX, Question, Style, View, cause_line, link};
use crate::ui::{
    Face, Ui,
    theme::{self, Tone, paint, strong},
};

const S: Style = Style::Boxed;
/// Boxes are at least this wide inside, so short messages look balanced.
const MIN_WIDTH: usize = 40;

fn g(ui: Ui, unicode: &'static str, ascii: &'static str) -> &'static str {
    S.g(ui, unicode, ascii)
}

/// A rounded box around `lines`, with an optional title in the top border.
pub(super) fn frame(ui: Ui, title: Option<&str>, lines: &[String], tone: Tone) -> Vec<String> {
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

pub(super) fn symbol(ui: Ui, face: Face) -> (&'static str, Tone) {
    match face {
        Face::Problem => (g(ui, "✖", "x"), Tone::Rose),
        Face::Cancelled => (g(ui, "■", "-"), Tone::Dim),
        Face::Found | Face::Happy => (g(ui, "✔", "v"), Tone::Green),
        _ => (g(ui, "◈", "*"), Tone::Purple),
    }
}

pub(super) fn step(ui: Ui, question: &Question, view: &View) -> Vec<String> {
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

pub(super) fn select_head(ui: Ui, question: &Question) -> String {
    format!(
        "{} {}",
        paint(g(ui, "◈", "*"), Tone::Purple),
        paint(question.text, Tone::Bright)
    )
}

pub(super) fn banner(ui: Ui, message: &str) -> Vec<String> {
    frame(
        ui,
        Some("Coolify"),
        &[paint(message, Tone::Bright)],
        Tone::Purple,
    )
}

pub(super) fn closing(ui: Ui, message: &str) -> Vec<String> {
    frame(ui, None, &[strong(message, Tone::Bright)], Tone::Green)
}

pub(super) fn checklist(ui: Ui, title: &str, items: &[String]) -> Vec<String> {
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

pub(super) fn next(
    command: impl Fn(&(&str, &str)) -> String,
    commands: &[(&str, &str)],
) -> Vec<String> {
    let mut lines: Vec<String> = commands
        .iter()
        .map(|c| format!("  {} {}", paint("Next:", Tone::Dim), command(c)))
        .collect();
    lines.push(String::new());
    lines
}

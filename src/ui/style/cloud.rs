//! The cloud style, after Cloudflare's Wrangler: a version header with a
//! rule under it, `?` prompts, `✔ Question … answer` lines, emoji status
//! lines, and a red `[ERROR]` tag.

use super::{FIX, Question, Style, View, cause_line, link};
use crate::ui::{
    Face, Ui,
    theme::{Badge, Tone, flag, paint, strong},
};

const S: Style = Style::Cloud;

fn g(ui: Ui, unicode: &'static str, ascii: &'static str) -> &'static str {
    S.g(ui, unicode, ascii)
}

/// `✘ [ERROR] message`, with the tag white on rose.
pub(super) fn error_line(ui: Ui, message: &str) -> String {
    format!(
        "{} {} {}",
        paint(g(ui, "✘", "x"), Tone::Rose),
        flag("[ERROR]", Badge::Error),
        paint(message, Tone::Bright)
    )
}

pub(super) fn symbol(ui: Ui, face: Face) -> (&'static str, Tone) {
    match face {
        Face::Cancelled => (g(ui, "▲", "!"), Tone::Dim),
        Face::Found | Face::Happy => (g(ui, "✔", "v"), Tone::Green),
        _ => (g(ui, "›", ">"), Tone::Dim),
    }
}

pub(super) fn step(ui: Ui, question: &Question, view: &View) -> Vec<String> {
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

pub(super) fn select_head(ui: Ui, question: &Question) -> String {
    format!(
        "{} {} {} {}",
        strong("?", Tone::Purple),
        paint(question.text, Tone::Bright),
        paint(ui.arrow(), Tone::Dim),
        paint("Use the arrow keys and press Enter", Tone::Dim)
    )
}

/// ` ⛅ Coolify 0.1.0`, a rule under it, then the message.
pub(super) fn banner(ui: Ui, message: &str) -> Vec<String> {
    let title = format!("{} Coolify {}", g(ui, "⛅", "~"), env!("CARGO_PKG_VERSION"));
    let rule = g(ui, "─", "-").repeat(crate::ui::theme::width(&title) + 2);
    vec![
        format!(" {}", strong(&title, Tone::Bright)),
        paint(&rule, Tone::Purple),
        paint(message, Tone::Bright),
    ]
}

pub(super) fn closing(ui: Ui, message: &str) -> Vec<String> {
    vec![format!(
        "{} {}",
        g(ui, "✅", "[ok]"),
        strong(message, Tone::Bright)
    )]
}

pub(super) fn checklist(ui: Ui, title: &str, items: &[String]) -> Vec<String> {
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

pub(super) fn next(
    ui: Ui,
    command: impl Fn(&(&str, &str)) -> String,
    commands: &[(&str, &str)],
) -> Vec<String> {
    let mut lines = vec![String::new()];
    lines.extend(commands.iter().map(|c| {
        format!(
            "{} {} {}",
            g(ui, "👉", "->"),
            paint("Next:", Tone::Dim),
            command(c)
        )
    }));
    lines.push(String::new());
    lines
}

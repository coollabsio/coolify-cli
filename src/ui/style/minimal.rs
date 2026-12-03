//! The minimal style, like Vercel's CLI: one quiet line per step.
//!
//! ```text
//! ✓ Where does it live? coolify.example.com
//! ```

use super::{FIX, Look, Question, SPIN_DOTS, Style, View, aligned, cause_line, link, rows, status};
use crate::ui::{
    Face, Ui,
    theme::{Tone, paint, strong},
};
use std::time::Duration;

const S: Style = Style::Minimal;

pub(super) struct Minimal;

impl Look for Minimal {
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
            Face::Problem => (S.g(ui, "✗", "x"), Tone::Rose),
            Face::Cancelled => (S.g(ui, "–", "-"), Tone::Dim),
            Face::Found | Face::Happy => (S.g(ui, "✓", "v"), Tone::Green),
            _ => (S.g(ui, "•", "*"), Tone::Purple),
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
                    "{}{} {}",
                    S.pad(),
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
                    format!(
                        "{}{} {}   {}",
                        S.pad(),
                        paint(S.g(ui, "✗", "x"), Tone::Rose),
                        paint(message, Tone::Bright),
                        paint(FIX, Tone::Dim)
                    ),
                ];
                lines.extend(cause_line(S, ui, *cause));
                lines
            }
            View::Done { answer, .. } => vec![format!(
                "{} {} {}",
                paint(S.g(ui, "✓", "v"), Tone::Green),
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
            strong("?", Tone::Purple),
            paint(question.text, Tone::Bright)
        )];
        lines.extend(rows(items, selected, "  ", ui.arrow(), " "));
        lines
    }

    fn banner(&self, _ui: Ui, _face: &str, _tone: Tone, message: &str) -> Vec<String> {
        vec![strong(message, Tone::Bright)]
    }

    fn closing(&self, ui: Ui, message: &str) -> Vec<String> {
        vec![format!(
            "{} {}",
            paint(S.g(ui, "✓", "v"), Tone::Green),
            strong(message, Tone::Bright)
        )]
    }

    fn checklist(&self, ui: Ui, title: &str, items: &[String]) -> Vec<String> {
        let mut lines = vec![
            String::new(),
            format!(
                "{} {}",
                paint(S.g(ui, "✓", "v"), Tone::Green),
                strong(title, Tone::Bright)
            ),
        ];
        lines.extend(
            items
                .iter()
                .map(|item| format!("{}{}", S.pad(), paint(item, Tone::Dim))),
        );
        lines
    }

    fn next(&self, _ui: Ui, commands: &[(&str, &str)]) -> Vec<String> {
        let mut lines = vec![String::new()];
        lines.extend(
            aligned(commands)
                .into_iter()
                .map(|command| format!("{} {command}", paint("Next:", Tone::Dim))),
        );
        lines.push(String::new());
        lines
    }
}

//! The clack style, like the Svelte and Nuxt installers: a connected
//! gutter that runs down the left of every step.
//!
//! ```text
//! ◇  Where does it live?
//! │  coolify.example.com
//! │
//! └  You're all set.
//! ```

use super::{FIX, Look, Question, Style, View, aligned, cause_line, link, rows, status};
use crate::ui::{
    Face, Ui,
    theme::{Tone, chip, paint, strong},
};
use std::time::Duration;

const S: Style = Style::Clack;

pub(super) struct Clack;

fn bar(ui: Ui) -> String {
    paint(S.g(ui, "│", "|"), Tone::Purple)
}

impl Look for Clack {
    fn column(&self) -> usize {
        3
    }

    fn frame_time(&self) -> Duration {
        Duration::from_millis(120)
    }

    fn spinner(&self, ui: Ui, frame: usize) -> &'static str {
        S.spin(ui, &["◒", "◐", "◓", "◑"], frame)
    }

    fn gap(&self, ui: Ui) -> Option<String> {
        Some(bar(ui))
    }

    fn say(&self, ui: Ui, face: Face, text: &str) -> String {
        let symbol = match face {
            Face::Problem => (S.g(ui, "▲", "!"), Tone::Rose),
            Face::Cancelled => (S.g(ui, "■", "x"), Tone::Dim),
            _ => (S.g(ui, "◇", "o"), Tone::Purple),
        };
        status(S, symbol, text)
    }

    fn step(&self, ui: Ui, question: &Question, view: &View) -> Vec<String> {
        let bar = bar(ui);
        let head = |symbol: &str, tone: Tone, text_tone: Tone| {
            format!(
                "{}  {}{}",
                paint(symbol, tone),
                paint(question.text, text_tone),
                link(S, ui, question)
            )
        };
        match view {
            View::Editing(body) => vec![
                head(S.g(ui, "◆", "*"), Tone::Purple, Tone::Bright),
                format!("{bar}  {body}"),
                paint(S.g(ui, "└", "+"), Tone::Purple),
            ],
            View::Checking {
                answer,
                frame,
                message,
            } => vec![
                head(S.g(ui, "◇", "o"), Tone::Purple, Tone::Bright),
                format!("{bar}  {}", paint(answer, Tone::Bright)),
                format!(
                    "{}  {}",
                    super::spinner(S, ui, *frame),
                    paint(message, Tone::Bright)
                ),
            ],
            View::Problem {
                input,
                message,
                cause,
            } => {
                let mut lines = vec![
                    head(S.g(ui, "▲", "!"), Tone::Rose, Tone::Bright),
                    format!("{bar}  {input}"),
                    format!(
                        "{}  {}   {}",
                        paint(S.g(ui, "└", "+"), Tone::Rose),
                        paint(message, Tone::Rose),
                        paint(FIX, Tone::Dim)
                    ),
                ];
                lines.extend(cause_line(S, ui, *cause));
                lines
            }
            View::Done { answer, .. } => vec![
                head(S.g(ui, "◇", "o"), Tone::Purple, Tone::Dim),
                format!("{bar}  {}", paint(answer, Tone::Dim)),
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
        let mut lines = vec![format!(
            "{}  {}",
            paint(S.g(ui, "◆", "*"), Tone::Purple),
            paint(question.text, Tone::Bright)
        )];
        let prefix = format!("{}  ", bar(ui));
        lines.extend(rows(
            items,
            selected,
            &prefix,
            S.g(ui, "●", ">"),
            S.g(ui, "○", " "),
        ));
        lines.push(paint(S.g(ui, "└", "+"), Tone::Purple));
        lines
    }

    fn banner(&self, ui: Ui, _face: &str, _tone: Tone, message: &str) -> Vec<String> {
        vec![format!(
            "{}  {}  {}",
            paint(S.g(ui, "┌", "+"), Tone::Purple),
            chip("Coolify"),
            paint(message, Tone::Bright)
        )]
    }

    fn closing(&self, ui: Ui, message: &str) -> Vec<String> {
        vec![format!(
            "{}  {}",
            paint(S.g(ui, "└", "+"), Tone::Purple),
            strong(message, Tone::Bright)
        )]
    }

    fn checklist(&self, ui: Ui, title: &str, items: &[String]) -> Vec<String> {
        let bar = bar(ui);
        let mut lines = vec![format!(
            "{}  {}",
            paint(S.g(ui, "◇", "o"), Tone::Green),
            strong(title, Tone::Bright)
        )];
        lines.extend(items.iter().map(|item| {
            format!(
                "{bar}  {} {}",
                paint(S.g(ui, "■", "-"), Tone::Purple),
                paint(item, Tone::Dim)
            )
        }));
        lines.push(bar);
        lines
    }

    fn next(&self, ui: Ui, commands: &[(&str, &str)]) -> Vec<String> {
        let bar = bar(ui);
        let mut lines = vec![format!(
            "{}  {}",
            paint(S.g(ui, "◇", "o"), Tone::Purple),
            paint("Next", Tone::Bright)
        )];
        lines.extend(
            aligned(commands)
                .into_iter()
                .map(|command| format!("{bar}  {command}")),
        );
        lines.push(bar);
        lines
    }
}

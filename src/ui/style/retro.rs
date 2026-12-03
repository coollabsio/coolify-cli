//! The retro style, an ASCII boot log. It is ASCII on every terminal.
//!
//! ```text
//! [ ?? ] Where does it live?
//!        > coolify.example.com
//! [ OK ] Connected.
//! ```

use super::{FIX, Look, Question, Style, View, aligned, cause_line, link, rows, status};
use crate::ui::{
    Face, Ui,
    theme::{Tone, paint, strong},
};
use std::time::Duration;

const S: Style = Style::Retro;

pub(super) struct Retro;

impl Look for Retro {
    fn column(&self) -> usize {
        7
    }

    fn frame_time(&self) -> Duration {
        Duration::from_millis(150)
    }

    fn ascii_only(&self) -> bool {
        true
    }

    fn spinner(&self, _ui: Ui, frame: usize) -> &'static str {
        const FRAMES: [&str; 6] = ["[.   ]", "[..  ]", "[... ]", "[ ...]", "[  ..]", "[   .]"];
        FRAMES[frame % FRAMES.len()]
    }

    fn say(&self, _ui: Ui, face: Face, text: &str) -> String {
        let symbol = match face {
            Face::Problem => ("[FAIL]", Tone::Rose),
            Face::Cancelled => ("[STOP]", Tone::Dim),
            Face::Found | Face::Happy => ("[ OK ]", Tone::Green),
            _ => ("[INFO]", Tone::Purple),
        };
        status(S, symbol, text)
    }

    fn step(&self, ui: Ui, question: &Question, view: &View) -> Vec<String> {
        let pad = S.pad();
        let head = format!(
            "{} {}{}",
            paint("[ ?? ]", Tone::Purple),
            paint(question.text, Tone::Bright),
            link(S, ui, question)
        );
        match view {
            View::Editing(body) => vec![head, format!("{pad}> {body}")],
            View::Checking {
                answer,
                frame,
                message,
            } => vec![
                head,
                format!("{pad}> {}", paint(answer, Tone::Bright)),
                format!(
                    "{} {}",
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
                    head,
                    format!("{pad}> {input}"),
                    format!(
                        "{} {}   {}",
                        paint("[FAIL]", Tone::Rose),
                        paint(message, Tone::Bright),
                        paint(FIX, Tone::Dim)
                    ),
                ];
                lines.extend(cause_line(S, ui, *cause));
                lines
            }
            View::Done { answer, .. } => vec![format!(
                "{} {} {}",
                paint("[ OK ]", Tone::Green),
                paint(question.text, Tone::Bright),
                paint(answer, Tone::Dim)
            )],
        }
    }

    fn select(
        &self,
        _ui: Ui,
        question: &Question,
        items: &[(String, String)],
        selected: usize,
    ) -> Vec<String> {
        let mut lines = vec![format!(
            "{} {}",
            paint("[ ?? ]", Tone::Purple),
            paint(question.text, Tone::Bright)
        )];
        lines.extend(rows(items, selected, &S.pad(), ">", " "));
        lines
    }

    fn banner(&self, _ui: Ui, _face: &str, _tone: Tone, message: &str) -> Vec<String> {
        vec![format!(
            "{}  {}",
            strong("== Coolify ==", Tone::Purple),
            paint(message, Tone::Bright)
        )]
    }

    fn closing(&self, _ui: Ui, message: &str) -> Vec<String> {
        vec![format!(
            "{} {}",
            paint("[ OK ]", Tone::Green),
            strong(message, Tone::Bright)
        )]
    }

    fn checklist(&self, _ui: Ui, title: &str, items: &[String]) -> Vec<String> {
        let mut lines = vec![format!(
            "{} {}",
            paint("[ OK ]", Tone::Green),
            strong(title, Tone::Bright)
        )];
        lines.extend(items.iter().map(|item| {
            format!(
                "{}{} {}",
                S.pad(),
                paint("-", Tone::Purple),
                paint(item, Tone::Dim)
            )
        }));
        lines
    }

    fn next(&self, _ui: Ui, commands: &[(&str, &str)]) -> Vec<String> {
        aligned(commands)
            .into_iter()
            .map(|command| format!("{}{} {command}", S.pad(), paint("Next:", Tone::Dim)))
            .collect()
    }
}

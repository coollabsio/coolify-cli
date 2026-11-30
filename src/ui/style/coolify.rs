//! The default style, like Astro's installer: the mascot, step labels in a
//! badge column, and a checklist.
//!
//! ```text
//!      url  Where does it live?
//!           coolify.example.com
//!           ( •o•) Found it.
//! ```

use super::{FIX, Look, Question, Style, View, aligned, cause_line, link, rows};
use crate::ui::{
    Face, Ui, mascot,
    theme::{Badge, Tone, badge, paint, strong},
};
use std::time::Duration;

const S: Style = Style::Coolify;

pub(super) struct Coolify;

impl Look for Coolify {
    fn column(&self) -> usize {
        mascot::COLUMN
    }

    fn frame_time(&self) -> Duration {
        mascot::CHECK_FRAME
    }

    fn spinner(&self, ui: Ui, frame: usize) -> &'static str {
        mascot::CHECKING[frame % mascot::CHECKING.len()].text(ui.unicode())
    }

    fn gap(&self, _ui: Ui) -> Option<String> {
        Some(String::new())
    }

    fn say(&self, ui: Ui, face: Face, text: &str) -> String {
        format!("{}{}", face.render(ui.unicode()), paint(text, Tone::Bright))
    }

    fn step(&self, ui: Ui, question: &Question, view: &View) -> Vec<String> {
        let pad = S.pad();
        let kind = match view {
            View::Problem { .. } => Badge::Error,
            View::Done { .. } => Badge::Done,
            _ => Badge::Active,
        };
        let tone = if kind == Badge::Done {
            Tone::Dim
        } else {
            Tone::Bright
        };
        let mut lines = vec![format!(
            "{}{}{}",
            badge(question.label, kind),
            paint(question.text, tone),
            link(S, ui, question)
        )];
        let face_line = |face: Face, message: &str| {
            format!(
                "{pad}{} {}",
                paint(face.text(ui.unicode()), face.tone()),
                paint(message, Tone::Bright)
            )
        };
        match view {
            View::Editing(body) => {
                lines.push(format!("{pad}{} {body}", paint(ui.arrow(), Tone::Purple)));
            }
            View::Checking {
                answer,
                frame,
                message,
            } => {
                lines.push(format!("{pad}{}", paint(answer, Tone::Bright)));
                lines.push(format!(
                    "{pad}{} {}",
                    super::spinner(S, ui, *frame),
                    paint(message, Tone::Bright)
                ));
            }
            View::Problem {
                input,
                message,
                cause,
            } => {
                lines.push(format!(
                    "{pad}{} {input}    {}",
                    paint(ui.arrow(), Tone::Rose),
                    paint(FIX, Tone::Dim)
                ));
                lines.push(face_line(Face::Problem, message));
                lines.extend(cause_line(S, ui, *cause));
            }
            View::Done { answer, reaction } => {
                lines.push(format!("{pad}{}", paint(answer, Tone::Dim)));
                if let Some((face, message)) = reaction {
                    lines.push(face_line(*face, message));
                }
            }
        }
        lines
    }

    fn select(
        &self,
        ui: Ui,
        question: &Question,
        items: &[(String, String)],
        selected: usize,
    ) -> Vec<String> {
        let mut lines = vec![format!(
            "{}{}",
            badge(question.label, Badge::Active),
            paint(question.text, Tone::Bright)
        )];
        lines.extend(rows(items, selected, &S.pad(), ui.arrow(), " "));
        lines
    }

    fn banner(&self, ui: Ui, face: &str, tone: Tone, message: &str) -> Vec<String> {
        crate::ui::banner_lines(ui, face, tone, message)
    }

    fn closing(&self, ui: Ui, message: &str) -> Vec<String> {
        vec![format!(
            "{} {}",
            paint(S.g(ui, "✓", "v"), Tone::Green),
            strong(message, Tone::Bright)
        )]
    }

    fn checklist(&self, ui: Ui, title: &str, items: &[String]) -> Vec<String> {
        let mut lines = vec![format!(
            "{}{}  {}",
            " ".repeat(S.column() - 3),
            paint(S.g(ui, "✔", "v"), Tone::Green),
            strong(title, Tone::Bright)
        )];
        lines.extend(items.iter().map(|item| {
            format!(
                "{}{} {}",
                S.pad(),
                paint(S.g(ui, "■", "-"), Tone::Purple),
                paint(item, Tone::Dim)
            )
        }));
        lines.push(String::new());
        lines
    }

    fn next(&self, _ui: Ui, commands: &[(&str, &str)]) -> Vec<String> {
        let mut lines: Vec<String> = aligned(commands)
            .into_iter()
            .enumerate()
            .map(|(i, command)| {
                let label = if i == 0 {
                    badge("next", Badge::Done)
                } else {
                    S.pad()
                };
                format!("{label}{command}")
            })
            .collect();
        lines.push(String::new());
        lines
    }
}

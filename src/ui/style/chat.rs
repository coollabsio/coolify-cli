//! The chat style, like a messaging app: the mascot asks in speech bubbles
//! on the left, and the answers appear in bubbles on the right.
//!
//! ```text
//!          ╭─────────────────────╮
//! ( •_•)   │ Where does it live? │
//!          ╰─────────────────────╯
//!                               ╭─────────────────────╮
//!                               │ coolify.example.com │  you
//!                               ╰─────────────────────╯
//! ```

use super::{FIX, Look, Question, Style, View, aligned, cause_line, link, rows};
use crate::ui::{
    Face, Ui, mascot,
    theme::{self, Tone, paint, strong},
};
use std::time::Duration;

const S: Style = Style::Chat;

pub(super) struct Chat;
/// Answers are right-aligned to this width, so they never touch the edge
/// of an 80-column terminal. A narrower terminal moves them left.
pub(super) const CANVAS: usize = 64;
/// The face column on the left of the mascot's bubbles.
const FACE: usize = 9;

/// A rounded bubble around `lines`.
fn bubble(ui: Ui, lines: &[String], tone: Tone) -> Vec<String> {
    let (tl, tr, bl, br, h, v) = if S.unicode(ui) {
        ("╭", "╮", "╰", "╯", "─", "│")
    } else {
        ("+", "+", "+", "+", "-", "|")
    };
    let inner = lines.iter().map(|l| theme::width(l)).max().unwrap_or(0) + 2;
    let mut out = vec![paint(&format!("{tl}{}{tr}", h.repeat(inner)), tone)];
    out.extend(lines.iter().map(|line| {
        let fill = " ".repeat(inner - 2 - theme::width(line));
        format!("{} {line}{fill} {}", paint(v, tone), paint(v, tone))
    }));
    out.push(paint(&format!("{bl}{}{br}", h.repeat(inner)), tone));
    out
}

/// The mascot says `lines` in a bubble, with its face beside the first line.
fn says(ui: Ui, face: &str, face_tone: Tone, lines: &[String], tone: Tone) -> Vec<String> {
    bubble(ui, lines, tone)
        .into_iter()
        .enumerate()
        .map(|(i, row)| {
            let left = if i == 1 {
                let pad = FACE.saturating_sub(theme::width(face)).max(1);
                format!("{}{}", paint(face, face_tone), " ".repeat(pad))
            } else {
                " ".repeat(FACE)
            };
            format!("{left}{row}")
        })
        .collect()
}

fn face_says(ui: Ui, face: Face, lines: &[String], tone: Tone) -> Vec<String> {
    says(ui, face.text(ui.unicode()), face.tone(), lines, tone)
}

/// The user's answer, right-aligned, with a dim `you` beside it.
fn you(ui: Ui, lines: &[String], tone: Tone) -> Vec<String> {
    // One free column: some terminals wrap a line that fills the width.
    you_within(CANVAS.min(ui.columns() - 1), ui, lines, tone)
}

/// [`you`], right-aligned to `canvas` columns.
fn you_within(canvas: usize, ui: Ui, lines: &[String], tone: Tone) -> Vec<String> {
    let rows = bubble(ui, lines, tone);
    let indent = canvas.saturating_sub(theme::width(&rows[0]) + 5);
    rows.into_iter()
        .enumerate()
        .map(|(i, row)| {
            let tag = if i == 1 {
                format!("  {}", paint("you", Tone::Dim))
            } else {
                String::new()
            };
            format!("{}{row}{tag}", " ".repeat(indent))
        })
        .collect()
}

fn question_line(ui: Ui, question: &Question, tone: Tone) -> String {
    format!("{}{}", paint(question.text, tone), link(S, ui, question))
}

impl Look for Chat {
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
        let ask = |tone: Tone, text: Tone| {
            face_says(ui, Face::Idle, &[question_line(ui, question, text)], tone)
        };
        match view {
            View::Editing(body) => {
                let mut lines = ask(Tone::Purple, Tone::Bright);
                lines.extend(you(ui, &[(*body).to_owned()], Tone::Purple));
                lines
            }
            View::Checking {
                answer,
                frame,
                message,
            } => {
                let mut lines = ask(Tone::Dim, Tone::Dim);
                lines.extend(you(ui, &[paint(answer, Tone::Bright)], Tone::Dim));
                let face = mascot::CHECKING[frame % mascot::CHECKING.len()];
                lines.extend(face_says(
                    ui,
                    face,
                    &[paint(message, Tone::Dim)],
                    Tone::Purple,
                ));
                lines
            }
            View::Problem {
                input,
                message,
                cause,
            } => {
                let mut lines = ask(Tone::Dim, Tone::Dim);
                lines.extend(you(ui, &[(*input).to_owned()], Tone::Rose));
                lines.extend(face_says(
                    ui,
                    Face::Problem,
                    &[paint(message, Tone::Bright), paint(FIX, Tone::Dim)],
                    Tone::Rose,
                ));
                lines.extend(cause_line(S, ui, *cause));
                lines
            }
            View::Done { answer, reaction } => {
                let mut lines = ask(Tone::Dim, Tone::Dim);
                lines.extend(you(ui, &[paint(answer, Tone::Dim)], Tone::Dim));
                if let Some((face, message)) = reaction {
                    lines.extend(face_says(
                        ui,
                        *face,
                        &[paint(message, Tone::Bright)],
                        Tone::Purple,
                    ));
                }
                lines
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
        let list = rows(items, selected, "", ui.arrow(), " ");
        let mut lines = face_says(
            ui,
            Face::Idle,
            &[question_line(ui, question, Tone::Bright)],
            Tone::Purple,
        );
        lines.extend(you(ui, &list, Tone::Purple));
        lines
    }

    fn banner(&self, ui: Ui, face: &str, tone: Tone, message: &str) -> Vec<String> {
        says(
            ui,
            face,
            tone,
            &[paint(message, Tone::Bright)],
            Tone::Purple,
        )
    }

    fn closing(&self, ui: Ui, message: &str) -> Vec<String> {
        let cool = mascot::success_frames(ui.unicode())[2];
        says(
            ui,
            cool,
            Tone::Purple,
            &[strong(message, Tone::Bright)],
            Tone::Purple,
        )
    }

    fn checklist(&self, ui: Ui, title: &str, items: &[String]) -> Vec<String> {
        let mut lines = vec![strong(title, Tone::Bright)];
        lines.extend(items.iter().map(|item| {
            format!(
                "{} {}",
                paint(S.g(ui, "✓", "v"), Tone::Green),
                paint(item, Tone::Dim)
            )
        }));
        let mut out = face_says(ui, Face::Happy, &lines, Tone::Purple);
        out.push(String::new());
        out
    }

    fn next(&self, ui: Ui, commands: &[(&str, &str)]) -> Vec<String> {
        let lines: Vec<String> = aligned(commands)
            .into_iter()
            .map(|command| format!("{} {command}", paint("Next:", Tone::Dim)))
            .collect();
        let mut out = face_says(ui, Face::Idle, &lines, Tone::Dim);
        out.push(String::new());
        out
    }
}

#[cfg(test)]
mod tests {
    use crate::ui::{
        Ui,
        theme::{self, Tone},
    };

    #[test]
    fn answers_fit_a_narrow_terminal() {
        let ui = Ui::for_tests(true);
        let rows = super::you_within(40, ui, &["coolify.example.com".to_owned()], Tone::Dim);
        assert!(rows.iter().all(|row| theme::width(row) <= 40), "{rows:?}");
        assert_eq!(theme::width(&rows[1]), 40, "{rows:?}");
    }
}

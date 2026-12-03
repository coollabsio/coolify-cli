//! Astro-style steps: one question at a time, with a label badge, and the
//! answered steps stay on the screen.
//!
//! ```text
//!     url   where does it live?
//!           coolify.example.com
//!
//!   token   paste an API token · coolify.example.com/security/api-tokens ↗
//!           › ••••••••3f9a▍
//! ```
//!
//! A failed check never ends the flow: the mascot shows the problem under
//! the input, the typed text stays, and the user fixes it and presses Enter.

use super::{
    Face, NOTHING_SAVED, Raw, Region, Style, Ui, animate_checking, is_cancel, opening_or_closing,
    play_banner,
    style::{self, Question, View},
    theme::{Tone, paint},
};
use crate::error::{Error, Result};
use crossterm::event::{Event, KeyCode, KeyEventKind, KeyModifiers};
use std::sync::Arc;

/// Why an answer did not pass its check, in plain words.
pub struct Problem {
    pub message: String,
    pub cause: Option<String>,
}

impl From<Error> for Problem {
    fn from(error: Error) -> Self {
        Self {
            message: error.message().to_owned(),
            cause: error.raw_cause().map(str::to_owned),
        }
    }
}

/// Checks an answer and turns it into a value. It runs on a thread when the
/// field has a `checking` message, so it may use the network.
pub type Check<T> = Arc<dyn Fn(String) -> std::result::Result<T, Problem> + Send + Sync>;

/// Makes the mascot's message while a check runs from the answer.
pub type Checking = Box<dyn Fn(&str) -> String>;

/// Makes what the mascot says under an answered step from the result.
pub type Reaction<T> = Box<dyn Fn(&T) -> (Face, String)>;

pub struct Field<T> {
    /// The step label, like `url`. At most 7 characters.
    pub label: &'static str,
    pub question: String,
    /// A link after the question: (address, text).
    pub link: Option<(String, String)>,
    /// A dim default; Enter on an empty field accepts it.
    pub placeholder: Option<String>,
    /// A value given on the command line: it is checked at once and stays
    /// editable if the check fails.
    pub initial: Option<String>,
    /// Shows bullets and the last 4 characters.
    pub mask: bool,
    /// The mascot's message while the check runs, made from the answer.
    pub checking: Option<Checking>,
    pub check: Check<T>,
    /// What the mascot says under the step once the answer passes.
    pub reaction: Option<Reaction<T>>,
}

/// An interactive session: raw mode, a hidden cursor, and one region for
/// the current step. Dropping it removes an unfinished step and restores
/// the terminal.
pub struct Session {
    ui: Ui,
    region: Region,
    _raw: Raw,
}

/// The state of the text input.
struct Input {
    text: Vec<char>,
    cursor: usize,
}

impl Input {
    fn new(text: &str) -> Self {
        let text: Vec<char> = text.chars().collect();
        Self {
            cursor: text.len(),
            text,
        }
    }

    fn value(&self) -> String {
        self.text.iter().collect()
    }

    /// Adds typed or pasted text. A paste of more than one line gives its
    /// first line: the rest would run into the value without a break.
    fn insert(&mut self, text: &str) {
        let line = text
            .trim_start_matches(['\r', '\n'])
            .lines()
            .next()
            .unwrap_or("");
        for c in line.chars().filter(|c| !c.is_control()) {
            self.text.insert(self.cursor, c);
            self.cursor += 1;
        }
    }

    /// Applies an editing key. Returns false for keys it does not handle.
    fn edit(&mut self, code: KeyCode, modifiers: KeyModifiers) -> bool {
        let ctrl = modifiers.contains(KeyModifiers::CONTROL);
        match code {
            KeyCode::Char('a') if ctrl => self.cursor = 0,
            KeyCode::Char('e') if ctrl => self.cursor = self.text.len(),
            KeyCode::Char('u') if ctrl => {
                self.text.drain(..self.cursor);
                self.cursor = 0;
            }
            // The other line-editing keys of a shell.
            KeyCode::Char('k') if ctrl => self.text.truncate(self.cursor),
            KeyCode::Char('w') if ctrl => {
                let mut start = self.cursor;
                while start > 0 && self.text[start - 1].is_whitespace() {
                    start -= 1;
                }
                while start > 0 && !self.text[start - 1].is_whitespace() {
                    start -= 1;
                }
                self.text.drain(start..self.cursor);
                self.cursor = start;
            }
            KeyCode::Char('b') if ctrl => self.cursor = self.cursor.saturating_sub(1),
            KeyCode::Char('f') if ctrl => self.cursor = (self.cursor + 1).min(self.text.len()),
            KeyCode::Char('d') if ctrl && self.cursor < self.text.len() => {
                self.text.remove(self.cursor);
            }
            KeyCode::Char(c) if !ctrl && !modifiers.contains(KeyModifiers::ALT) => {
                self.insert(&c.to_string());
            }
            KeyCode::Backspace if self.cursor > 0 => {
                self.cursor -= 1;
                self.text.remove(self.cursor);
            }
            KeyCode::Delete if self.cursor < self.text.len() => {
                self.text.remove(self.cursor);
            }
            KeyCode::Left => self.cursor = self.cursor.saturating_sub(1),
            KeyCode::Right => self.cursor = (self.cursor + 1).min(self.text.len()),
            KeyCode::Home => self.cursor = 0,
            KeyCode::End => self.cursor = self.text.len(),
            _ => return false,
        }
        true
    }
}

/// The part `start..end` of a list of `len` items that fits in `max` rows
/// and holds the selected item, near its middle.
fn window(len: usize, selected: usize, max: usize) -> (usize, usize) {
    if len <= max {
        return (0, len);
    }
    let start = selected.saturating_sub(max / 2).min(len - max);
    (start, start + max)
}

/// Only bullets, at most 12: a mask that showed the last characters would
/// show every character once while it is typed.
pub fn mask(value: &str, bullet: &str) -> String {
    bullet.repeat(value.chars().count().min(12))
}

impl Session {
    pub fn start(ui: Ui) -> Result<Self> {
        let raw = Raw::enter()
            .map_err(|e| Error::config("The terminal can't take input.").cause(e.to_string()))?;
        Ok(Self {
            ui,
            region: Region::default(),
            _raw: raw,
        })
    }

    fn style(&self) -> Style {
        self.ui.style()
    }

    /// The opening of the flow. It stays on the screen.
    pub fn banner(&mut self, face: Face, message: &str) {
        let frames = [face.text(self.ui.unicode())];
        self.play(&frames, face.tone(), message, false);
    }

    /// The end of the flow: the mascot puts on its sunglasses, or the
    /// style's closing line.
    pub fn celebrate(&mut self, message: &str) {
        let frames = super::mascot::success_frames(self.ui.unicode());
        self.play(&frames, Tone::Purple, message, true);
    }

    fn play(&mut self, frames: &[&str], tone: Tone, message: &str, closing: bool) {
        if self.style() == Style::Coolify {
            let _ = play_banner(&mut self.region, self.ui, frames, tone, message);
        } else {
            let lines = opening_or_closing(self.ui, frames, tone, message, closing);
            self.lines(&lines);
        }
    }

    /// Lines that stay on the screen, such as a checklist.
    pub fn lines(&mut self, lines: &[String]) {
        let _ = self.region.draw(lines).and_then(|()| self.region.finish());
    }

    /// The typed text with the caret, or the dim placeholder.
    fn input_text(&self, input: &Input, placeholder: Option<&str>, masked: bool) -> String {
        let unicode = self.style().unicode(self.ui);
        let caret = paint(if unicode { "▍" } else { "_" }, Tone::Purple);
        let bullet = if unicode { "•" } else { "*" };
        if input.text.is_empty() {
            format!(
                "{caret}{}",
                placeholder.map(|p| paint(p, Tone::Dim)).unwrap_or_default()
            )
        } else if masked {
            // The mask hides positions, so the caret stays at the end.
            format!(
                "{}{caret}",
                paint(&mask(&input.value(), bullet), Tone::Bright)
            )
        } else {
            let before: String = input.text[..input.cursor].iter().collect();
            let after: String = input.text[input.cursor..].iter().collect();
            format!(
                "{}{caret}{}",
                paint(&before, Tone::Bright),
                paint(&after, Tone::Bright)
            )
        }
    }

    /// The answer as a finished step shows it: masked for secrets.
    fn shown<T>(&self, field: &Field<T>, value: &str) -> String {
        if field.mask {
            let bullet = if self.style().unicode(self.ui) {
                "•"
            } else {
                "*"
            };
            mask(value, bullet)
        } else {
            value.to_owned()
        }
    }

    fn question<T>(field: &Field<T>) -> Question<'_> {
        Question {
            label: field.label,
            text: &field.question,
            link: field.link.as_ref(),
        }
    }

    fn draw(&mut self, lines: &[String]) -> Result<()> {
        self.region.draw(lines).map_err(terminal_error)
    }

    /// The next key or paste. Ctrl+Z stops the CLI; when the shell
    /// continues it, the step is drawn again under the shell's lines.
    fn event(&mut self) -> Result<Event> {
        let event = super::next_event().map_err(terminal_error)?;
        if super::is_suspend(&event) {
            self.region.finish().map_err(terminal_error)?;
            super::suspend().map_err(terminal_error)?;
        }
        Ok(event)
    }

    /// Keeps the current step on the screen, with the style's gap under it.
    fn keep(&mut self, lines: &[String]) -> Result<()> {
        let mut lines = lines.to_vec();
        lines.extend(self.style().gap(self.ui));
        self.draw(&lines)?;
        self.region.finish().map_err(terminal_error)
    }

    /// Asks one question until the answer passes its check. The answered
    /// step stays on the screen.
    pub fn ask<T: Send + 'static>(&mut self, field: &Field<T>) -> Result<T> {
        let mut input = Input::new(field.initial.as_deref().unwrap_or_default());
        let mut problem: Option<Problem> = None;
        let mut submit = field.initial.is_some();
        let (ui, style) = (self.ui, self.style());
        let question = Self::question(field);
        loop {
            if submit {
                submit = false;
                let mut value = input.value().trim().to_owned();
                if let (true, Some(placeholder)) = (value.is_empty(), &field.placeholder) {
                    value.clone_from(placeholder);
                    input = Input::new(placeholder);
                }
                let shown = self.shown(field, &value);
                let result = if let Some(checking) = &field.checking {
                    let message = checking(&value);
                    let check = Arc::clone(&field.check);
                    let job = value.clone();
                    let region = &mut self.region;
                    let outcome = animate_checking(
                        move || check(job),
                        style.frame_time(),
                        |frame| {
                            let view = View::Checking {
                                answer: &shown,
                                frame,
                                message: &message,
                            };
                            region.draw(&style::step(style, ui, &question, &view))
                        },
                    )
                    .map_err(terminal_error)?;
                    match outcome {
                        Some(result) => result,
                        None => return self.cancel(),
                    }
                } else {
                    (field.check)(value.clone())
                };
                match result {
                    Ok(answer) => {
                        let reaction = field.reaction.as_ref().map(|react| react(&answer));
                        let view = View::Done {
                            answer: &shown,
                            reaction: reaction.as_ref().map(|(face, text)| (*face, text.as_str())),
                        };
                        self.keep(&style::step(style, ui, &question, &view))?;
                        return Ok(answer);
                    }
                    Err(p) => problem = Some(p),
                }
            }
            let text = self.input_text(&input, field.placeholder.as_deref(), field.mask);
            let view = match &problem {
                Some(p) => View::Problem {
                    input: &text,
                    message: &p.message,
                    cause: p.cause.as_deref(),
                },
                None => View::Editing(&text),
            };
            self.draw(&style::step(style, ui, &question, &view))?;
            let event = self.event()?;
            if is_cancel(&event) {
                return self.cancel();
            }
            match event {
                Event::Key(key) if key.kind == KeyEventKind::Press => {
                    if key.code == KeyCode::Enter {
                        submit = true;
                    } else {
                        input.edit(key.code, key.modifiers);
                    }
                }
                Event::Paste(text) => input.insert(text.trim()),
                _ => {}
            }
        }
    }

    /// Lets the user pick one of `items` (label, dim detail) with the arrow
    /// keys. `preview` adds lines for the highlighted item. Returns the
    /// index; the step stays with the choice.
    pub fn select(
        &mut self,
        label: &'static str,
        text: &str,
        items: &[(String, String)],
        initial: usize,
        preview: Option<&dyn Fn(usize) -> Vec<String>>,
    ) -> Result<usize> {
        let mut selected = initial.min(items.len().saturating_sub(1));
        let question = Question {
            label,
            text,
            link: None,
        };
        let (ui, style) = (self.ui, self.style());
        loop {
            // A list taller than the terminal would scroll its own top off
            // the screen: show the part of it around the selection.
            let preview_lines = preview.map(|preview| preview(selected));
            let rows = crossterm::terminal::size().map_or(24, |(_, rows)| usize::from(rows));
            let taken = 6 + preview_lines.as_ref().map_or(0, |lines| lines.len() + 1);
            let (start, end) = window(items.len(), selected, rows.saturating_sub(taken).max(3));
            let mut lines =
                style::select(style, ui, &question, &items[start..end], selected - start);
            if let Some(preview) = preview_lines {
                lines.push(String::new());
                lines.extend(preview);
            }
            self.draw(&lines)?;
            let event = self.event()?;
            if is_cancel(&event) {
                return self.cancel();
            }
            let Event::Key(key) = event else { continue };
            if key.kind != KeyEventKind::Press {
                continue;
            }
            match key.code {
                KeyCode::Up | KeyCode::Char('k') => selected = selected.saturating_sub(1),
                KeyCode::Down | KeyCode::Char('j') => {
                    selected = (selected + 1).min(items.len() - 1);
                }
                // A letter goes to the next item that starts with it: `y`
                // then Enter answers a yes/no question.
                KeyCode::Char(letter) if !key.modifiers.contains(KeyModifiers::CONTROL) => {
                    let starts = |i: &usize| {
                        items[*i]
                            .0
                            .chars()
                            .next()
                            .is_some_and(|first| first.to_lowercase().eq(letter.to_lowercase()))
                    };
                    let after = (selected + 1..items.len()).chain(0..=selected);
                    if let Some(found) = after.into_iter().find(starts) {
                        selected = found;
                    }
                }
                KeyCode::Enter => {
                    let view = View::Done {
                        answer: &items[selected].0,
                        reaction: None,
                    };
                    self.keep(&style::step(style, ui, &question, &view))?;
                    return Ok(selected);
                }
                _ => {}
            }
        }
    }

    fn cancel<T>(&mut self) -> Result<T> {
        let _ = self.region.clear();
        Err(Error::cancelled(NOTHING_SAVED))
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        if !self.region.is_empty() {
            let _ = self.region.clear();
        }
    }
}

fn terminal_error(error: impl std::fmt::Display) -> Error {
    Error::config("The terminal stopped working.").cause(error.to_string())
}

#[cfg(test)]
mod tests {
    use super::{Input, mask};
    use crossterm::event::{KeyCode, KeyModifiers};

    #[test]
    fn long_lists_show_a_window_around_the_selection() {
        assert_eq!(super::window(3, 1, 10), (0, 3));
        assert_eq!(super::window(100, 0, 10), (0, 10));
        assert_eq!(super::window(100, 50, 10), (45, 55));
        assert_eq!(super::window(100, 99, 10), (90, 100));
    }

    #[test]
    fn mask_shows_no_character_of_the_secret() {
        assert_eq!(mask("1|abcdefgh3f9a", "•"), "••••••••••••");
        assert_eq!(mask("abc", "•"), "•••");
        assert_eq!(mask("abcdefgh", "*"), "********");
    }

    #[test]
    fn input_has_the_line_editing_keys_of_a_shell() {
        let ctrl = KeyModifiers::CONTROL;
        let mut input = Input::new("one two  three");
        input.edit(KeyCode::Char('w'), ctrl);
        assert_eq!(input.value(), "one two  ");
        input.edit(KeyCode::Char('w'), ctrl);
        assert_eq!(input.value(), "one ");
        input.edit(KeyCode::Char('a'), ctrl);
        input.edit(KeyCode::Char('f'), ctrl);
        input.edit(KeyCode::Char('k'), ctrl);
        assert_eq!(input.value(), "o");
        input.edit(KeyCode::Char('b'), ctrl);
        input.edit(KeyCode::Char('d'), ctrl);
        assert_eq!(input.value(), "");
        // A paste of several lines gives its first line.
        input.insert("https://a.example\nsecond line\n");
        assert_eq!(input.value(), "https://a.example");
    }

    #[test]
    fn input_edits_at_the_cursor() {
        let none = KeyModifiers::NONE;
        let mut input = Input::new("coolify.io");
        input.edit(KeyCode::Home, none);
        input.insert("https://");
        assert_eq!(input.value(), "https://coolify.io");
        input.edit(KeyCode::End, none);
        input.edit(KeyCode::Backspace, none);
        assert_eq!(input.value(), "https://coolify.i");
        input.edit(KeyCode::Char('u'), KeyModifiers::CONTROL);
        assert_eq!(input.value(), "");
        // Pasted control characters are dropped.
        input.insert("to\x1bken\n");
        assert_eq!(input.value(), "token");
    }
}

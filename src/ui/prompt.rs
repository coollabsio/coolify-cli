//! One question at a time, redrawn in place.
//!
//! ```text
//! ( •_•)      hey, let's connect a Coolify instance.
//!
//! where does it live?
//! › https://coolify.example▍
//! ```
//!
//! A failed check never ends the flow: the mascot shows the problem, the
//! typed text stays, and the user fixes it and presses Enter again.

use super::{
    Face, NOTHING_SAVED, Raw, Region, Ui, animate_checking, is_cancel,
    mascot::COLUMN,
    play_success,
    theme::{Tone, paint},
};
use crate::error::{Error, Result};
use crossterm::event::{self, Event, KeyCode, KeyEventKind, KeyModifiers};
use std::{io, sync::Arc};

/// The mascot line and dim notes above the question.
#[derive(Clone)]
pub struct Header {
    pub face: Face,
    pub message: String,
    pub notes: Vec<String>,
}

impl Header {
    pub fn new(face: Face, message: impl Into<String>) -> Self {
        Self {
            face,
            message: message.into(),
            notes: Vec::new(),
        }
    }
}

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

pub struct Field<T> {
    /// The question line, already styled (it may hold a link).
    pub question: String,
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
}

/// An interactive session: raw mode, a hidden cursor, and one region that
/// is redrawn in place. Dropping it clears the region and restores the
/// terminal, unless [`Session::celebrate`] kept the last frame.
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

    fn insert(&mut self, text: &str) {
        for c in text.chars().filter(|c| !c.is_control()) {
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

/// `••••••••3f9a`: bullets and the last 4 characters. Short values show only
/// bullets, so the mask never shows most of a secret.
pub fn mask(value: &str, bullet: &str) -> String {
    let chars: Vec<char> = value.chars().collect();
    if chars.len() <= 8 {
        return bullet.repeat(chars.len());
    }
    let tail: String = chars[chars.len() - 4..].iter().collect();
    format!("{}{tail}", bullet.repeat(8))
}

/// `••3f9a`: the short form for the summary line.
pub fn mask_short(value: &str, bullet: &str) -> String {
    let chars: Vec<char> = value.chars().collect();
    if chars.len() <= 8 {
        return bullet.repeat(4);
    }
    let tail: String = chars[chars.len() - 4..].iter().collect();
    format!("{}{tail}", bullet.repeat(2))
}

enum State {
    Editing,
    Checking,
    Problem,
}

impl Session {
    pub fn start(ui: Ui) -> Result<Self> {
        let raw = Raw::enter()
            .map_err(|e| Error::config("the terminal can't take input.").cause(e.to_string()))?;
        Ok(Self {
            ui,
            region: Region::default(),
            _raw: raw,
        })
    }

    fn header_lines(&self, header: &Header, cause: Option<&str>) -> Vec<String> {
        let pad = " ".repeat(COLUMN);
        let mut lines = vec![format!(
            "{}{}",
            header.face.render(self.ui.unicode()),
            paint(&header.message, Tone::Bright)
        )];
        lines.extend(
            header
                .notes
                .iter()
                .map(|n| format!("{pad}{}", paint(n, Tone::Dim))),
        );
        if let (true, Some(cause)) = (self.ui.verbose(), cause) {
            lines.push(format!(
                "{pad}{}",
                paint(&format!("cause: {cause}"), Tone::Dim)
            ));
        }
        lines
    }

    fn input_line(
        &self,
        input: &Input,
        placeholder: Option<&str>,
        masked: bool,
        state: &State,
    ) -> String {
        let ui = self.ui;
        let arrow = paint(
            ui.arrow(),
            if matches!(state, State::Problem) {
                Tone::Rose
            } else {
                Tone::Purple
            },
        );
        let caret = paint(if ui.unicode() { "▍" } else { "_" }, Tone::Purple);
        let shown = if masked {
            mask(&input.value(), ui.bullet())
        } else {
            input.value()
        };
        let body = match state {
            State::Checking => paint(&shown, Tone::Bright),
            _ if input.text.is_empty() => {
                format!(
                    "{caret}{}",
                    placeholder.map(|p| paint(p, Tone::Dim)).unwrap_or_default()
                )
            }
            // A masked value has its caret at the end; the mask hides positions.
            _ if masked => format!("{}{caret}", paint(&shown, Tone::Bright)),
            _ => {
                let before: String = input.text[..input.cursor].iter().collect();
                let after: String = input.text[input.cursor..].iter().collect();
                format!(
                    "{}{caret}{}",
                    paint(&before, Tone::Bright),
                    paint(&after, Tone::Bright)
                )
            }
        };
        let hint = if matches!(state, State::Problem) {
            format!("    {}", paint("fix it and hit enter", Tone::Dim))
        } else {
            String::new()
        };
        format!("{arrow} {body}{hint}")
    }

    fn draw_field<T>(
        &mut self,
        header: &Header,
        cause: Option<&str>,
        field: &Field<T>,
        input: &Input,
        state: &State,
    ) -> Result<()> {
        let mut lines = self.header_lines(header, cause);
        lines.push(String::new());
        lines.push(field.question.clone());
        lines.push(self.input_line(input, field.placeholder.as_deref(), field.mask, state));
        self.region.draw(&lines).map_err(terminal_error)
    }

    /// Asks one question until the answer passes its check.
    pub fn ask<T: Send + 'static>(&mut self, header: &Header, field: &Field<T>) -> Result<T> {
        let mut input = Input::new(field.initial.as_deref().unwrap_or_default());
        let mut shown = header.clone();
        let mut cause: Option<String> = None;
        let mut problem = false;
        let mut submit = field.initial.is_some();
        loop {
            if submit {
                submit = false;
                let mut value = input.value().trim().to_owned();
                if let (true, Some(placeholder)) = (value.is_empty(), &field.placeholder) {
                    value.clone_from(placeholder);
                }
                let result = if let Some(checking) = &field.checking {
                    let check = Arc::clone(&field.check);
                    let job = value.clone();
                    let mut frame = shown.clone();
                    frame.message = checking(&value);
                    let outcome = {
                        let state = State::Checking;
                        let me = &mut *self;
                        animate_checking(
                            move || check(job),
                            |face| {
                                frame.face = face;
                                me.draw_field(&frame, None, field, &input, &state)
                                    .map_err(|e| io::Error::other(e.to_string()))
                            },
                        )
                        .map_err(terminal_error)?
                    };
                    match outcome {
                        Some(result) => result,
                        None => return self.cancel(),
                    }
                } else {
                    (field.check)(value)
                };
                match result {
                    Ok(value) => return Ok(value),
                    Err(p) => {
                        shown = header.clone();
                        shown.face = Face::Problem;
                        shown.message = p.message;
                        cause = p.cause;
                        problem = true;
                    }
                }
            }
            let state = if problem {
                State::Problem
            } else {
                State::Editing
            };
            self.draw_field(&shown, cause.as_deref(), field, &input, &state)?;
            let event = event::read().map_err(terminal_error)?;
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
    /// keys. Returns the index.
    pub fn select(
        &mut self,
        header: &Header,
        items: &[(String, String)],
        initial: usize,
    ) -> Result<usize> {
        let mut selected = initial.min(items.len().saturating_sub(1));
        let width = items
            .iter()
            .map(|(l, _)| l.chars().count())
            .max()
            .unwrap_or(0);
        loop {
            let mut lines = self.header_lines(header, None);
            lines.push(String::new());
            for (i, (label, detail)) in items.iter().enumerate() {
                let label = format!("{label:<width$}");
                lines.push(if i == selected {
                    format!(
                        "{} {}   {}",
                        paint(self.ui.arrow(), Tone::Purple),
                        paint(&label, Tone::Bright),
                        paint(detail, Tone::Dim)
                    )
                } else {
                    format!(
                        "  {}   {}",
                        paint(&label, Tone::Dim),
                        paint(detail, Tone::Dim)
                    )
                });
            }
            self.region.draw(&lines).map_err(terminal_error)?;
            let event = event::read().map_err(terminal_error)?;
            if is_cancel(&event) {
                return self.cancel();
            }
            if let Event::Key(key) = event {
                if key.kind != KeyEventKind::Press {
                    continue;
                }
                match key.code {
                    KeyCode::Up | KeyCode::Char('k') => selected = selected.saturating_sub(1),
                    KeyCode::Down | KeyCode::Char('j') => {
                        selected = (selected + 1).min(items.len() - 1);
                    }
                    KeyCode::Enter => return Ok(selected),
                    _ => {}
                }
            }
        }
    }

    /// Ends the session with the sunglasses animation and keeps the last
    /// frame on the screen.
    pub fn celebrate(&mut self, message: &str, notes: &[String], next: Option<&str>) {
        let _ = play_success(&mut self.region, self.ui, message, notes, next);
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
    Error::config("the terminal stopped working.").cause(error.to_string())
}

#[cfg(test)]
mod tests {
    use super::{Input, mask, mask_short};
    use crossterm::event::{KeyCode, KeyModifiers};

    #[test]
    fn mask_shows_only_the_last_four() {
        assert_eq!(mask("1|abcdefgh3f9a", "•"), "••••••••3f9a");
        assert_eq!(mask_short("1|abcdefgh3f9a", "•"), "••3f9a");
        // Short values: bullets only.
        assert_eq!(mask("abc", "•"), "•••");
        assert_eq!(mask_short("abcdefgh", "*"), "****");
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

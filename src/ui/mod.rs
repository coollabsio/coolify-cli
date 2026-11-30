//! Terminal output.
//!
//! Rich output (the mascot, animations, prompts) is only for a person at a
//! terminal. A pipe or file, `CI`, `TERM=dumb`, `--quiet`, and
//! `--format json` get plain output that stays stable for scripts and
//! agents: no mascot, no animation, no colors unless `CLICOLOR_FORCE` is set.

pub mod mascot;
pub mod prompt;
pub mod theme;

use crate::error::{Error, Kind, Result};
use crossterm::{
    cursor, event,
    event::{
        DisableBracketedPaste, EnableBracketedPaste, Event, KeyCode, KeyEventKind, KeyModifiers,
    },
    execute, queue,
    terminal::{self, Clear, ClearType},
};
pub use mascot::Face;
use mascot::{CHECK_FRAME, CHECKING, COLUMN, SUCCESS_FRAME};
use std::{
    env,
    io::{self, IsTerminal, Write},
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};
use theme::{Tone, paint};

/// What a cancelled prompt says. Prompts come before any change.
pub const NOTHING_SAVED: &str = "no worries, nothing was saved.";

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Rich,
    Plain,
    Json,
}

#[derive(Clone, Copy)]
pub struct Ui {
    mode: Mode,
    can_prompt: bool,
    verbose: bool,
    unicode: bool,
}

impl Ui {
    pub fn new(json: bool, quiet: bool, verbose: bool) -> Self {
        let on = |name| env::var(name).is_ok_and(|v| !v.is_empty() && v != "0" && v != "false");
        let rich = !json
            && !quiet
            && !on("CI")
            && env::var("TERM").map_or(true, |t| t != "dumb")
            && io::stdout().is_terminal()
            && ansi_ok();
        theme::init(rich);
        if rich {
            let previous = std::panic::take_hook();
            std::panic::set_hook(Box::new(move |info| {
                restore();
                previous(info);
            }));
        }
        Self {
            mode: match (json, rich) {
                (true, _) => Mode::Json,
                (false, true) => Mode::Rich,
                (false, false) => Mode::Plain,
            },
            can_prompt: rich && io::stdin().is_terminal(),
            verbose,
            unicode: mascot::unicode(),
        }
    }

    pub fn rich(self) -> bool {
        self.mode == Mode::Rich
    }

    /// A person can answer prompts: rich output and a terminal on stdin.
    pub fn can_prompt(self) -> bool {
        self.can_prompt
    }

    pub fn verbose(self) -> bool {
        self.verbose
    }

    pub fn unicode(self) -> bool {
        self.unicode
    }

    /// `›`, or `>` without Unicode.
    pub fn arrow(self) -> &'static str {
        if self.unicode { "›" } else { ">" }
    }

    /// `•`, or `*` without Unicode.
    pub fn bullet(self) -> &'static str {
        if self.unicode { "•" } else { "*" }
    }

    /// The mascot with a message. Rich only.
    pub fn say(self, face: Face, message: &str) {
        if self.rich() {
            println!(
                "{}{}",
                face.render(self.unicode),
                paint(message, Tone::Bright)
            );
        }
    }

    /// A dim line under the mascot's message. Rich only.
    pub fn note(self, text: &str) {
        if self.rich() {
            println!("{}{}", " ".repeat(COLUMN), paint(text, Tone::Dim));
        }
    }

    /// Prints rows on stdout: aligned under the mascot's message when rich,
    /// else the stable tab-separated format with a header line.
    pub fn table(self, header: &[&str], rows: &[Vec<String>]) {
        print!("{}", render_table(header, rows, self.rich()));
    }

    /// Runs `work` on a thread while the mascot glances around with
    /// `message`. Without rich output it just runs `work`.
    pub fn check<T: Send + 'static>(
        self,
        message: &str,
        work: impl FnOnce() -> Result<T> + Send + 'static,
    ) -> Result<T> {
        if !self.rich() {
            return work();
        }
        let Ok(raw) = Raw::enter() else {
            return work();
        };
        let mut region = Region::default();
        let message = paint(message, Tone::Bright);
        let result = animate_checking(work, |face| {
            region.draw(&[format!("{}{message}", face.render(self.unicode))])
        });
        let _ = region.clear();
        drop(raw);
        match result {
            Ok(Some(result)) => result,
            Ok(None) => Err(Error::cancelled("stopped. nothing was changed.")),
            Err(e) => Err(Error::config("the terminal stopped working.").cause(e.to_string())),
        }
    }

    /// The sunglasses moment: plays the animation once, then holds the last
    /// frame with the message, dim notes, and the next command. Rich only.
    pub fn success(self, message: &str, notes: &[String], next: Option<&str>) {
        if !self.rich() {
            return;
        }
        let mut region = Region::default();
        if let Ok(raw) = Raw::enter() {
            let _ = play_success(&mut region, self, message, notes, next);
            drop(raw);
        } else {
            let last = mascot::success_frames(self.unicode)[2];
            println!("{}", success_lines(last, message, notes, next).join("\n"));
        }
    }

    /// Prints an error and its next step on stderr in the right format.
    pub fn error(self, error: &Error) {
        if self.mode == Mode::Json {
            eprintln!("{}", error.to_json(self.verbose));
            return;
        }
        let styled = self.rich() && io::stderr().is_terminal();
        let mut lines = Vec::new();
        if styled {
            let face = if error.kind() == Kind::Cancelled {
                Face::Cancelled
            } else {
                Face::Problem
            };
            lines.push(format!(
                "{}{}",
                face.render(self.unicode),
                paint(error.message(), Tone::Bright)
            ));
            let pad = " ".repeat(COLUMN);
            if let Some(hint) = error.next_step() {
                lines.push(format!("{pad}{}", paint(hint, Tone::Dim)));
            }
            if let (true, Some(cause)) = (self.verbose, error.raw_cause()) {
                lines.push(format!(
                    "{pad}{}",
                    paint(&format!("cause: {cause}"), Tone::Dim)
                ));
            }
        } else {
            lines.push(error.message().to_owned());
            if let Some(hint) = error.next_step() {
                lines.push(format!("hint: {hint}"));
            }
            if let (true, Some(cause)) = (self.verbose, error.raw_cause()) {
                lines.push(format!("cause: {cause}"));
            }
        }
        eprintln!("{}", lines.join("\n"));
    }
}

/// Windows consoles need ANSI codes switched on first.
fn ansi_ok() -> bool {
    #[cfg(windows)]
    {
        crossterm::ansi_support::supports_ansi()
    }
    #[cfg(not(windows))]
    {
        true
    }
}

/// Raw mode for prompts and animations: keys arrive one by one, Ctrl+C
/// arrives as a key instead of killing the process, and the cursor is
/// hidden. Dropping it restores the terminal.
pub(crate) struct Raw;

impl Raw {
    pub(crate) fn enter() -> io::Result<Self> {
        terminal::enable_raw_mode()?;
        let mut out = io::stdout();
        let _ = execute!(out, cursor::Hide);
        // Not every Windows console supports bracketed paste.
        let _ = execute!(out, EnableBracketedPaste);
        Ok(Self)
    }
}

impl Drop for Raw {
    fn drop(&mut self) {
        restore();
    }
}

/// Puts the terminal back: cursor visible, raw mode off. Also runs from the
/// panic hook, so a crash never leaves a broken terminal.
pub(crate) fn restore() {
    let mut out = io::stdout();
    let _ = execute!(out, DisableBracketedPaste, cursor::Show);
    let _ = terminal::disable_raw_mode();
}

/// Lines that are redrawn in place, so the screen never fills with old
/// frames. Counts wrapped lines to know how far to move up.
#[derive(Default)]
pub(crate) struct Region {
    rows: usize,
}

impl Region {
    pub(crate) fn draw(&mut self, lines: &[String]) -> io::Result<()> {
        let mut out = io::stdout().lock();
        if self.rows > 0 {
            queue!(out, cursor::MoveToColumn(0))?;
            if self.rows > 1 {
                queue!(
                    out,
                    cursor::MoveUp(u16::try_from(self.rows - 1).unwrap_or(u16::MAX))
                )?;
            }
        }
        queue!(out, Clear(ClearType::FromCursorDown))?;
        // Raw mode does not turn \n into \r\n.
        write!(out, "{}", lines.join("\r\n"))?;
        out.flush()?;
        // Some terminals (CI, editors) report a width of 0: assume 80.
        let columns = match terminal::size() {
            Ok((columns, _)) if columns > 0 => usize::from(columns),
            _ => 80,
        };
        self.rows = lines
            .iter()
            .map(|line| theme::width(line).max(1).div_ceil(columns))
            .sum();
        Ok(())
    }

    /// Removes the lines from the screen.
    pub(crate) fn clear(&mut self) -> io::Result<()> {
        self.draw(&[])
    }

    /// Keeps the lines on the screen and moves below them.
    pub(crate) fn finish(&mut self) -> io::Result<()> {
        let mut out = io::stdout().lock();
        write!(out, "\r\n")?;
        out.flush()?;
        self.rows = 0;
        Ok(())
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.rows == 0
    }
}

/// True for Ctrl+C and Esc.
pub(crate) fn is_cancel(event: &Event) -> bool {
    matches!(event, Event::Key(key)
        if key.kind == KeyEventKind::Press
            && (key.code == KeyCode::Esc
                || (key.code == KeyCode::Char('c') && key.modifiers.contains(KeyModifiers::CONTROL))))
}

/// Runs `work` on a thread and calls `draw` with the next face of the
/// checking glance every 400 ms. Returns `None` if the user pressed Ctrl+C
/// or Esc; the thread then ends on its own.
pub(crate) fn animate_checking<T: Send + 'static>(
    work: impl FnOnce() -> T + Send + 'static,
    mut draw: impl FnMut(Face) -> io::Result<()>,
) -> io::Result<Option<T>> {
    let (sender, receiver) = mpsc::channel();
    thread::spawn(move || {
        let _ = sender.send(work());
    });
    let mut frame = 0;
    let mut next = Instant::now();
    loop {
        if Instant::now() >= next {
            draw(CHECKING[frame % CHECKING.len()])?;
            frame += 1;
            next += CHECK_FRAME;
        }
        match receiver.try_recv() {
            Ok(value) => return Ok(Some(value)),
            Err(mpsc::TryRecvError::Disconnected) => {
                return Err(io::Error::other("the check stopped unexpectedly"));
            }
            Err(mpsc::TryRecvError::Empty) => {}
        }
        if event::poll(Duration::from_millis(25))? && is_cancel(&event::read()?) {
            return Ok(None);
        }
    }
}

fn success_lines(face: &str, message: &str, notes: &[String], next: Option<&str>) -> Vec<String> {
    let pad = " ".repeat(COLUMN);
    let mut lines = vec![format!(
        "{}{}",
        mascot::frame(face, Tone::Purple),
        paint(message, Tone::Bright)
    )];
    lines.extend(
        notes
            .iter()
            .map(|n| format!("{pad}{}", paint(n, Tone::Dim))),
    );
    if let Some(next) = next {
        lines.push(String::new());
        lines.push(format!(
            "{pad}{}  {}",
            paint("next", Tone::Dim),
            paint(next, Tone::Bright)
        ));
    }
    lines
}

/// Plays the sunglasses animation in `region` and leaves the last frame.
/// Ctrl+C skips to the end: the work is already done.
pub(crate) fn play_success(
    region: &mut Region,
    ui: Ui,
    message: &str,
    notes: &[String],
    next: Option<&str>,
) -> io::Result<()> {
    let frames = mascot::success_frames(ui.unicode);
    for (i, face) in frames.iter().enumerate() {
        region.draw(&success_lines(face, message, notes, next))?;
        if i + 1 < frames.len() {
            let deadline = Instant::now() + SUCCESS_FRAME;
            let mut skip = false;
            while let Some(left) = deadline.checked_duration_since(Instant::now()) {
                if event::poll(left)? && is_cancel(&event::read()?) {
                    skip = true;
                    break;
                }
            }
            if skip {
                region.draw(&success_lines(
                    frames[frames.len() - 1],
                    message,
                    notes,
                    next,
                ))?;
                break;
            }
        }
    }
    region.finish()
}

fn render_table(header: &[&str], rows: &[Vec<String>], rich: bool) -> String {
    let mut out = String::new();
    if !rich {
        out.push_str(&header.join("\t"));
        out.push('\n');
        for row in rows {
            out.push_str(&row.join("\t"));
            out.push('\n');
        }
        return out;
    }
    let widths: Vec<usize> = (0..header.len())
        .map(|i| {
            rows.iter()
                .map(|row| theme::width(&row[i]))
                .chain([header[i].len()])
                .max()
                .unwrap_or(0)
        })
        .collect();
    let line = |cells: Vec<String>| {
        let last = cells.len() - 1;
        let text = cells
            .iter()
            .enumerate()
            .map(|(i, cell)| {
                let pad = if i == last {
                    0
                } else {
                    widths[i] - theme::width(cell)
                };
                format!("{cell}{}", " ".repeat(pad))
            })
            .collect::<Vec<_>>()
            .join("   ");
        format!("{}{}\n", " ".repeat(COLUMN), text.trim_end())
    };
    out.push_str(&line(header.iter().map(|h| paint(h, Tone::Dim)).collect()));
    for row in rows {
        out.push_str(&line(row.clone()));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::render_table;

    fn rows() -> Vec<Vec<String>> {
        vec![
            vec!["a".into(), "https://a.example".into(), "true".into()],
            vec!["longer".into(), "https://b".into(), "false".into()],
        ]
    }

    #[test]
    fn plain_table_is_tab_separated() {
        assert_eq!(
            render_table(&["NAME", "URL", "DEFAULT"], &rows(), false),
            "NAME\tURL\tDEFAULT\na\thttps://a.example\ttrue\nlonger\thttps://b\tfalse\n"
        );
    }

    #[test]
    fn rich_table_lines_up_with_the_message_column() {
        let pad = " ".repeat(12);
        assert_eq!(
            render_table(&["NAME", "URL", "DEFAULT"], &rows(), true),
            format!(
                "{pad}NAME     URL                 DEFAULT\n\
                 {pad}a        https://a.example   true\n\
                 {pad}longer   https://b           false\n"
            )
        );
    }
}

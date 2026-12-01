//! Terminal output.
//!
//! Rich output (the mascot, animations, prompts) is only for a person at a
//! terminal. A pipe or file, `CI`, `TERM=dumb`, `--quiet`, and
//! `--format json` get plain output that stays stable for scripts and
//! agents: no mascot, no animation, no colors unless `CLICOLOR_FORCE` is set.

pub mod mascot;
pub mod prompt;
pub mod style;
pub mod theme;

use crate::error::{Error, Result};
use crossterm::{
    cursor, event,
    event::{
        DisableBracketedPaste, EnableBracketedPaste, Event, KeyCode, KeyEventKind, KeyModifiers,
    },
    execute, queue,
    terminal::{self, Clear, ClearType},
};
pub use mascot::Face;
use mascot::SUCCESS_FRAME;
use std::{
    env,
    io::{self, IsTerminal, Write},
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};
pub use style::Style;
use theme::{Tone, paint, strong};

/// What a cancelled prompt says. Prompts come before any change.
pub const NOTHING_SAVED: &str = "No worries, nothing was saved.";

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Rich,
    Plain,
    Json,
}

/// Writes a line to stderr. Unlike `eprintln!`, a closed stderr (a reader
/// that is gone) is not a panic, which would abort the program.
macro_rules! errln {
    ($($arg:tt)*) => {{
        let _ = writeln!(io::stderr(), $($arg)*);
    }};
}

#[derive(Clone, Copy)]
#[allow(clippy::struct_excessive_bools)] // Separate settings, not the states of one machine.
pub struct Ui {
    mode: Mode,
    can_prompt: bool,
    verbose: bool,
    unicode: bool,
    style: Style,
    sensitive: bool,
}

impl Ui {
    pub fn new(json: bool, quiet: bool, verbose: bool, style: Style) -> Self {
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
            #[cfg(unix)]
            restore_on_signal();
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
            style,
            sensitive: false,
        }
    }

    /// A UI for rendering tests: no terminal, no colors.
    #[cfg(test)]
    pub fn for_tests(unicode: bool) -> Self {
        Self {
            mode: Mode::Plain,
            can_prompt: false,
            verbose: false,
            unicode,
            style: Style::Coolify,
            sensitive: false,
        }
    }

    /// The width to lay out for: the terminal in rich mode, else 80.
    pub fn columns(self) -> usize {
        if self.mode == Mode::Rich {
            columns()
        } else {
            80
        }
    }

    pub fn style(self) -> Style {
        self.style
    }

    /// The same UI in another style.
    #[must_use]
    pub fn with_style(mut self, style: Style) -> Self {
        self.style = style;
        self
    }

    /// The same UI, showing secrets (tokens, passwords, keys) instead of
    /// hiding them.
    #[must_use]
    pub fn with_sensitive(mut self, sensitive: bool) -> Self {
        self.sensitive = sensitive;
        self
    }

    pub fn sensitive(self) -> bool {
        self.sensitive
    }

    pub fn rich(self) -> bool {
        self.mode == Mode::Rich
    }

    /// The output is JSON (`--format json` or `pretty`).
    pub fn json(self) -> bool {
        self.mode == Mode::Json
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

    /// The mascot with a message. Rich only.
    pub fn say(self, face: Face, message: &str) {
        if self.rich() {
            let message = safe_lines(message);
            outln!("{}", style::say(self.style, self, face, &message));
        }
    }

    /// A dim line under the mascot's message. Rich only.
    pub fn note(self, text: &str) {
        if self.rich() {
            outln!(
                "{}{}",
                " ".repeat(self.style.column()),
                paint(&safe_lines(text), Tone::Dim)
            );
        }
    }

    /// Prints rows on stdout: aligned under the mascot's message when rich,
    /// else the stable tab-separated format with a header line.
    pub fn table(self, header: &[&str], rows: &[Vec<String>]) {
        // No columns (an empty list, or items that aren't objects): there
        // is nothing to line up.
        if header.is_empty() {
            return;
        }
        let indent = self.rich().then(|| {
            let width = terminal::size().map_or(0, |(columns, _)| usize::from(columns));
            (self.style.column(), width)
        });
        out!("{}", render_table(header, rows, indent));
    }

    /// Runs `work` on a thread while the mascot glances around with
    /// `message`. Without rich output it just runs `work`.
    pub fn check<T: Send + 'static>(
        self,
        message: &str,
        work: impl FnOnce() -> Result<T> + Send + 'static,
    ) -> Result<T> {
        // The animation reads keys (Ctrl+C stops the wait), so it needs a
        // terminal on stdin too: `coolify server list < /dev/null` and a
        // token piped to `context add` have none, and just do the work.
        if !self.rich() || !self.can_prompt {
            return work();
        }
        let Ok(raw) = Raw::enter() else {
            return work();
        };
        let mut region = Region::default();
        let result = animate_checking(work, self.style.frame_time(), |frame| {
            region.draw(&[style::checking_line(self.style, self, frame, message)])
        });
        let _ = region.clear();
        drop(raw);
        match result {
            Ok(Some(result)) => result,
            Ok(None) => Err(Error::cancelled("Stopped. Nothing was changed.")),
            Err(e) => Err(Error::config("The terminal stopped working.").cause(e.to_string())),
        }
    }

    /// The opening of a flow: the mascot in its box typing `message`, or
    /// the style's still version. Rich only.
    pub fn banner(self, face: Face, message: &str) {
        self.play(&[face.text(self.unicode)], face.tone(), message, false);
    }

    /// The end of a flow: the mascot puts on its sunglasses, or the style's
    /// closing line. Rich only.
    pub fn celebrate(self, message: &str) {
        self.play(
            &mascot::success_frames(self.unicode),
            Tone::Purple,
            message,
            true,
        );
    }

    fn play(self, frames: &[&str], tone: Tone, message: &str, closing: bool) {
        if !self.rich() {
            return;
        }
        if self.style != Style::Coolify {
            let lines = opening_or_closing(self, frames, tone, message, closing);
            outln!("{}", lines.join("\n"));
            return;
        }
        let mut region = Region::default();
        // Like `check`: no animation without a terminal on stdin.
        if let (true, Ok(raw)) = (self.can_prompt, Raw::enter()) {
            let _ = play_banner(&mut region, self, frames, tone, message);
            drop(raw);
        } else {
            let last = frames[frames.len() - 1];
            outln!("{}\n", banner_lines(self, last, tone, message).join("\n"));
        }
    }

    /// Lines that stay on the screen, such as a checklist. Rich only.
    pub fn lines(self, lines: &[String]) {
        if self.rich() {
            outln!("{}", lines.join("\n"));
        }
    }

    /// Prints a problem that does not stop the command. In JSON mode it is
    /// `{"warning":{…}}`, so scripts don't take it for the command's error.
    pub fn warn(self, warning: &Error) {
        if self.mode == Mode::Json {
            errln!("{}", warning.to_json_as("warning", self.verbose));
        } else {
            self.error(warning);
        }
    }

    /// Prints an error and its next step on stderr in the right format.
    pub fn error(self, error: &Error) {
        if self.mode == Mode::Json {
            errln!("{}", error.to_json(self.verbose));
            return;
        }
        let lines = if self.rich() && io::stderr().is_terminal() {
            style::error(self.style, self, error)
        } else {
            let mut lines = vec![error.message().to_owned()];
            if let Some(hint) = error.next_step() {
                lines.push(format!("hint: {hint}"));
            }
            if let (true, Some(cause)) = (self.verbose, error.raw_cause()) {
                lines.push(format!("cause: {cause}"));
            }
            lines
        };
        errln!("{}", lines.join("\n"));
    }
}

/// Server text made safe for one line of a terminal or a table: control
/// characters and bidi overrides become escapes (`\t`, `\n`, `\u{1b}`),
/// so text can't break a row or control the terminal. Everything else,
/// quotes and backslashes too, stays as it is.
pub fn safe(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        let bidi = matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}');
        if c.is_control() || bidi {
            out.extend(c.escape_default());
        } else {
            out.push(c);
        }
    }
    out
}

/// Prints one plain line on stdout (a result line, or a UUID for scripts),
/// with server text made safe.
pub fn line(text: &str) {
    outln!("{}", safe_lines(text));
}

/// Each line of a message made `safe`. Result lines and notes hold server
/// text (a name, a UUID), and every one of them is printed through here.
fn safe_lines(text: &str) -> String {
    text.split('\n').map(safe).collect::<Vec<_>>().join("\n")
}

/// Set by `--format pretty`: JSON output is indented.
static PRETTY: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Set when JSON goes to a terminal: see `json_escaped`.
static JSON_TERMINAL: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Escapes terminal control characters in JSON output from now on. Call
/// it when `--format json` or `pretty` writes to a terminal.
pub fn set_json_terminal() {
    JSON_TERMINAL.store(true, std::sync::atomic::Ordering::Relaxed);
}

/// The `Ui` of this run, for the few places that have no `Ui` argument.
static CURRENT: std::sync::OnceLock<Ui> = std::sync::OnceLock::new();

pub fn set_current(ui: Ui) {
    let _ = CURRENT.set(ui);
}

pub fn current() -> Option<Ui> {
    CURRENT.get().copied()
}

/// Indents every JSON text that is written from now on (`--format pretty`).
pub fn set_pretty() {
    PRETTY.store(true, std::sync::atomic::Ordering::Relaxed);
}

/// Writes to stdout for the `out!` and `outln!` macros. When the reader of
/// a pipe is gone (`coolify … | head`), the CLI stops quietly with exit
/// code 0, like ripgrep and fd. Other write errors end it with code 1.
pub fn write_out(args: std::fmt::Arguments) {
    let indent = PRETTY.load(std::sync::atomic::Ordering::Relaxed);
    let terminal = JSON_TERMINAL.load(std::sync::atomic::Ordering::Relaxed);
    if !indent && !terminal {
        emit(|stdout| stdout.write_fmt(args));
        return;
    }
    let mut text = args.to_string();
    if indent {
        text = pretty(&text);
    }
    if terminal {
        text = json_escaped(&text);
    }
    write_text(&text);
}

/// JSON text with the characters that JSON leaves as they are, but a
/// terminal acts on (DEL, the C1 controls, bidi overrides), written as
/// `\u` escapes. The JSON stays valid and means the same.
fn json_escaped(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        let bidi = matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}');
        if (c.is_control() && c != '\n') || bidi {
            let _ = std::fmt::Write::write_fmt(&mut out, format_args!("\\u{:04x}", u32::from(c)));
        } else {
            out.push(c);
        }
    }
    out
}

/// Writes text to stdout as it is, also with `--format pretty`: log lines
/// that happen to be JSON stay one line each.
pub fn write_text(text: &str) {
    emit(|stdout| stdout.write_all(text.as_bytes()));
}

fn emit(write: impl FnOnce(&mut io::StdoutLock<'static>) -> io::Result<()>) {
    let mut stdout = io::stdout().lock();
    if let Err(error) = write(&mut stdout).and_then(|()| stdout.flush()) {
        restore();
        if error.kind() != io::ErrorKind::BrokenPipe {
            errln!("Couldn't write the output: {error}");
            std::process::exit(1);
        }
        std::process::exit(0);
    }
}

/// The text with a JSON object or array indented by two spaces; other text
/// as it is. Every JSON value of the CLI is one write, so each write is
/// checked on its own. Only whitespace changes: keys, their order, and
/// numbers stay exactly as written.
fn pretty(text: &str) -> String {
    let json = text.trim();
    if !json.starts_with(['{', '[']) || serde_json::from_str::<serde::de::IgnoredAny>(json).is_err()
    {
        return text.to_owned();
    }
    let mut out = String::with_capacity(json.len() * 2);
    let mut depth = 0usize;
    let (mut in_string, mut escaped) = (false, false);
    let newline = |out: &mut String, depth: usize| {
        out.push('\n');
        out.push_str(&"  ".repeat(depth));
    };
    let mut chars = json.chars().peekable();
    while let Some(c) = chars.next() {
        if in_string {
            out.push(c);
            if escaped {
                escaped = false;
            } else if c == '\\' {
                escaped = true;
            } else if c == '"' {
                in_string = false;
            }
            continue;
        }
        match c {
            '"' => {
                in_string = true;
                out.push(c);
            }
            '{' | '[' => {
                while chars.peek().is_some_and(char::is_ascii_whitespace) {
                    chars.next();
                }
                let close = if c == '{' { '}' } else { ']' };
                out.push(c);
                if chars.peek() == Some(&close) {
                    chars.next();
                    out.push(close);
                } else {
                    depth += 1;
                    // Indenting costs depth² bytes; JSON this deep isn't a
                    // real answer, so it stays as it is.
                    if depth > 128 {
                        return text.to_owned();
                    }
                    newline(&mut out, depth);
                }
            }
            '}' | ']' => {
                depth = depth.saturating_sub(1);
                newline(&mut out, depth);
                out.push(c);
            }
            ',' => {
                out.push(',');
                newline(&mut out, depth);
            }
            ':' => out.push_str(": "),
            c if c.is_ascii_whitespace() => {}
            c => out.push(c),
        }
    }
    if text.ends_with('\n') {
        out.push('\n');
    }
    out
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
        raw()?;
        Ok(Self)
    }
}

/// True while the terminal is in raw mode.
static RAW: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

fn raw() -> io::Result<()> {
    terminal::enable_raw_mode()?;
    RAW.store(true, std::sync::atomic::Ordering::Relaxed);
    #[cfg(unix)]
    end_when_the_terminal_is_gone();
    let mut out = io::stdout();
    let _ = execute!(out, cursor::Hide);
    // Not every Windows console supports bracketed paste.
    let _ = execute!(out, EnableBracketedPaste);
    Ok(())
}

/// A terminal can go away without a hangup signal: the CLI ran under
/// `nohup`, in `docker exec`, or in a session without a controlling
/// terminal. The key reader of crossterm (0.29.0) then reads "end of
/// input" in a loop without a wait, at 100% CPU, and never returns, so
/// nothing in the thread that called it can stop it. This thread looks at
/// the terminal four times a second while a prompt or an animation runs,
/// and ends the process as a hangup signal would.
#[cfg(unix)]
fn end_when_the_terminal_is_gone() {
    use std::os::fd::AsFd;
    static WATCH: std::sync::Once = std::sync::Once::new();
    WATCH.call_once(|| {
        // A write of nothing shows no text, and fails when the terminal is
        // gone. (Linux also stops calling it a terminal then; macOS doesn't.)
        let Ok(terminal) = io::stdout().as_fd().try_clone_to_owned() else {
            return;
        };
        let mut terminal = std::fs::File::from(terminal);
        thread::spawn(move || {
            loop {
                thread::sleep(Duration::from_millis(250));
                let raw = RAW.load(std::sync::atomic::Ordering::Relaxed);
                if raw && (terminal.write(&[]).is_err() || !io::stdin().is_terminal()) {
                    // 128 + SIGHUP. There is no terminal to put back.
                    std::process::exit(129);
                }
            }
        });
    });
}

/// True for Ctrl+Z.
pub(crate) fn is_suspend(event: &Event) -> bool {
    matches!(event, Event::Key(key)
        if key.kind == KeyEventKind::Press
            && key.code == KeyCode::Char('z')
            && key.modifiers.contains(KeyModifiers::CONTROL))
}

/// Stops the process as Ctrl+Z does outside raw mode, where the key is
/// only a key. The terminal is normal while the process is stopped, and
/// raw again when the shell continues it (`fg`).
#[cfg(unix)]
pub(crate) fn suspend() -> io::Result<()> {
    restore();
    signal_hook::low_level::emulate_default_handler(signal_hook::consts::SIGTSTP)?;
    raw()
}

#[cfg(not(unix))]
pub(crate) fn suspend() -> io::Result<()> {
    Ok(())
}

impl Drop for Raw {
    fn drop(&mut self) {
        restore();
    }
}

/// A signal such as SIGTERM ends the process without running `Drop`, so
/// raw mode would stay on in the shell. This thread restores the terminal
/// first, then ends the process with the signal's default action, so the
/// parent sees the signal as the cause.
#[cfg(unix)]
fn restore_on_signal() {
    use signal_hook::{
        consts::{SIGHUP, SIGINT, SIGQUIT, SIGTERM},
        iterator::Signals,
    };
    let Ok(mut signals) = Signals::new([SIGTERM, SIGHUP, SIGINT, SIGQUIT]) else {
        return;
    };
    std::thread::spawn(move || {
        if let Some(signal) = signals.forever().next() {
            restore();
            let _ = signal_hook::low_level::emulate_default_handler(signal);
            // Only if the default action did not end the process.
            std::process::exit(128 + signal);
        }
    });
}

/// Puts the terminal back: cursor visible, raw mode off. Also runs from the
/// panic hook and on a kill signal, so a crash never leaves a broken
/// terminal.
pub(crate) fn restore() {
    // Outside raw mode there is nothing to put back. A write here would
    // also wait for stdout while the main thread is blocked in a write
    // (output paused with Ctrl+S), so a kill signal would do nothing.
    if !RAW.swap(false, std::sync::atomic::Ordering::Relaxed) {
        return;
    }
    let mut out = io::stdout();
    let _ = execute!(out, DisableBracketedPaste, cursor::Show);
    let _ = terminal::disable_raw_mode();
}

/// The width of the terminal. Some terminals (CI, editors) report a width
/// of 0: then it is 80.
fn columns() -> usize {
    match terminal::size() {
        Ok((columns, _)) if columns > 0 => usize::from(columns),
        _ => 80,
    }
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
        let columns = columns();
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

/// Runs `work` on a thread and calls `draw` with the next frame number
/// every `frame_time`. Returns `None` if the user pressed Ctrl+C or Esc;
/// the thread then ends on its own.
pub(crate) fn animate_checking<T: Send + 'static>(
    work: impl FnOnce() -> T + Send + 'static,
    frame_time: Duration,
    mut draw: impl FnMut(usize) -> io::Result<()>,
) -> io::Result<Option<T>> {
    let (sender, receiver) = mpsc::channel();
    thread::spawn(move || {
        let _ = sender.send(work());
    });
    let mut frame = 0;
    let mut next = Instant::now();
    loop {
        if Instant::now() >= next {
            draw(frame)?;
            frame += 1;
            next += frame_time;
        }
        match receiver.try_recv() {
            Ok(value) => return Ok(Some(value)),
            Err(mpsc::TryRecvError::Disconnected) => {
                return Err(io::Error::other("The check stopped unexpectedly."));
            }
            Err(mpsc::TryRecvError::Empty) => {}
        }
        // A short wait for keys: the answer shows at most 5 ms after it
        // arrives, instead of waiting out a longer poll.
        if event::poll(Duration::from_millis(5))? {
            let event = event::read()?;
            if is_cancel(&event) {
                return Ok(None);
            }
            keep(event);
        }
    }
}

/// The still opening or closing lines of the styles without the animated
/// banner, with the line under them.
pub(crate) fn opening_or_closing(
    ui: Ui,
    frames: &[&str],
    tone: Tone,
    message: &str,
    closing: bool,
) -> Vec<String> {
    let mut lines = if closing {
        style::closing(ui.style, ui, message)
    } else {
        style::banner(ui.style, ui, frames[0], tone, message)
    };
    match ui.style.gap(ui) {
        Some(gap) if !closing => lines.push(gap),
        _ => lines.push(String::new()),
    }
    lines
}

/// The mascot's box, like Astro's Houston, with `coolify` on top and the
/// message beside it.
///
/// ```text
/// ╭────────╮  coolify
/// │ ( •_•) │  hey, let's connect a Coolify instance.
/// ╰────────╯
/// ```
pub(crate) fn banner_lines(ui: Ui, face: &str, tone: Tone, message: &str) -> Vec<String> {
    let (corner, side, h) = if ui.unicode {
        (["╭", "╮", "╰", "╯"], "│", "─")
    } else {
        (["+", "+", "+", "+"], "|", "-")
    };
    let bar = h.repeat(theme::width(face) + 2);
    vec![
        format!(
            "{}  {}",
            paint(&format!("{}{bar}{}", corner[0], corner[1]), Tone::Dim),
            strong("Coolify", Tone::Purple)
        ),
        format!(
            "{} {} {}  {}",
            paint(side, Tone::Dim),
            paint(face, tone),
            paint(side, Tone::Dim),
            paint(message, Tone::Bright)
        ),
        paint(&format!("{}{bar}{}", corner[2], corner[3]), Tone::Dim),
    ]
}

thread_local! {
    /// Keys typed while an animation or a check ran. The next prompt gets
    /// them first, so what people type ahead is not lost.
    static TYPED_AHEAD: std::cell::RefCell<std::collections::VecDeque<Event>> =
        const { std::cell::RefCell::new(std::collections::VecDeque::new()) };
}

/// Keeps a typed key or a paste for the next prompt.
fn keep(event: Event) {
    if matches!(event, Event::Key(_) | Event::Paste(_)) {
        TYPED_AHEAD.with(|queue| queue.borrow_mut().push_back(event));
    }
}

/// The next terminal event: what was typed ahead first.
pub(crate) fn next_event() -> io::Result<Event> {
    match TYPED_AHEAD.with(|queue| queue.borrow_mut().pop_front()) {
        Some(event) => Ok(event),
        None => event::read(),
    }
}

/// Waits for `time`. Returns true if the user pressed a key: Ctrl+C or Esc
/// to skip the animation, or any other key, which the next prompt gets.
fn pause(time: Duration) -> io::Result<bool> {
    let deadline = Instant::now() + time;
    while let Some(left) = deadline.checked_duration_since(Instant::now()) {
        if event::poll(left)? {
            let event = event::read()?;
            if !is_cancel(&event) {
                keep(event);
            }
            return Ok(true);
        }
    }
    Ok(false)
}

/// Types `message` beside the first face, then plays the other faces, and
/// leaves the last frame with a blank line under it. Ctrl+C or Esc skips to
/// the end: an animation never stops work that is done.
pub(crate) fn play_banner(
    region: &mut Region,
    ui: Ui,
    frames: &[&str],
    tone: Tone,
    message: &str,
) -> io::Result<()> {
    let chars: Vec<char> = message.chars().collect();
    // Typing takes at most about 450 ms, however long the message is.
    let step = Duration::from_millis((450 / chars.len().max(1) as u64).clamp(4, 18));
    let mut skip = false;
    for typed in 1..=chars.len() {
        let text: String = chars[..typed].iter().collect();
        region.draw(&banner_lines(ui, frames[0], tone, &text))?;
        if pause(step)? {
            skip = true;
            break;
        }
    }
    if !skip {
        for face in &frames[1..] {
            if pause(SUCCESS_FRAME)? {
                break;
            }
            region.draw(&banner_lines(ui, face, tone, message))?;
        }
    }
    region.draw(&banner_lines(ui, frames[frames.len() - 1], tone, message))?;
    region.finish()?;
    let mut out = io::stdout().lock();
    write!(out, "\r\n")?;
    out.flush()
}

/// What happened, as a list of finished tasks, in the UI's style.
pub fn checklist(ui: Ui, title: &str, items: &[String]) -> Vec<String> {
    style::checklist(ui.style, ui, title, items)
}

/// The commands to try next, in the UI's style.
pub fn next(ui: Ui, commands: &[(&str, &str)]) -> Vec<String> {
    style::next(ui.style, ui, commands)
}

/// `indent` is the column that a rich table starts at, with the width of
/// the terminal (0: unknown, no limit); `None` is the plain format.
fn render_table(header: &[&str], rows: &[Vec<String>], indent: Option<(usize, usize)>) -> String {
    let mut out = String::new();
    let Some((indent, limit)) = indent else {
        out.push_str(&header.join("\t"));
        out.push('\n');
        for row in rows {
            out.push_str(&row.join("\t"));
            out.push('\n');
        }
        return out;
    };
    let mut widths: Vec<usize> = (0..header.len())
        .map(|i| {
            rows.iter()
                .map(|row| theme::width(&row[i]))
                .chain([theme::width(header[i])])
                .max()
                .unwrap_or(0)
        })
        .collect();
    // A table wider than the terminal would wrap into unreadable lines:
    // the widest columns give up width, and their long cells end in `…`.
    // Columns with styled cells (the dim UUIDs) stay whole.
    let styled: Vec<bool> = (0..header.len())
        .map(|i| rows.iter().any(|row| row[i].contains('\x1b')))
        .collect();
    let gaps = indent + 3 * header.len().saturating_sub(1);
    while limit > 0 && gaps + widths.iter().sum::<usize>() > limit {
        let widest = (0..widths.len())
            .filter(|&i| !styled[i] && widths[i] > MIN_COLUMN.max(theme::width(header[i])))
            .max_by_key(|&i| widths[i]);
        match widest {
            Some(i) => widths[i] -= 1,
            None => break,
        }
    }
    let line = |cells: Vec<String>| {
        let last = cells.len() - 1;
        let text = cells
            .iter()
            .enumerate()
            .map(|(i, cell)| {
                let cell = shorten(cell, widths[i]);
                let pad = if i == last {
                    0
                } else {
                    widths[i].saturating_sub(theme::width(&cell))
                };
                format!("{cell}{}", " ".repeat(pad))
            })
            .collect::<Vec<_>>()
            .join("   ");
        format!("{}{}\n", " ".repeat(indent), text.trim_end())
    };
    out.push_str(&line(header.iter().map(|h| paint(h, Tone::Dim)).collect()));
    for row in rows {
        out.push_str(&line(row.clone()));
    }
    out
}

/// The narrowest that a column gets when a table doesn't fit.
const MIN_COLUMN: usize = 8;

/// The cell cut to `width` columns, with `…` for the part that is gone.
/// A styled cell stays as it is.
fn shorten(cell: &str, width: usize) -> String {
    if cell.contains('\x1b') || theme::width(cell) <= width {
        return cell.to_owned();
    }
    let mut out = String::new();
    let mut used = 0;
    for c in cell.chars() {
        let w = unicode_width::UnicodeWidthChar::width(c).unwrap_or(0);
        if used + w + 1 > width {
            break;
        }
        out.push(c);
        used += w;
    }
    out.push('…');
    out
}

#[cfg(test)]
mod tests {
    #[test]
    fn pretty_indents_only_json_objects_and_arrays() {
        assert_eq!(
            super::pretty("{\"a\":[1]}\n"),
            "{\n  \"a\": [\n    1\n  ]\n}\n"
        );
        assert_eq!(super::pretty("[]"), "[]");
        for text in ["plain text\n", "42\n", "\"s\"\n", "{broken\n", ""] {
            assert_eq!(super::pretty(text), text);
        }
        let deep = format!("{}{}", "[".repeat(200), "]".repeat(200));
        assert_eq!(super::pretty(&deep), deep);
        assert_eq!(
            super::json_escaped("{\"a\":\"x\u{9b}2J\u{202e}\u{7f}\"}\n"),
            "{\"a\":\"x\\u009b2J\\u202e\\u007f\"}\n"
        );
        // Only whitespace changes: order, duplicate keys, numbers, and
        // escapes stay as sent.
        let raw =
            r#"{"z":1,"a":12345678901234567890123,"e":1e5,"z":2,"s":"a\"{,}[]:b","o":{ },"l":[ ]}"#;
        assert_eq!(
            super::pretty(raw),
            "{\n  \"z\": 1,\n  \"a\": 12345678901234567890123,\n  \"e\": 1e5,\n  \"z\": 2,\n  \"s\": \"a\\\"{,}[]:b\",\n  \"o\": {},\n  \"l\": []\n}"
        );
    }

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
            render_table(&["NAME", "URL", "DEFAULT"], &rows(), None),
            "NAME\tURL\tDEFAULT\na\thttps://a.example\ttrue\nlonger\thttps://b\tfalse\n"
        );
    }

    #[test]
    fn rich_table_lines_up_with_the_message_column() {
        let pad = " ".repeat(10);
        assert_eq!(
            render_table(&["NAME", "URL", "DEFAULT"], &rows(), Some((10, 0))),
            format!(
                "{pad}NAME     URL                 DEFAULT\n\
                 {pad}a        https://a.example   true\n\
                 {pad}longer   https://b           false\n"
            )
        );
    }

    #[test]
    fn rich_tables_fit_the_terminal() {
        let rows = vec![
            vec![
                "shop".to_owned(),
                "https://a-very-long-domain-name.example.com".to_owned(),
                "running".to_owned(),
            ],
            vec![
                "日本語のとても長い名前のアプリ".to_owned(),
                "https://b.example".to_owned(),
                "exited".to_owned(),
            ],
        ];
        let table = super::render_table(&["NAME", "DOMAINS", "STATUS"], &rows, Some((10, 50)));
        for line in table.lines() {
            assert!(
                super::theme::width(line) <= 50,
                "{} wide: {line}",
                super::theme::width(line)
            );
        }
        assert!(table.contains('…'), "{table}");
        assert!(
            table.contains("running") && table.contains("exited"),
            "{table}"
        );
        // A terminal too narrow for the smallest table keeps the columns
        // at their least width instead of looping or panicking.
        let narrow = super::render_table(&["NAME", "DOMAINS", "STATUS"], &rows, Some((10, 5)));
        assert_eq!(narrow.lines().count(), 3);
        assert_eq!(super::shorten("abcdef", 4), "abc…");
        assert_eq!(super::shorten("abc", 4), "abc");
    }
}

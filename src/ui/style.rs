//! Output styles. A style decides how steps, banners, checklists, and
//! messages look; commands only say what to show. Every function here
//! returns lines, so each style can be checked without a terminal.

use super::{
    Face, Ui, mascot,
    theme::{self, Badge, Tone, badge, chip, paint, strong},
};
use crate::error::{Error, Kind};
use clap::ValueEnum;
use std::time::Duration;

mod boxed;
mod chat;
mod cloud;
mod emoji;
mod receipt;
mod tree;

/// How rich output looks. Plain output for scripts is the same in every
/// style.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, ValueEnum)]
pub enum Style {
    /// The mascot, step labels, and a checklist, like Astro's installer.
    #[default]
    Coolify,
    /// One quiet line per step, like Vercel's CLI.
    Minimal,
    /// A connected gutter, like the Svelte and Nuxt installers.
    Clack,
    /// An ASCII boot log with [ OK ] and [FAIL].
    Retro,
    /// A version header, `?` prompts, and emoji lines, like Cloudflare's
    /// Wrangler.
    Cloud,
    /// Rounded boxes and `◈` steps, like the Netlify CLI.
    Boxed,
    /// An emoji on every line, like the Vue CLI.
    Emoji,
    /// Speech bubbles, like a messaging app: the mascot asks on the left,
    /// your answers appear on the right.
    Chat,
    /// A printed shop receipt with dotted leaders and a status total.
    Receipt,
    /// A file tree: each step is a branch, its answer hangs off it.
    Tree,
}

/// What the user sees under the "Fix it" problem state.
const FIX: &str = "Fix it and press Enter";

impl Style {
    pub const ALL: [Self; 10] = [
        Self::Coolify,
        Self::Minimal,
        Self::Clack,
        Self::Retro,
        Self::Cloud,
        Self::Boxed,
        Self::Emoji,
        Self::Chat,
        Self::Receipt,
        Self::Tree,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::Coolify => "coolify",
            Self::Minimal => "minimal",
            Self::Clack => "clack",
            Self::Retro => "retro",
            Self::Cloud => "cloud",
            Self::Boxed => "boxed",
            Self::Emoji => "emoji",
            Self::Chat => "chat",
            Self::Receipt => "receipt",
            Self::Tree => "tree",
        }
    }

    pub fn about(self) -> &'static str {
        match self {
            Self::Coolify => "Mascot, step labels, and a checklist",
            Self::Minimal => "One quiet line per step",
            Self::Clack => "A connected gutter of steps",
            Self::Retro => "ASCII boot log with [ OK ] and [FAIL]",
            Self::Cloud => "Version header, prompts, and emoji lines",
            Self::Boxed => "Rounded boxes around the key moments",
            Self::Emoji => "An emoji on every line",
            Self::Chat => "Speech bubbles, like a messaging app",
            Self::Receipt => "A printed receipt with dotted leaders",
            Self::Tree => "A file tree of branches and answers",
        }
    }

    pub fn parse(name: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|style| style.name().eq_ignore_ascii_case(name.trim()))
    }

    /// Retro and receipt are ASCII on every terminal; the others follow the
    /// terminal.
    pub fn unicode(self, ui: Ui) -> bool {
        !matches!(self, Self::Retro | Self::Receipt) && ui.unicode()
    }

    /// Where messages, notes, and tables start.
    pub fn column(self) -> usize {
        match self {
            Self::Coolify | Self::Chat => mascot::COLUMN,
            Self::Minimal | Self::Cloud | Self::Boxed | Self::Tree => 2,
            Self::Receipt => 5,
            Self::Clack | Self::Emoji => 3,
            Self::Retro => 7,
        }
    }

    /// The time between two frames of the checking animation.
    pub fn frame_time(self) -> Duration {
        Duration::from_millis(match self {
            Self::Coolify | Self::Chat => return mascot::CHECK_FRAME,
            Self::Minimal | Self::Cloud | Self::Boxed => 80,
            Self::Clack => 120,
            Self::Retro => 150,
            Self::Emoji | Self::Tree => 100,
            Self::Receipt => 250,
        })
    }

    /// The line under a finished step, if the style has one.
    pub fn gap(self, ui: Ui) -> Option<String> {
        match self {
            Self::Coolify | Self::Chat => Some(String::new()),
            Self::Clack => Some(paint(self.g(ui, "│", "|"), Tone::Purple)),
            Self::Tree => Some(tree::gap(ui)),
            Self::Minimal
            | Self::Retro
            | Self::Cloud
            | Self::Boxed
            | Self::Emoji
            | Self::Receipt => None,
        }
    }

    fn g(self, ui: Ui, unicode: &'static str, ascii: &'static str) -> &'static str {
        if self.unicode(ui) { unicode } else { ascii }
    }

    fn pad(self) -> String {
        " ".repeat(self.column())
    }
}

/// A question, as a step shows it.
pub struct Question<'a> {
    pub label: &'a str,
    pub text: &'a str,
    /// A link after the question: (address, text).
    pub link: Option<&'a (String, String)>,
}

/// What a step shows. Text in `Editing` and `Problem` is already styled
/// (it holds the caret).
pub enum View<'a> {
    Editing(&'a str),
    Checking {
        answer: &'a str,
        frame: usize,
        message: &'a str,
    },
    Problem {
        input: &'a str,
        message: &'a str,
        cause: Option<&'a str>,
    },
    Done {
        answer: &'a str,
        reaction: Option<(Face, &'a str)>,
    },
}

fn link(style: Style, ui: Ui, question: &Question) -> String {
    question.link.map_or_else(String::new, |(url, text)| {
        let dot = style.g(ui, "·", "-");
        format!(" {} {}", paint(dot, Tone::Dim), theme::link(url, text))
    })
}

fn cause_line(style: Style, ui: Ui, cause: Option<&str>) -> Option<String> {
    match (ui.verbose(), cause) {
        (true, Some(cause)) => Some(format!(
            "{}{}",
            style.pad(),
            paint(&format!("cause: {cause}"), Tone::Dim)
        )),
        _ => None,
    }
}

/// The glyph of one checking frame, colored.
pub fn spinner(style: Style, ui: Ui, frame: usize) -> String {
    let pick = |frames: &[&str]| frames[frame % frames.len()].to_owned();
    let text = match style {
        Style::Coolify | Style::Chat => {
            let face = mascot::CHECKING[frame % mascot::CHECKING.len()];
            face.text(ui.unicode()).to_owned()
        }
        Style::Minimal | Style::Cloud if style.unicode(ui) => {
            pick(&["⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧", "⠇", "⠏"])
        }
        Style::Clack if style.unicode(ui) => pick(&["◒", "◐", "◓", "◑"]),
        Style::Boxed if style.unicode(ui) => pick(&["⣾", "⣽", "⣻", "⢿", "⡿", "⣟", "⣯", "⣷"]),
        Style::Emoji if style.unicode(ui) => {
            pick(&["🌑", "🌒", "🌓", "🌔", "🌕", "🌖", "🌗", "🌘"])
        }
        Style::Tree if style.unicode(ui) => pick(&["⠁", "⠂", "⠄", "⡀", "⢀", "⠠", "⠐", "⠈"]),
        Style::Minimal
        | Style::Clack
        | Style::Cloud
        | Style::Boxed
        | Style::Emoji
        | Style::Tree => pick(&["|", "/", "-", "\\"]),
        Style::Receipt => pick(&["   ", ".  ", ".. ", "..."]),
        Style::Retro => pick(&["[.   ]", "[..  ]", "[... ]", "[ ...]", "[  ..]", "[   .]"]),
    };
    paint(&text, Tone::Purple)
}

/// A status line: a symbol for `face`, then the message at the style's
/// column. Used for messages outside of steps and for errors.
pub fn say(style: Style, ui: Ui, face: Face, text: &str) -> String {
    let message = paint(text, Tone::Bright);
    let (symbol, tone) = match (style, face) {
        (Style::Coolify | Style::Chat, _) => {
            return format!("{}{message}", face.render(ui.unicode()));
        }
        (Style::Minimal, Face::Problem) => (style.g(ui, "✗", "x"), Tone::Rose),
        (Style::Minimal, Face::Cancelled) => (style.g(ui, "–", "-"), Tone::Dim),
        (Style::Minimal, Face::Found | Face::Happy) => (style.g(ui, "✓", "v"), Tone::Green),
        (Style::Minimal, _) => (style.g(ui, "•", "*"), Tone::Purple),
        (Style::Clack, Face::Problem) => (style.g(ui, "▲", "!"), Tone::Rose),
        (Style::Clack, Face::Cancelled) => (style.g(ui, "■", "x"), Tone::Dim),
        (Style::Clack, _) => (style.g(ui, "◇", "o"), Tone::Purple),
        (Style::Retro, Face::Problem) => ("[FAIL]", Tone::Rose),
        (Style::Retro, Face::Cancelled) => ("[STOP]", Tone::Dim),
        (Style::Retro, Face::Found | Face::Happy) => ("[ OK ]", Tone::Green),
        (Style::Retro, _) => ("[INFO]", Tone::Purple),
        (Style::Cloud, Face::Problem) => return cloud::error_line(ui, text),
        (Style::Cloud, _) => cloud::symbol(ui, face),
        (Style::Boxed, _) => boxed::symbol(ui, face),
        (Style::Emoji, _) => emoji::symbol(ui, face),
        (Style::Receipt, _) => receipt::symbol(face),
        (Style::Tree, _) => tree::symbol(ui, face),
    };
    let space = " ".repeat(style.column() - theme::width(symbol));
    format!("{}{space}{message}", paint(symbol, tone))
}

/// The line that animates while a check runs outside of a step.
pub fn checking_line(style: Style, ui: Ui, frame: usize, message: &str) -> String {
    let glyph = spinner(style, ui, frame);
    let space = " ".repeat(style.column().saturating_sub(theme::width(&glyph)).max(1));
    format!("{glyph}{space}{}", paint(message, Tone::Bright))
}

/// An error and its next step, in the style's look.
pub fn error(style: Style, ui: Ui, error: &Error) -> Vec<String> {
    let face = if error.kind() == Kind::Cancelled {
        Face::Cancelled
    } else {
        Face::Problem
    };
    let mut lines = vec![say(style, ui, face, error.message())];
    if let Some(hint) = error.next_step() {
        lines.push(format!("{}{}", style.pad(), paint(hint, Tone::Dim)));
    }
    lines.extend(cause_line(style, ui, error.raw_cause()));
    lines
}

/// One step of an interactive flow.
pub fn step(style: Style, ui: Ui, question: &Question, view: &View) -> Vec<String> {
    match style {
        Style::Coolify => coolify_step(ui, question, view),
        Style::Minimal => minimal_step(ui, question, view),
        Style::Clack => clack_step(ui, question, view),
        Style::Retro => retro_step(ui, question, view),
        Style::Cloud => cloud::step(ui, question, view),
        Style::Boxed => boxed::step(ui, question, view),
        Style::Emoji => emoji::step(ui, question, view),
        Style::Chat => chat::step(ui, question, view),
        Style::Receipt => receipt::step(ui, question, view),
        Style::Tree => tree::step(ui, question, view),
    }
}

fn coolify_step(ui: Ui, question: &Question, view: &View) -> Vec<String> {
    let style = Style::Coolify;
    let pad = style.pad();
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
        link(style, ui, question)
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
                spinner(style, ui, *frame),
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
            lines.extend(cause_line(style, ui, *cause));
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

fn minimal_step(ui: Ui, question: &Question, view: &View) -> Vec<String> {
    let style = Style::Minimal;
    let ask = |tone: Tone, rest: &str| {
        format!(
            "{} {}{} {} {rest}",
            strong("?", tone),
            paint(question.text, Tone::Bright),
            link(style, ui, question),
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
                style.pad(),
                spinner(style, ui, *frame),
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
                    style.pad(),
                    paint(style.g(ui, "✗", "x"), Tone::Rose),
                    paint(message, Tone::Bright),
                    paint(FIX, Tone::Dim)
                ),
            ];
            lines.extend(cause_line(style, ui, *cause));
            lines
        }
        View::Done { answer, .. } => vec![format!(
            "{} {} {}",
            paint(style.g(ui, "✓", "v"), Tone::Green),
            paint(question.text, Tone::Bright),
            paint(answer, Tone::Dim)
        )],
    }
}

fn clack_step(ui: Ui, question: &Question, view: &View) -> Vec<String> {
    let style = Style::Clack;
    let bar = paint(style.g(ui, "│", "|"), Tone::Purple);
    let end = paint(style.g(ui, "└", "+"), Tone::Purple);
    let head = |symbol: &str, tone: Tone, text_tone: Tone| {
        format!(
            "{}  {}{}",
            paint(symbol, tone),
            paint(question.text, text_tone),
            link(style, ui, question)
        )
    };
    match view {
        View::Editing(body) => vec![
            head(style.g(ui, "◆", "*"), Tone::Purple, Tone::Bright),
            format!("{bar}  {body}"),
            end,
        ],
        View::Checking {
            answer,
            frame,
            message,
        } => vec![
            head(style.g(ui, "◇", "o"), Tone::Purple, Tone::Bright),
            format!("{bar}  {}", paint(answer, Tone::Bright)),
            format!(
                "{}  {}",
                spinner(style, ui, *frame),
                paint(message, Tone::Bright)
            ),
        ],
        View::Problem {
            input,
            message,
            cause,
        } => {
            let mut lines = vec![
                head(style.g(ui, "▲", "!"), Tone::Rose, Tone::Bright),
                format!("{bar}  {input}"),
                format!(
                    "{}  {}   {}",
                    paint(style.g(ui, "└", "+"), Tone::Rose),
                    paint(message, Tone::Rose),
                    paint(FIX, Tone::Dim)
                ),
            ];
            lines.extend(cause_line(style, ui, *cause));
            lines
        }
        View::Done { answer, .. } => vec![
            head(style.g(ui, "◇", "o"), Tone::Purple, Tone::Dim),
            format!("{bar}  {}", paint(answer, Tone::Dim)),
        ],
    }
}

fn retro_step(ui: Ui, question: &Question, view: &View) -> Vec<String> {
    let style = Style::Retro;
    let pad = style.pad();
    let head = format!(
        "{} {}{}",
        paint("[ ?? ]", Tone::Purple),
        paint(question.text, Tone::Bright),
        link(style, ui, question)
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
                spinner(style, ui, *frame),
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
            lines.extend(cause_line(style, ui, *cause));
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

/// A list to pick from, with the arrow on `selected`.
pub fn select(
    style: Style,
    ui: Ui,
    question: &Question,
    items: &[(String, String)],
    selected: usize,
) -> Vec<String> {
    match style {
        Style::Receipt => return receipt::select(ui, question, items, selected),
        Style::Tree => return tree::select(ui, question, items, selected),
        _ => {}
    }
    let width = items
        .iter()
        .map(|(l, _)| l.chars().count())
        .max()
        .unwrap_or(0);
    let item = |i: usize, prefix: &str, on: &str, off: &str| {
        let (name, detail) = &items[i];
        let name = format!("{name:<width$}");
        if i == selected {
            format!(
                "{prefix}{} {}   {}",
                paint(on, Tone::Purple),
                paint(&name, Tone::Bright),
                paint(detail, Tone::Dim)
            )
        } else {
            format!(
                "{prefix}{} {}   {}",
                paint(off, Tone::Dim),
                paint(&name, Tone::Dim),
                paint(detail, Tone::Dim)
            )
        }
    };
    let rows = |prefix: &str, on: &str, off: &str| -> Vec<String> {
        (0..items.len()).map(|i| item(i, prefix, on, off)).collect()
    };
    let mut lines = match style {
        Style::Coolify => vec![format!(
            "{}{}",
            badge(question.label, Badge::Active),
            paint(question.text, Tone::Bright)
        )],
        Style::Minimal => vec![format!(
            "{} {}",
            strong("?", Tone::Purple),
            paint(question.text, Tone::Bright)
        )],
        Style::Clack => vec![format!(
            "{}  {}",
            paint(style.g(ui, "◆", "*"), Tone::Purple),
            paint(question.text, Tone::Bright)
        )],
        Style::Retro => vec![format!(
            "{} {}",
            paint("[ ?? ]", Tone::Purple),
            paint(question.text, Tone::Bright)
        )],
        Style::Cloud => vec![cloud::select_head(ui, question)],
        Style::Boxed => vec![boxed::select_head(ui, question)],
        Style::Emoji => vec![emoji::select_head(ui, question)],
        Style::Chat => return chat::select(ui, question, &rows("", ui.arrow(), " ")),
        // These styles have their own list, returned above.
        Style::Receipt | Style::Tree => Vec::new(),
    };
    match style {
        Style::Minimal => lines.extend(rows("  ", ui.arrow(), " ")),
        Style::Clack => {
            let bar = format!("{}  ", paint(style.g(ui, "│", "|"), Tone::Purple));
            lines.extend(rows(&bar, style.g(ui, "●", ">"), style.g(ui, "○", " ")));
            lines.push(paint(style.g(ui, "└", "+"), Tone::Purple));
        }
        Style::Retro => lines.extend(rows(&style.pad(), ">", " ")),
        Style::Cloud => lines.extend(rows("  ", style.g(ui, "❯", ">"), " ")),
        Style::Coolify | Style::Boxed | Style::Emoji => {
            lines.extend(rows(&style.pad(), ui.arrow(), " "));
        }
        Style::Chat | Style::Receipt | Style::Tree => {}
    }
    lines
}

/// The opening of a flow. The coolify style animates its banner in
/// [`super::play_banner`]; this is the still version.
pub fn banner(style: Style, ui: Ui, frame: &str, tone: Tone, message: &str) -> Vec<String> {
    match style {
        Style::Coolify => super::banner_lines(ui, frame, tone, message),
        Style::Minimal => vec![strong(message, Tone::Bright)],
        Style::Clack => vec![format!(
            "{}  {}  {}",
            paint(style.g(ui, "┌", "+"), Tone::Purple),
            chip("Coolify"),
            paint(message, Tone::Bright)
        )],
        Style::Retro => vec![format!(
            "{}  {}",
            strong("== Coolify ==", Tone::Purple),
            paint(message, Tone::Bright)
        )],
        Style::Cloud => cloud::banner(ui, message),
        Style::Boxed => boxed::banner(ui, message),
        Style::Emoji => emoji::banner(ui, message),
        Style::Chat => chat::banner(ui, frame, tone, message),
        Style::Receipt => receipt::banner(message),
        Style::Tree => tree::banner(message),
    }
}

/// The end of a flow, for the styles without the sunglasses banner.
pub fn closing(style: Style, ui: Ui, message: &str) -> Vec<String> {
    let plain = message;
    let message = strong(message, Tone::Bright);
    match style {
        Style::Coolify | Style::Minimal => {
            vec![format!(
                "{} {message}",
                paint(style.g(ui, "✓", "v"), Tone::Green)
            )]
        }
        Style::Clack => vec![format!(
            "{}  {message}",
            paint(style.g(ui, "└", "+"), Tone::Purple)
        )],
        Style::Retro => vec![format!("{} {message}", paint("[ OK ]", Tone::Green))],
        Style::Cloud => cloud::closing(ui, plain),
        Style::Boxed => boxed::closing(ui, plain),
        Style::Emoji => emoji::closing(ui, plain),
        Style::Chat => chat::closing(ui, plain),
        Style::Receipt => receipt::closing(plain),
        Style::Tree => tree::closing(ui, plain),
    }
}

/// What happened, as a list of finished tasks.
pub fn checklist(style: Style, ui: Ui, title: &str, items: &[String]) -> Vec<String> {
    match style {
        Style::Cloud => return cloud::checklist(ui, title, items),
        Style::Boxed => return boxed::checklist(ui, title, items),
        Style::Emoji => return emoji::checklist(ui, title, items),
        Style::Chat => return chat::checklist(ui, title, items),
        Style::Receipt => return receipt::checklist(title, items),
        Style::Tree => return tree::checklist(ui, title, items),
        _ => {}
    }
    let pad = style.pad();
    let item = |text: &String, mark: &str| {
        format!(
            "{pad}{} {}",
            paint(mark, Tone::Purple),
            paint(text, Tone::Dim)
        )
    };
    let mut lines = match style {
        Style::Coolify => vec![format!(
            "{}{}  {}",
            " ".repeat(style.column() - 3),
            paint(style.g(ui, "✔", "v"), Tone::Green),
            strong(title, Tone::Bright)
        )],
        Style::Minimal => vec![
            String::new(),
            format!(
                "{} {}",
                paint(style.g(ui, "✓", "v"), Tone::Green),
                strong(title, Tone::Bright)
            ),
        ],
        Style::Clack => vec![format!(
            "{}  {}",
            paint(style.g(ui, "◇", "o"), Tone::Green),
            strong(title, Tone::Bright)
        )],
        Style::Retro => vec![format!(
            "{} {}",
            paint("[ OK ]", Tone::Green),
            strong(title, Tone::Bright)
        )],
        // These styles have their own checklist, returned above.
        Style::Cloud | Style::Boxed | Style::Emoji | Style::Chat | Style::Receipt | Style::Tree => {
            Vec::new()
        }
    };
    match style {
        Style::Clack => {
            let bar = paint(style.g(ui, "│", "|"), Tone::Purple);
            lines.extend(items.iter().map(|t| {
                format!(
                    "{bar}  {} {}",
                    paint(style.g(ui, "■", "-"), Tone::Purple),
                    paint(t, Tone::Dim)
                )
            }));
            lines.push(bar);
        }
        Style::Minimal => lines.extend(
            items
                .iter()
                .map(|t| format!("{pad}{}", paint(t, Tone::Dim))),
        ),
        _ => lines.extend(items.iter().map(|t| item(t, style.g(ui, "■", "-")))),
    }
    if style == Style::Coolify {
        lines.push(String::new());
    }
    lines
}

/// The commands to try next, with a dim description each.
pub fn next(style: Style, ui: Ui, commands: &[(&str, &str)]) -> Vec<String> {
    let width = commands.iter().map(|(c, _)| c.len()).max().unwrap_or(0);
    let command = |(cmd, about): &(&str, &str)| {
        format!(
            "{}   {}",
            paint(&format!("{cmd:<width$}"), Tone::Bright),
            paint(about, Tone::Dim)
        )
    };
    match style {
        Style::Cloud => return cloud::next(ui, command, commands),
        Style::Boxed => return boxed::next(command, commands),
        Style::Emoji => return emoji::next(ui, command, commands),
        Style::Chat => return chat::next(ui, command, commands),
        Style::Receipt => return receipt::next(commands),
        Style::Tree => return tree::next(ui, command, commands),
        _ => {}
    }
    let mut lines: Vec<String> = match style {
        Style::Coolify => commands
            .iter()
            .enumerate()
            .map(|(i, c)| {
                let label = if i == 0 {
                    badge("next", Badge::Done)
                } else {
                    style.pad()
                };
                format!("{label}{}", command(c))
            })
            .collect(),
        Style::Minimal => {
            let mut lines = vec![String::new()];
            lines.extend(
                commands
                    .iter()
                    .map(|c| format!("{} {}", paint("Next:", Tone::Dim), command(c))),
            );
            lines
        }
        Style::Clack => {
            let bar = paint(style.g(ui, "│", "|"), Tone::Purple);
            let mut lines = vec![format!(
                "{}  {}",
                paint(style.g(ui, "◇", "o"), Tone::Purple),
                paint("Next", Tone::Bright)
            )];
            lines.extend(commands.iter().map(|c| format!("{bar}  {}", command(c))));
            lines.push(bar);
            lines
        }
        Style::Retro => commands
            .iter()
            .map(|c| {
                format!(
                    "{}{} {}",
                    style.pad(),
                    paint("Next:", Tone::Dim),
                    command(c)
                )
            })
            .collect(),
        // These styles have their own next block, returned above.
        Style::Cloud | Style::Boxed | Style::Emoji | Style::Chat | Style::Receipt | Style::Tree => {
            Vec::new()
        }
    };
    if matches!(style, Style::Coolify | Style::Minimal) {
        lines.push(String::new());
    }
    lines
}

/// A short sample of a style, for the style picker: one answered step and
/// one step that needs fixing.
pub fn sample(style: Style, ui: Ui) -> Vec<String> {
    let url = Question {
        label: "url",
        text: "Where does it live?",
        link: None,
    };
    let token = Question {
        label: "token",
        text: "Paste an API token",
        link: None,
    };
    let caret = paint(style.g(ui, "▍", "_"), Tone::Purple);
    let bullet = style.g(ui, "•", "*");
    let input = format!(
        "{}{caret}",
        paint(&format!("{}3f9a", bullet.repeat(8)), Tone::Bright)
    );
    let mut lines = step(
        style,
        ui,
        &url,
        &View::Done {
            answer: "coolify.example.com",
            reaction: Some((Face::Found, "Found it.")),
        },
    );
    lines.extend(style.gap(ui));
    lines.extend(step(
        style,
        ui,
        &token,
        &View::Problem {
            input: &input,
            message: "That token didn't work.",
            cause: None,
        },
    ));
    lines
}

#[cfg(test)]
mod tests {
    use super::{Question, Style, View, checklist, closing, next, step};
    use crate::ui::{Face, Ui};

    fn ui() -> Ui {
        Ui::for_tests(true)
    }

    fn done(style: Style) -> Vec<String> {
        let question = Question {
            label: "url",
            text: "Where does it live?",
            link: None,
        };
        step(
            style,
            ui(),
            &question,
            &View::Done {
                answer: "coolify.example.com",
                reaction: Some((Face::Found, "Found it.")),
            },
        )
    }

    #[test]
    fn names_round_trip() {
        for style in Style::ALL {
            assert_eq!(Style::parse(style.name()), Some(style));
        }
        assert_eq!(Style::parse(" Minimal "), Some(Style::Minimal));
        assert_eq!(Style::parse("fancy"), None);
    }

    #[test]
    fn answered_steps() {
        assert_eq!(
            done(Style::Coolify),
            [
                "     url  Where does it live?",
                "          coolify.example.com",
                "          ( •o•) Found it.",
            ]
        );
        assert_eq!(
            done(Style::Minimal),
            ["✓ Where does it live? coolify.example.com"]
        );
        assert_eq!(
            done(Style::Clack),
            ["◇  Where does it live?", "│  coolify.example.com"]
        );
        assert_eq!(
            done(Style::Retro),
            ["[ OK ] Where does it live? coolify.example.com"]
        );
    }

    #[test]
    fn retro_is_ascii_everywhere() {
        let ui = ui();
        let mut lines = done(Style::Retro);
        lines.extend(checklist(
            Style::Retro,
            ui,
            "Connected.",
            &["Found Coolify".into()],
        ));
        lines.extend(next(
            Style::Retro,
            ui,
            &[("coolify project list", "See your projects")],
        ));
        lines.extend(closing(Style::Retro, ui, "You're all set."));
        assert!(lines.iter().all(|l| l.is_ascii()), "{lines:?}");
        assert_eq!(
            lines,
            [
                "[ OK ] Where does it live? coolify.example.com",
                "[ OK ] Connected.",
                "       - Found Coolify",
                "       Next: coolify project list   See your projects",
                "[ OK ] You're all set.",
            ]
        );
    }

    #[test]
    fn clack_keeps_its_gutter() {
        let ui = ui();
        let mut lines = checklist(Style::Clack, ui, "Connected.", &["Found Coolify".into()]);
        lines.extend(next(
            Style::Clack,
            ui,
            &[("coolify project list", "See your projects")],
        ));
        lines.extend(closing(Style::Clack, ui, "You're all set."));
        assert_eq!(
            lines,
            [
                "◇  Connected.",
                "│  ■ Found Coolify",
                "│",
                "◇  Next",
                "│  coolify project list   See your projects",
                "│",
                "└  You're all set.",
            ]
        );
    }

    #[test]
    fn new_styles_answered_steps() {
        assert_eq!(
            done(Style::Cloud),
            ["✔ Where does it live? … coolify.example.com"]
        );
        assert_eq!(
            done(Style::Boxed),
            ["✔ Where does it live? coolify.example.com"]
        );
        assert_eq!(
            done(Style::Emoji),
            ["🌐 Where does it live? coolify.example.com"]
        );
    }

    #[test]
    fn every_style_has_an_ascii_fallback() {
        let ui = Ui::for_tests(false);
        let question = Question {
            label: "url",
            text: "Where does it live?",
            link: None,
        };
        for style in Style::ALL {
            let mut lines = step(
                style,
                ui,
                &question,
                &View::Problem {
                    input: "x_",
                    message: "Hmm.",
                    cause: None,
                },
            );
            lines.extend(super::banner(
                style,
                ui,
                "( o_o)",
                crate::ui::theme::Tone::Purple,
                "Hey.",
            ));
            lines.extend(checklist(style, ui, "Connected.", &["Found it".into()]));
            lines.extend(next(
                style,
                ui,
                &[("coolify project list", "See your projects")],
            ));
            lines.extend(closing(style, ui, "Done."));
            lines.push(super::say(style, ui, Face::Problem, "Hmm."));
            assert!(lines.iter().all(|l| l.is_ascii()), "{style:?}: {lines:?}");
        }
    }

    #[test]
    fn boxes_have_straight_sides() {
        for unicode in [true, false] {
            let ui = Ui::for_tests(unicode);
            for lines in [
                super::banner(
                    Style::Boxed,
                    ui,
                    "",
                    crate::ui::theme::Tone::Purple,
                    "Hey, let's connect a Coolify instance.",
                ),
                checklist(
                    Style::Boxed,
                    ui,
                    "Connected.",
                    &["Found Coolify 4.0.0 at a-very-long-host.example.com".into()],
                ),
                closing(Style::Boxed, ui, "Done."),
            ] {
                let widths: Vec<usize> = lines
                    .iter()
                    .filter(|l| !l.is_empty())
                    .map(|l| crate::ui::theme::width(l))
                    .collect();
                assert!(widths.windows(2).all(|w| w[0] == w[1]), "{lines:?}");
            }
        }
    }

    #[test]
    fn unique_styles_answered_steps() {
        assert_eq!(
            done(Style::Tree),
            [
                "├─ url    Where does it live?",
                "│  └─ coolify.example.com ✓",
            ]
        );
        assert_eq!(
            done(Style::Receipt),
            ["URL ............. coolify.example.com"]
        );
        let chat = done(Style::Chat);
        assert_eq!(chat[1], "( •_•)   │ Where does it live? │");
        assert!(
            chat[4]
                .trim_start()
                .starts_with("│ coolify.example.com │  you")
        );
        assert!(
            chat.iter()
                .any(|l| l.contains("( •o•)") && l.contains("Found it."))
        );
    }

    #[test]
    fn receipt_is_ascii_and_values_line_up() {
        let ui = Ui::for_tests(true);
        let mut lines = Vec::new();
        for label in ["url", "token", "name", "next"] {
            let question = Question {
                label,
                text: "Q",
                link: None,
            };
            let row = step(
                Style::Receipt,
                ui,
                &question,
                &View::Done {
                    answer: "VALUE",
                    reaction: None,
                },
            );
            assert_eq!(row[0].find("VALUE"), Some(18), "{row:?}");
            lines.extend(row);
        }
        lines.extend(super::sample(Style::Receipt, ui));
        lines.extend(closing(Style::Receipt, ui, "Done."));
        assert!(lines.iter().all(|l| l.is_ascii()), "{lines:?}");
    }

    #[test]
    fn chat_answers_share_a_right_edge() {
        let ui = Ui::for_tests(true);
        let question = Question {
            label: "url",
            text: "Where does it live?",
            link: None,
        };
        for answer in [
            "a",
            "coolify.example.com",
            "a-much-longer-answer.example.com",
        ] {
            let lines = step(
                Style::Chat,
                ui,
                &question,
                &View::Done {
                    answer,
                    reaction: None,
                },
            );
            let you = lines.iter().find(|l| l.ends_with("you")).unwrap();
            assert_eq!(
                crate::ui::theme::width(you),
                super::chat::CANVAS,
                "{lines:?}"
            );
        }
    }

    /// Every part of every style, in Unicode and in ASCII, as plain text.
    fn render_all() -> String {
        use crate::{error::Error, ui::theme::Tone};
        let mut out = String::new();
        let link = (
            "https://c.example/security/api-tokens".to_owned(),
            "c.example/security/api-tokens".to_owned(),
        );
        let items = [
            ("coolify".to_owned(), "Mascot".to_owned()),
            ("minimal".to_owned(), "One line".to_owned()),
            ("clack".to_owned(), "Gutter".to_owned()),
        ];
        for unicode in [true, false] {
            let ui = Ui::for_tests(unicode);
            for style in Style::ALL {
                let url = Question {
                    label: "url",
                    text: "Where does it live?",
                    link: None,
                };
                let token = Question {
                    label: "token",
                    text: "Paste an API token",
                    link: Some(&link),
                };
                let mut lines = vec![format!("=== {} unicode={unicode}", style.name())];
                lines.extend(super::banner(style, ui, "( •_•)", Tone::Purple, "Hey."));
                lines.extend(step(style, ui, &url, &View::Editing("coolify.exa_")));
                lines.extend(step(
                    style,
                    ui,
                    &url,
                    &View::Checking {
                        answer: "coolify.example.com",
                        frame: 1,
                        message: "Looking…",
                    },
                ));
                lines.extend(step(
                    style,
                    ui,
                    &token,
                    &View::Problem {
                        input: "****3f9a_",
                        message: "That token didn't work.",
                        cause: None,
                    },
                ));
                lines.extend(step(
                    style,
                    ui,
                    &url,
                    &View::Done {
                        answer: "coolify.example.com",
                        reaction: Some((Face::Found, "Found it.")),
                    },
                ));
                lines.extend(style.gap(ui));
                lines.extend(super::select(style, ui, &url, &items, 1));
                lines.extend(checklist(
                    style,
                    ui,
                    "Connected.",
                    &["Found Coolify 4.0.0".into(), "Token works".into()],
                ));
                lines.extend(next(
                    style,
                    ui,
                    &[("coolify project list", "See your projects")],
                ));
                lines.extend(closing(style, ui, "You're all set."));
                for face in [
                    Face::Idle,
                    Face::Found,
                    Face::Happy,
                    Face::Problem,
                    Face::Cancelled,
                ] {
                    lines.push(super::say(style, ui, face, "Message."));
                }
                lines.push(super::checking_line(style, ui, 2, "Checking…"));
                lines.extend(super::error(
                    style,
                    ui,
                    &Error::config("No context is active.").hint("Pick one."),
                ));
                lines.push(format!(
                    "column={} frame={:?}",
                    style.column(),
                    style.frame_time()
                ));
                out.push_str(&lines.join("\n"));
                out.push('\n');
            }
        }
        out
    }

    /// Every style renders exactly as in `style/snapshot.txt`. After an
    /// intended change, run the tests with `UPDATE_SNAPSHOTS=1` and review
    /// the diff of the file.
    #[test]
    fn all_styles_match_the_snapshot() {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/src/ui/style/snapshot.txt");
        let rendered = render_all();
        if std::env::var_os("UPDATE_SNAPSHOTS").is_some() {
            std::fs::write(path, &rendered).unwrap();
        }
        let saved = std::fs::read_to_string(path).unwrap_or_default();
        assert!(
            saved == rendered,
            "styles changed; run with UPDATE_SNAPSHOTS=1 and review the diff"
        );
    }
}

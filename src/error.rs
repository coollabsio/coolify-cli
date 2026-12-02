use serde_json::{Map, Value};
use std::fmt;

pub type Result<T> = std::result::Result<T, Error>;

/// The longest cause that is kept, in characters.
const CAUSE_LIMIT: usize = 500;

/// The kind of a failure. Each kind has a stable exit code and name, so
/// scripts and agents can react without parsing the message. Exit code 2
/// (usage) is reserved for argument errors, which clap reports.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Usage,
    /// The API answered with an unexpected status or response body.
    Api,
    /// The local config is missing, invalid, or has no usable context.
    Config,
    /// The API rejected the token (HTTP 401 or 403).
    Auth,
    /// The API has no such resource (HTTP 404).
    NotFound,
    /// The request did not get an HTTP response.
    Network,
    /// The user stopped an interactive prompt.
    Cancelled,
}

/// A command failure: a kind, a message in plain words, an optional next
/// step, and the raw cause (library or HTTP detail) for `--verbose`.
#[derive(Debug)]
pub struct Error {
    kind: Kind,
    message: String,
    hint: Option<String>,
    cause: Option<String>,
    /// The JSON answer of a 400 or 422, for the commands that read it.
    answer: Option<serde_json::Value>,
}

/// The text without escape codes and other control characters (except new
/// lines) and without bidi overrides, so server text in a message can't
/// control the terminal or reorder what it shows.
fn plain(text: &str) -> String {
    text.chars()
        .map(|c| {
            let bidi = matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}');
            if (c.is_control() && c != '\n') || bidi {
                ' '
            } else {
                c
            }
        })
        .collect()
}

impl Error {
    /// Messages and hints can hold server text (a status, a key), so they
    /// lose control characters too; see `plain`.
    pub fn new(kind: Kind, message: impl Into<String>) -> Self {
        Self {
            kind,
            message: plain(&message.into()),
            hint: None,
            cause: None,
            answer: None,
        }
    }

    pub fn api(message: impl Into<String>) -> Self {
        Self::new(Kind::Api, message)
    }

    pub fn config(message: impl Into<String>) -> Self {
        Self::new(Kind::Config, message)
    }

    pub fn auth(message: impl Into<String>) -> Self {
        Self::new(Kind::Auth, message)
    }

    pub fn not_found(message: impl Into<String>) -> Self {
        Self::new(Kind::NotFound, message)
    }

    pub fn network(message: impl Into<String>) -> Self {
        Self::new(Kind::Network, message)
    }

    pub fn cancelled(message: impl Into<String>) -> Self {
        Self::new(Kind::Cancelled, message)
    }

    /// Adds the next step that the user can take.
    #[must_use]
    pub fn hint(mut self, hint: impl Into<String>) -> Self {
        self.hint = Some(plain(&hint.into()));
        self
    }

    /// Keeps the raw detail behind the message. Only `--verbose` shows it.
    /// A cause can hold server text, such as an error page, so control
    /// characters (escape codes included) become spaces and long text is
    /// cut: it can never move the cursor or recolor the terminal.
    #[must_use]
    pub fn cause(mut self, cause: impl Into<String>) -> Self {
        let cause: String = cause
            .into()
            .chars()
            .map(|c| if c.is_control() { ' ' } else { c })
            .take(CAUSE_LIMIT)
            .collect();
        self.cause = Some(cause);
        self
    }

    /// Keeps the JSON answer that came with the error.
    #[must_use]
    pub fn with_answer(mut self, answer: serde_json::Value) -> Self {
        self.answer = Some(answer);
        self
    }

    pub fn answer(&self) -> Option<&serde_json::Value> {
        self.answer.as_ref()
    }

    pub fn raw_cause(&self) -> Option<&str> {
        self.cause.as_deref()
    }

    pub fn message(&self) -> &str {
        &self.message
    }

    pub fn kind(&self) -> Kind {
        self.kind
    }

    pub fn next_step(&self) -> Option<&str> {
        self.hint.as_deref()
    }

    /// True for an error that trying again won't fix: a rejected token, a
    /// missing resource, or the user's Ctrl+C.
    pub fn lasts(&self) -> bool {
        matches!(self.kind, Kind::Auth | Kind::NotFound | Kind::Cancelled)
    }

    pub fn exit_code(&self) -> u8 {
        match self.kind {
            Kind::Api => 1,
            Kind::Usage => 2,
            Kind::Config => 3,
            Kind::Auth => 4,
            Kind::NotFound => 5,
            Kind::Network => 6,
            Kind::Cancelled => 130,
        }
    }

    pub fn kind_name(&self) -> &'static str {
        match self.kind {
            Kind::Api => "api",
            Kind::Usage => "usage",
            Kind::Config => "config",
            Kind::Auth => "auth",
            Kind::NotFound => "not_found",
            Kind::Network => "network",
            Kind::Cancelled => "cancelled",
        }
    }

    /// The error as one line of JSON for `--format json`. The cause is
    /// included only with `--verbose`.
    pub fn to_json(&self, verbose: bool) -> String {
        self.to_json_as("error", verbose)
    }

    /// The same JSON line under another key: `warning` for a problem that
    /// didn't stop the command.
    pub fn to_json_as(&self, key: &str, verbose: bool) -> String {
        let mut error = Map::new();
        error.insert("kind".into(), self.kind_name().into());
        error.insert("message".into(), self.message.clone().into());
        if let Some(hint) = &self.hint {
            error.insert("hint".into(), hint.clone().into());
        }
        if let (true, Some(cause)) = (verbose, &self.cause) {
            error.insert("cause".into(), cause.clone().into());
        }
        Value::Object(Map::from_iter([(key.into(), Value::Object(error))])).to_string()
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for Error {}

#[cfg(test)]
mod tests {
    use super::Error;

    #[test]
    fn causes_cannot_hold_escape_codes() {
        let error = Error::api("x").cause("503: \x1b[2J\x1b]8;;evil\x07gone\nnext");
        let cause = error.raw_cause().unwrap();
        assert!(!cause.chars().any(char::is_control), "{cause:?}");
        assert!(cause.contains("gone"));
        let error = Error::api("Import 1 ended as x\x1b]0;PWNED\x07\u{202e}.").hint("a\x1b[2J\nb");
        assert_eq!(error.message(), "Import 1 ended as x ]0;PWNED  .");
        assert_eq!(error.next_step(), Some("a [2J\nb"));
        let long = Error::api("x").cause("a".repeat(10_000));
        assert_eq!(long.raw_cause().unwrap().len(), super::CAUSE_LIMIT);
    }
}

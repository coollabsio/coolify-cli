use serde_json::{Map, Value};
use std::fmt;

pub type Result<T> = std::result::Result<T, Error>;

/// The kind of a failure. Each kind has a stable exit code and name, so
/// scripts and agents can react without parsing the message. Exit code 2
/// (usage) is reserved for argument errors, which clap reports.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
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
}

impl Error {
    pub fn new(kind: Kind, message: impl Into<String>) -> Self {
        Self {
            kind,
            message: message.into(),
            hint: None,
            cause: None,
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
        self.hint = Some(hint.into());
        self
    }

    /// Keeps the raw detail behind the message. Only `--verbose` shows it.
    #[must_use]
    pub fn cause(mut self, cause: impl Into<String>) -> Self {
        self.cause = Some(cause.into());
        self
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

    pub fn exit_code(&self) -> u8 {
        match self.kind {
            Kind::Api => 1,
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
        let mut error = Map::new();
        error.insert("kind".into(), self.kind_name().into());
        error.insert("message".into(), self.message.clone().into());
        if let Some(hint) = &self.hint {
            error.insert("hint".into(), hint.clone().into());
        }
        if let (true, Some(cause)) = (verbose, &self.cause) {
            error.insert("cause".into(), cause.clone().into());
        }
        Value::Object(Map::from_iter([("error".into(), Value::Object(error))])).to_string()
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for Error {}

use serde_json::json;
use std::fmt;

pub type Result<T> = std::result::Result<T, Error>;

/// A command failure. Each kind has a stable exit code and name, so scripts
/// and agents can react without parsing the message. Exit code 2 (usage) is
/// reserved for argument errors, which clap reports.
#[derive(Debug)]
pub enum Error {
    /// The API answered with an unexpected status or response body.
    Api(String),
    /// The local config is missing, invalid, or has no usable context.
    Config(String),
    /// The API rejected the token (HTTP 401 or 403).
    Auth(String),
    /// The API has no such resource (HTTP 404).
    NotFound(String),
    /// The request did not get an HTTP response.
    Network(String),
}

impl Error {
    pub fn exit_code(&self) -> u8 {
        match self {
            Self::Api(_) => 1,
            Self::Config(_) => 3,
            Self::Auth(_) => 4,
            Self::NotFound(_) => 5,
            Self::Network(_) => 6,
        }
    }

    pub fn kind(&self) -> &'static str {
        match self {
            Self::Api(_) => "api",
            Self::Config(_) => "config",
            Self::Auth(_) => "auth",
            Self::NotFound(_) => "not_found",
            Self::Network(_) => "network",
        }
    }

    fn message(&self) -> &str {
        match self {
            Self::Api(m)
            | Self::Config(m)
            | Self::Auth(m)
            | Self::NotFound(m)
            | Self::Network(m) => m,
        }
    }

    /// The error as one line of JSON for `--format json`.
    pub fn to_json(&self) -> String {
        json!({"error": {"kind": self.kind(), "message": self.message()}}).to_string()
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.message())
    }
}

impl std::error::Error for Error {}

use crate::error::{Error, Result};
use serde::de::DeserializeOwned;
use std::{net::IpAddr, time::Duration};
use ureq::{Agent, http::Uri};

const USER_AGENT: &str = concat!("coolify-cli/", env!("CARGO_PKG_VERSION"));
const TIMEOUT: Duration = Duration::from_secs(30);
/// Upper bound for one response body, so a broken server cannot exhaust memory.
const BODY_LIMIT: u64 = 16 * 1024 * 1024;

/// An authenticated client for one Coolify instance.
pub struct Client {
    agent: Agent,
    base: String,
    authorization: String,
}

impl Client {
    /// Checks the URL and token before any request, so a token is never sent
    /// over plain HTTP to a remote host.
    pub fn new(base: &str, token: Option<&str>) -> Result<Self> {
        let uri: Uri = base
            .parse()
            .map_err(|_| Error::Config("invalid context URL".into()))?;
        let host = uri
            .host()
            .ok_or_else(|| Error::Config("missing context host".into()))?;
        let local = host.eq_ignore_ascii_case("localhost")
            || host
                .trim_matches(['[', ']'])
                .parse::<IpAddr>()
                .is_ok_and(|ip| ip.is_loopback());
        if uri.scheme_str() != Some("https") && !local {
            return Err(Error::Config(
                "use HTTPS for a remote Coolify instance".into(),
            ));
        }
        let token = token
            .filter(|t| !t.is_empty() && t.bytes().all(|b| b.is_ascii_graphic()))
            .ok_or_else(|| Error::Config("context has a missing or invalid API token".into()))?;
        // Redirects stay off: following one could send the token to another host.
        let mut builder = Agent::config_builder()
            .max_redirects(0)
            .http_status_as_error(false)
            .timeout_global(Some(TIMEOUT))
            .user_agent(USER_AGENT);
        if local {
            builder = builder.proxy(None);
        }
        Ok(Self {
            agent: builder.build().into(),
            base: format!("{}/api/v1", base.trim_end_matches('/')),
            authorization: format!("Bearer {token}"),
        })
    }

    /// Sends `GET /api/v1{path}` and decodes the JSON response body.
    pub fn get<T: DeserializeOwned>(&self, path: &str) -> Result<T> {
        let mut response = self
            .agent
            .get(format!("{}{path}", self.base))
            .header("Authorization", &self.authorization)
            .header("Accept", "application/json")
            .call()
            .map_err(|e| Error::Network(format!("could not reach Coolify: {e}")))?;
        let status = response.status().as_u16();
        match status {
            200..=299 => {}
            300..=399 => {
                return Err(Error::Api(format!(
                    "Coolify redirected the request (HTTP {status}); set the context URL to the final address, for example with https://"
                )));
            }
            401 | 403 => {
                return Err(Error::Auth(format!(
                    "Coolify rejected the API token (HTTP {status})"
                )));
            }
            404 => return Err(Error::NotFound(format!("Coolify returned HTTP {status}"))),
            _ => return Err(Error::Api(format!("Coolify returned HTTP {status}"))),
        }
        let body = response
            .body_mut()
            .with_config()
            .limit(BODY_LIMIT)
            .read_to_vec()
            .map_err(|e| Error::Api(format!("cannot read the API response: {e}")))?;
        // serde_json messages can quote response values, which may be secrets.
        // Report only where the response stops matching the expected shape.
        serde_json::from_slice(&body).map_err(|e| {
            Error::Api(format!(
                "unexpected API response ({:?} error at line {}, column {})",
                e.classify(),
                e.line(),
                e.column()
            ))
        })
    }
}

use crate::error::{Error, Result};
use serde::de::DeserializeOwned;
use std::{net::IpAddr, time::Duration};
use ureq::{Agent, http::Uri};

const USER_AGENT: &str = concat!("coolify-cli/", env!("CARGO_PKG_VERSION"));
const TIMEOUT: Duration = Duration::from_secs(30);
/// Upper bound for one response body, so a broken server cannot exhaust memory.
const BODY_LIMIT: u64 = 16 * 1024 * 1024;

/// Refuses plain HTTP to a remote host, so a token never crosses the network
/// unencrypted. Returns true for a loopback host, which may use HTTP.
pub fn check_transport(base: &str) -> Result<bool> {
    let uri: Uri = base
        .parse()
        .map_err(|_| Error::config("invalid context URL"))?;
    let host = uri
        .host()
        .ok_or_else(|| Error::config("missing context host"))?;
    let local = host.eq_ignore_ascii_case("localhost")
        || host
            .trim_matches(['[', ']'])
            .parse::<IpAddr>()
            .is_ok_and(|ip| ip.is_loopback());
    if uri.scheme_str() != Some("https") && !local {
        return Err(Error::config("use HTTPS for a remote Coolify instance")
            .hint("Use an https:// URL. Plain HTTP is allowed only for localhost."));
    }
    Ok(local)
}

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
        let local = check_transport(base)?;
        let token = token
            .filter(|t| !t.is_empty() && t.bytes().all(|b| b.is_ascii_graphic()))
            .ok_or_else(|| Error::config("context has a missing or invalid API token"))?;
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
        let body = self.call(path, "application/json")?;
        // serde_json messages can quote response values, which may be secrets.
        // Report only where the response stops matching the expected shape.
        serde_json::from_slice(&body).map_err(|e| {
            Error::api(format!(
                "unexpected API response ({:?} error at line {}, column {})",
                e.classify(),
                e.line(),
                e.column()
            ))
        })
    }

    /// Returns the Coolify version (`GET /version`). The endpoint needs a
    /// valid token, so this also checks the token.
    pub fn version(&self) -> Result<String> {
        let body = self.call("/version", "text/plain")?;
        let version = String::from_utf8(body).unwrap_or_default();
        let version = version.trim();
        if version.is_empty()
            || version.len() > 64
            || !version.chars().all(|c| c.is_ascii_graphic())
        {
            return Err(Error::api("unexpected response from GET /version")
                .hint("Check that the URL points to a Coolify instance."));
        }
        Ok(version.to_owned())
    }

    fn call(&self, path: &str, accept: &str) -> Result<Vec<u8>> {
        let mut response = self
            .agent
            .get(format!("{}{path}", self.base))
            .header("Authorization", &self.authorization)
            .header("Accept", accept)
            .call()
            .map_err(|e| {
                Error::network(format!("could not reach Coolify: {e}"))
                    .hint("Check the URL and your network connection.")
            })?;
        let status = response.status().as_u16();
        match status {
            200..=299 => {}
            300..=399 => {
                return Err(
                    Error::api(format!("Coolify redirected the request (HTTP {status})")).hint(
                        "Set the URL to the final address, for example with https:// instead of http://.",
                    ),
                );
            }
            401 | 403 => {
                return Err(
                    Error::auth(format!("Coolify rejected the API token (HTTP {status})")).hint(
                        "Check the token, or create a new one in Coolify under Keys & Tokens.",
                    ),
                );
            }
            404 => return Err(Error::not_found(format!("Coolify returned HTTP {status}"))),
            _ => return Err(Error::api(format!("Coolify returned HTTP {status}"))),
        }
        response
            .body_mut()
            .with_config()
            .limit(BODY_LIMIT)
            .read_to_vec()
            .map_err(|e| Error::api(format!("cannot read the API response: {e}")))
    }
}

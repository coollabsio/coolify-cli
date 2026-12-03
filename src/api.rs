use crate::error::{Error, Kind, Result};
use serde::de::DeserializeOwned;
use serde_json::{Map, Value};
use std::{
    io,
    net::IpAddr,
    sync::{Arc, OnceLock},
    time::Duration,
};
use ureq::{
    Agent,
    http::{Method, Request, Uri},
};

const USER_AGENT: &str = concat!("coolify-cli/", env!("CARGO_PKG_VERSION"));
const TIMEOUT: Duration = Duration::from_secs(30);
/// The time to connect, TLS included. It is shorter than `TIMEOUT`, so a
/// host that is down shows as that, and not as a slow answer.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
/// The timeout of one upload request (a 10 MB chunk on a slow connection).
const UPLOAD_TIMEOUT: Duration = Duration::from_secs(600);
/// Upper bound for one response body, so a broken server cannot exhaust memory.
const BODY_LIMIT: u64 = 16 * 1024 * 1024;
/// Error bodies are read only to find Coolify's `message` field.
const ERROR_BODY_LIMIT: u64 = 64 * 1024;

/// Refuses plain HTTP to a remote host unless `insecure` allows it, so a
/// token never crosses the network unencrypted by accident. Returns true
/// for a loopback host, which may use HTTP.
pub fn check_transport(base: &str, insecure: bool) -> Result<bool> {
    let uri: Uri = base
        .parse()
        .map_err(|_| Error::config("That doesn't look like a URL."))?;
    if uri.host().is_none() {
        return Err(Error::config("That URL has no host."));
    }
    let local = is_local(&uri);
    if uri.scheme_str() != Some("https") && !local && !insecure {
        return Err(
            Error::config("Plain HTTP only works for localhost without --insecure.")
                .hint("Use an https:// address. Or pass --insecure to send the token unencrypted."),
        );
    }
    Ok(local)
}

/// True when requests to `base` cross the network over plain HTTP.
pub fn unencrypted(base: &str) -> bool {
    base.parse::<Uri>()
        .is_ok_and(|uri| uri.scheme_str() != Some("https") && !is_local(&uri))
}

fn is_local(uri: &Uri) -> bool {
    uri.host().is_some_and(|host| {
        host.eq_ignore_ascii_case("localhost")
            || host
                .trim_matches(['[', ']'])
                .parse::<IpAddr>()
                .is_ok_and(|ip| ip.is_loopback())
    })
}

/// The host and port of a base URL, as people write it: `coolify.example.com`.
pub fn host_of(base: &str) -> String {
    base.parse::<Uri>()
        .ok()
        .and_then(|uri| uri.authority().map(|a| a.as_str().to_owned()))
        .unwrap_or_else(|| base.to_owned())
}

/// Which certificates HTTPS trusts. The system's certificate store, when
/// there is one, so a Coolify behind a private or company CA works as it
/// does in a browser: always on macOS and Windows, and on Linux when a CA
/// bundle is installed or `SSL_CERT_FILE` / `SSL_CERT_DIR` names one. A
/// Linux without any (the Docker image, a bare container) gets the public
/// roots that are built into the CLI.
pub fn tls_config() -> ureq::tls::TlsConfig {
    const BUNDLES: [&str; 5] = [
        "/etc/ssl/certs/ca-certificates.crt",
        "/etc/pki/tls/certs/ca-bundle.crt",
        "/etc/pki/ca-trust/extracted/pem/tls-ca-bundle.pem",
        "/etc/ssl/ca-bundle.pem",
        "/etc/ssl/cert.pem",
    ];
    let named = ["SSL_CERT_FILE", "SSL_CERT_DIR"]
        .iter()
        .any(|name| std::env::var_os(name).is_some_and(|value| !value.is_empty()));
    let system = cfg!(any(target_os = "macos", windows))
        || named
        || BUNDLES
            .iter()
            .any(|path| std::path::Path::new(path).exists());
    let roots = if system {
        ureq::tls::RootCerts::PlatformVerifier
    } else {
        ureq::tls::RootCerts::WebPki
    };
    ureq::tls::TlsConfig::builder().root_certs(roots).build()
}

fn agent(local: bool) -> Agent {
    // Redirects stay off: following one could send the token to another host.
    let mut builder = Agent::config_builder()
        .tls_config(tls_config())
        .max_redirects(0)
        .http_status_as_error(false)
        .timeout_global(Some(TIMEOUT))
        .timeout_connect(Some(CONNECT_TIMEOUT))
        .user_agent(USER_AGENT);
    if local {
        builder = builder.proxy(None);
    }
    builder.build().into()
}

/// Sends `file` with one PUT to a presigned URL of an upload storage (S3)
/// that Coolify gave, with the headers that Coolify gave. The API token
/// never goes there.
pub fn put_presigned(url: &str, headers: &[(String, String)], file: std::fs::File) -> Result<()> {
    let local = check_transport(url, false)?;
    let host = host_of(url);
    let mut request = Request::builder().method(Method::PUT).uri(url);
    for (name, value) in headers {
        request = request.header(name.as_str(), value.as_str());
    }
    let request = request.body(file).map_err(|e| {
        Error::api(format!("{host} isn't an upload address this CLI can use.")).cause(e.to_string())
    })?;
    let agent = agent(local);
    let request = agent
        .configure_request(request)
        .timeout_global(Some(UPLOAD_TIMEOUT))
        .build();
    let response = agent.run(request).map_err(|e| network_error(&host, &e))?;
    let status = response.status().as_u16();
    if !(200..=299).contains(&status) {
        return Err(Error::api(format!(
            "The upload storage {host} refused the upload ({status})."
        ))
        .cause(format!("HTTP {status}")));
    }
    Ok(())
}

/// Checks that `base` runs Coolify with `GET /api/health`, which needs no
/// token. Coolify answers `OK`, or 503 while its migrations run.
pub fn health(base: &str, insecure: bool) -> Result<()> {
    let local = check_transport(base, insecure)?;
    let host = host_of(base);
    let mut response = agent(local)
        .get(format!("{}/api/health", base.trim_end_matches('/')))
        .call()
        .map_err(|e| network_error(&host, &e))?;
    let status = response.status().as_u16();
    let body = response
        .body_mut()
        .with_config()
        .limit(ERROR_BODY_LIMIT)
        .read_to_vec()
        .unwrap_or_default();
    let body = String::from_utf8_lossy(&body);
    match status {
        200 if body.trim() == "OK" => Ok(()),
        503 if body.contains("migrations") => Err(Error::api(format!(
            "Coolify on {host} is updating right now."
        ))
        .hint("Try again in a minute.")
        .cause(format!("GET /api/health returned 503: {}", body.trim()))),
        300..=399 => Err(status_error(status, &[], &host)),
        _ => Err(Error::api("That's a website, but not Coolify.")
            .hint("Check the address of your Coolify dashboard.")
            .cause(format!("GET /api/health returned {status}"))),
    }
}

/// The kinds of network failure that people can act on.
#[derive(Debug, PartialEq, Eq)]
enum Net {
    /// The name does not resolve.
    Dns,
    /// The host exists but nothing answers: refused, reset, or timed out.
    Down,
    /// The connection works, but the answer did not come in time.
    Slow,
    /// TLS failed, mostly an untrusted or expired certificate.
    Tls,
    Other,
}

fn classify(error: &ureq::Error) -> Net {
    match error {
        ureq::Error::HostNotFound => Net::Dns,
        ureq::Error::ConnectionFailed
        | ureq::Error::Timeout(ureq::Timeout::Connect | ureq::Timeout::Resolve) => Net::Down,
        ureq::Error::Timeout(_) => Net::Slow,
        ureq::Error::Tls(_) | ureq::Error::Rustls(_) | ureq::Error::Pem(_) => Net::Tls,
        ureq::Error::Io(io) => classify_io(io),
        _ => Net::Other,
    }
}

fn classify_io(error: &io::Error) -> Net {
    use io::ErrorKind as K;
    // Windows reports a resolver failure as a WSA code (WSAHOST_NOT_FOUND
    // to WSANO_DATA); its text is in the system language.
    if cfg!(windows) && matches!(error.raw_os_error(), Some(11001..=11004)) {
        return Net::Dns;
    }
    // Elsewhere std reports it as text: "failed to lookup address
    // information: ...", in English, as Rust never calls setlocale.
    let text = error.to_string().to_ascii_lowercase();
    let dns = [
        "lookup address",
        "name or service not known",
        "nodename nor servname",
        "no such host",
        "temporary failure in name resolution",
    ];
    if dns.iter().any(|d| text.contains(d)) {
        return Net::Dns;
    }
    if text.contains("certificate") || text.contains("handshake") {
        return Net::Tls;
    }
    match error.kind() {
        K::ConnectionRefused
        | K::ConnectionReset
        | K::ConnectionAborted
        | K::TimedOut
        | K::HostUnreachable
        | K::NetworkUnreachable
        | K::NetworkDown
        | K::NotConnected => Net::Down,
        _ => Net::Other,
    }
}

/// Explains a failed request in plain words. The raw library text becomes
/// the cause, which only `--verbose` shows.
pub fn network_error(host: &str, error: &ureq::Error) -> Error {
    // A server that speaks plain HTTP answers the TLS greeting with text.
    if error.to_string().contains("InvalidContentType") {
        return Error::network(format!("{host} doesn't answer with HTTPS."))
            .hint("If Coolify there uses plain HTTP, give the address with http:// (and --insecure when it isn't this machine).")
            .cause(error.to_string());
    }
    let (message, hint) = match classify(error) {
        Net::Dns => (
            format!("Hmm, {host} doesn't seem to exist."),
            "Check the spelling of the address.",
        ),
        Net::Down => (
            format!("{host} is there but not answering. Is Coolify running?"),
            "Check that Coolify is up and the port is right.",
        ),
        // Coolify does some work before it answers (commands on a server
        // over SSH), so the request can still take effect.
        Net::Slow => (
            format!("{host} didn't answer in time."),
            "Coolify may still do the work. Check the result before you run the command again.",
        ),
        Net::Tls => (
            format!("Couldn't verify {host}'s certificate."),
            "Coolify needs a valid certificate for HTTPS.",
        ),
        Net::Other => (
            format!("Couldn't reach {host}."),
            "Check the address and your connection.",
        ),
    };
    Error::network(message).hint(hint).cause(error.to_string())
}

/// The field errors of a Coolify validation answer (`{"errors": {"name":
/// ["The name field is required."]}}`) as one line, without control
/// characters and cut short, so server text cannot take over a terminal.
fn field_errors(body: &[u8]) -> Option<String> {
    let value: Value = serde_json::from_slice(body).ok()?;
    // coolify.json errors are a list of `{path, message}`.
    let listed: Map<String, Value>;
    let errors = match &value["errors"] {
        Value::Object(errors) => errors,
        Value::Array(list) => {
            listed = list
                .iter()
                .filter_map(|e| Some((e["path"].as_str()?.to_owned(), e["message"].clone())))
                .collect();
            &listed
        }
        _ => return None,
    };
    let text = errors
        .iter()
        .take(5)
        .map(|(field, messages)| {
            let message = match messages {
                Value::Array(list) => list.first().and_then(Value::as_str).unwrap_or_default(),
                other => other.as_str().unwrap_or_default(),
            };
            // Laravel names the field in most messages ("The name field is
            // required."); others ("This field is not allowed.") need it.
            let named = message
                .to_lowercase()
                .contains(&field.replace('_', " ").to_lowercase());
            let mut text = if message.is_empty() {
                field.clone()
            } else if named {
                message.to_owned()
            } else {
                format!("{field}: {message}")
            };
            // Some messages end in a list of characters; a period keeps
            // the next message apart.
            if !text.ends_with(['.', '!', '?']) {
                text.push('.');
            }
            text
        })
        .collect::<Vec<_>>()
        .join(" ");
    let text: String = text
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .take(300)
        .collect();
    (!text.trim().is_empty()).then_some(text)
}

/// Explains an unsuccessful HTTP status in plain words, with Coolify's own
/// reason from the `message` field of a JSON body.
pub fn status_error(status: u16, body: &[u8], host: &str) -> Error {
    let parsed = serde_json::from_slice::<Value>(body).unwrap_or(Value::Null);
    let reason = parsed["message"].as_str().unwrap_or_default().to_owned();
    // Coolify's own reason, short. `Error::new` drops control characters.
    let said: Option<String> = Some(reason.trim())
        .filter(|r| !r.is_empty())
        .map(|r| r.chars().take(300).collect());
    let error = match status {
        401 => Error::auth("That token didn't work.")
            .hint("Create a new one in Coolify under Keys & Tokens."),
        403 => {
            if let Some(list) = reason.strip_prefix("Missing required permissions: ") {
                // Only permission names; never echo arbitrary server text.
                let list: String = list
                    .chars()
                    .filter(|c| {
                        c.is_ascii_alphanumeric() || matches!(c, ':' | ',' | ' ' | '-' | '_')
                    })
                    .take(80)
                    .collect();
                Error::auth(format!(
                    "That token is missing the {} permission.",
                    list.trim()
                ))
                .hint("Create a token with that permission in Coolify under Keys & Tokens.")
            } else if reason == "API is disabled." {
                Error::api(format!("The API is turned off on {host}."))
                    .hint("Turn on API access in Coolify's settings.")
            } else if reason.starts_with("This API token is limited") {
                Error::auth("That token only covers some projects, so it can't do this.")
                    .hint("Use a token for the whole team.")
            } else {
                match &said {
                    // For example "only the root team can do this".
                    Some(said) => Error::auth(format!("{host} refused that (403): {said}")).hint(
                        "Check the token's permissions and team in Coolify under Keys & Tokens.",
                    ),
                    // Coolify gives a reason with each 403 of its API. One
                    // without a reason comes from in front of it: its web
                    // server refuses a path with a part that starts with a
                    // dot, and a firewall can refuse anything.
                    None => Error::auth(format!("{host} refused the request (403) without a reason."))
                        .hint("A web server or firewall in front of Coolify can do that, for example for a name that starts with a dot. Else check the token's permissions and team."),
                }
            }
        }
        // Coolify says what is missing ("Project not found."); its catch-all
        // "Not found." adds nothing.
        404 => match said.as_deref() {
            Some(said) if said != "Not found." => {
                Error::not_found(format!("{host} doesn't have that (404): {said}"))
            }
            _ => Error::not_found(format!("{host} doesn't have that (404).")),
        },
        400 | 422 => {
            let error = Error::api(format!("{host} turned the request down ({status})."));
            let error = match (field_errors(body), said) {
                (Some(fields), _) => error.hint(fields),
                (None, Some(said)) => error.hint(said),
                (None, None) => error.hint("Check the values against the API reference."),
            };
            // Some answers say more: a failed coolify.json revision.
            if parsed.is_object() {
                error.with_answer(parsed)
            } else {
                error
            }
        }
        300..=399 => Error::api(format!("{host} redirected the request ({status})."))
            .hint("Use the address it redirects to, for example https:// instead of http://."),
        500..=599 => Error::api(format!("{host} had a problem ({status})."))
            .hint("Try again in a moment. If it keeps failing, look at Coolify's logs."),
        // 409: it exists already, or it is busy; Coolify says which.
        _ => match said {
            Some(said) => {
                let error = Error::api(format!("{host} answered with {status}: {said}"));
                // A DNS record that exists already: the two values that
                // `dns replace` needs.
                let conflict = &parsed["conflict"];
                if said.contains("force_domain_override") {
                    error.hint("To take the domain anyway, add --set force_domain_override=true.")
                } else if let (Some(id), Some(current)) =
                    (conflict["record_id"].as_str(), conflict["current"].as_str())
                {
                    error.hint(format!(
                        "To replace it, use coolify dns replace with --record-id {id} --current {current}."
                    ))
                } else {
                    error
                }
            }
            None => Error::api(format!("{host} answered with {status}.")),
        },
    };
    error.cause(format!("HTTP {status}"))
}

/// An authenticated client for one Coolify instance. Clones share one
/// connection pool.
#[derive(Clone)]
pub struct Client {
    agent: Agent,
    base: String,
    host: String,
    authorization: String,
    alias: Option<Arc<Alias>>,
}

type Find = dyn Fn(&Client) -> Result<String> + Send + Sync;

/// A name that the user gave in place of a UUID. Paths that start with
/// `prefix` and the name go to the UUID once `find` has found it.
struct Alias {
    prefix: String,
    name: String,
    uuid: OnceLock<String>,
    find: Box<Find>,
}

impl Alias {
    /// `path` with the UUID in place of the name, if `path` names it.
    fn path(&self, path: &str, uuid: &str) -> Option<String> {
        let rest = path.strip_prefix(&self.prefix)?.strip_prefix(&self.name)?;
        (rest.is_empty() || rest.starts_with(['/', '?']))
            .then(|| format!("{}{uuid}{rest}", self.prefix))
    }
}

impl Client {
    /// Checks the URL and token before any request, so a token is never sent
    /// over plain HTTP to a remote host.
    pub fn new(base: &str, token: Option<&str>, insecure: bool) -> Result<Self> {
        let local = check_transport(base, insecure)?;
        let token = token
            .filter(|t| !t.is_empty() && t.bytes().all(|b| b.is_ascii_graphic()))
            .ok_or_else(|| {
                Error::config("The API token is empty or has characters that a token can't have.")
                    .hint("Copy it again from Coolify under Keys & Tokens.")
            })?;
        Ok(Self {
            agent: agent(local),
            base: format!("{}/api/v1", base.trim_end_matches('/')),
            host: host_of(base),
            authorization: format!("Bearer {token}"),
            alias: None,
        })
    }

    /// Lets `name` stand for a resource in the paths that start with
    /// `prefix` (`/applications/`). When Coolify doesn't have
    /// `prefix` + `name`, `find` gives the UUID of the resource with that
    /// name, and the request goes again with it.
    #[must_use]
    pub fn alias(
        mut self,
        prefix: String,
        name: String,
        find: impl Fn(&Client) -> Result<String> + Send + Sync + 'static,
    ) -> Self {
        self.alias = Some(Arc::new(Alias {
            prefix,
            name,
            uuid: OnceLock::new(),
            find: Box::new(find),
        }));
        self
    }

    /// Sends `GET /api/v1{path}` and decodes the JSON response body.
    pub fn get<T: DeserializeOwned>(&self, path: &str) -> Result<T> {
        let body = self.call(path, "application/json")?;
        // serde_json messages can quote response values, which may be secrets.
        // Report only where the response stops matching the expected shape.
        serde_json::from_slice(&body).map_err(|e| {
            Error::api(format!("{} sent an answer this CLI can't read.", self.host)).cause(format!(
                "{:?} error at line {}, column {}",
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
            return Err(Error::api("That's a website, but not Coolify.")
                .cause("GET /api/v1/version did not return a version"));
        }
        Ok(version.to_owned())
    }

    /// Returns the name of the token's team (`GET /teams/current`). A token
    /// limited to some projects cannot read it, so the name is optional.
    pub fn team(&self) -> Result<Option<String>> {
        match self.get::<Value>("/teams/current") {
            Ok(team) => Ok(team["name"]
                .as_str()
                .map(|n| {
                    n.chars()
                        .filter(|c| !c.is_control())
                        .take(80)
                        .collect::<String>()
                })
                .filter(|n| !n.trim().is_empty())),
            Err(e) if matches!(e.kind(), Kind::Auth | Kind::NotFound) => Ok(None),
            Err(e) => Err(e),
        }
    }

    /// Sends `method /api/v1{path}`, with `body` as JSON, and returns the
    /// body of the answer.
    pub fn send(&self, method: Method, path: &str, body: Option<Vec<u8>>) -> Result<Vec<u8>> {
        let body = body.map(|body| ("application/json", body));
        self.request(method, path, "application/json", body, TIMEOUT)
    }

    /// Posts a large body of any type, such as one chunk of a file upload,
    /// with a timeout long enough for a slow connection.
    /// Like `send`, for the few requests that Coolify answers only after
    /// work at another service.
    pub fn send_slow(&self, method: Method, path: &str, body: Option<Vec<u8>>) -> Result<Vec<u8>> {
        let body = body.map(|body| ("application/json", body));
        self.request(method, path, "application/json", body, UPLOAD_TIMEOUT)
    }

    pub fn upload(&self, path: &str, content_type: &str, body: Vec<u8>) -> Result<Vec<u8>> {
        let body = Some((content_type, body));
        self.request(Method::POST, path, "application/json", body, UPLOAD_TIMEOUT)
    }

    fn call(&self, path: &str, accept: &str) -> Result<Vec<u8>> {
        self.request(Method::GET, path, accept, None, TIMEOUT)
    }

    fn request(
        &self,
        method: Method,
        path: &str,
        accept: &str,
        body: Option<(&str, Vec<u8>)>,
        timeout: Duration,
    ) -> Result<Vec<u8>> {
        let Some(alias) = self.alias.as_ref().filter(|a| a.path(path, "").is_some()) else {
            return self.attempt(method, path, accept, body, timeout);
        };
        if let Some(uuid) = alias.uuid.get() {
            let path = alias.path(path, uuid).unwrap_or_default();
            return self.attempt(method, &path, accept, body, timeout);
        }
        let again = body.clone();
        match self.attempt(method.clone(), path, accept, body, timeout) {
            Err(e) if e.kind() == Kind::NotFound => {
                let uuid = (alias.find)(self)?;
                if uuid == alias.name {
                    return Err(e);
                }
                let uuid = alias.uuid.get_or_init(|| uuid);
                let path = alias.path(path, uuid).unwrap_or_default();
                self.attempt(method, &path, accept, again, timeout)
            }
            Ok(answer) => {
                // Coolify has it, so it is a UUID: no look-up later either.
                alias.uuid.get_or_init(|| alias.name.clone());
                Ok(answer)
            }
            other => other,
        }
    }

    fn attempt(
        &self,
        method: Method,
        path: &str,
        accept: &str,
        body: Option<(&str, Vec<u8>)>,
        timeout: Duration,
    ) -> Result<Vec<u8>> {
        let request = Request::builder()
            .method(method)
            .uri(format!("{}{path}", self.base))
            .header("Authorization", &self.authorization)
            .header("Accept", accept);
        let invalid = |e: ureq::http::Error| {
            Error::config("That isn't a valid API path.").cause(e.to_string())
        };
        let sent = match body {
            Some((content_type, body)) => {
                let request = request
                    .header("Content-Type", content_type)
                    .body(body)
                    .map_err(invalid)?;
                let request = self
                    .agent
                    .configure_request(request)
                    .timeout_global(Some(timeout))
                    .build();
                self.agent.run(request)
            }
            // A GET has no body. Other methods without one send an empty
            // body with `Content-Length: 0`: with `()` they would go out as
            // `Transfer-Encoding: chunked`, which some servers and proxies
            // handle badly (a server that ignores the chunk leaves it unread
            // and can reset the connection before the answer arrives).
            None if request.method_ref() == Some(&Method::GET) => {
                self.agent.run(request.body(()).map_err(invalid)?)
            }
            None => {
                let request = request.body(Vec::new()).map_err(invalid)?;
                let request = self
                    .agent
                    .configure_request(request)
                    .timeout_global(Some(timeout))
                    .build();
                self.agent.run(request)
            }
        };
        let mut response = sent.map_err(|e| network_error(&self.host, &e))?;
        let status = response.status().as_u16();
        if !(200..=299).contains(&status) {
            let body = response
                .body_mut()
                .with_config()
                .limit(ERROR_BODY_LIMIT)
                .read_to_vec()
                .unwrap_or_default();
            return Err(status_error(status, &body, &self.host));
        }
        response
            .body_mut()
            .with_config()
            .limit(BODY_LIMIT)
            .read_to_vec()
            .map_err(|e| {
                Error::api(format!("Couldn't read the answer from {}.", self.host))
                    .cause(e.to_string())
            })
    }
}

#[cfg(test)]
mod tests {
    use super::{Net, check_transport, classify, network_error, status_error, unencrypted};
    use crate::error::Kind;
    use std::io;

    /// The code, not the localized text, marks a DNS failure on Windows.
    #[cfg(windows)]
    #[test]
    fn windows_dns_codes_are_dns() {
        for code in 11001..=11004 {
            let error = ureq::Error::Io(io::Error::from_raw_os_error(code));
            assert!(matches!(classify(&error), Net::Dns), "{code}");
        }
    }

    #[test]
    fn plain_http_to_a_remote_host_needs_insecure() {
        for local in [
            "http://localhost:8000",
            "http://127.0.0.1",
            "http://[::1]:8000",
        ] {
            assert_eq!(check_transport(local, false).ok(), Some(true), "{local}");
            assert!(!unencrypted(local), "{local}");
        }
        let remote = "http://203.0.113.7:8000";
        assert!(check_transport(remote, false).is_err());
        assert_eq!(check_transport(remote, true).ok(), Some(false));
        assert!(unencrypted(remote));
        assert!(!unencrypted("https://203.0.113.7"));
    }

    #[test]
    fn network_failures_get_plain_copy() {
        let io = |kind, text: &str| ureq::Error::Io(io::Error::new(kind, text.to_owned()));
        let cases = [
            (ureq::Error::HostNotFound, Net::Dns),
            (
                io(
                    io::ErrorKind::Other,
                    "failed to lookup address information: nodename nor servname provided, or not known",
                ),
                Net::Dns,
            ),
            (
                io(
                    io::ErrorKind::Other,
                    "failed to lookup address information: Name or service not known",
                ),
                Net::Dns,
            ),
            (
                io(
                    io::ErrorKind::ConnectionRefused,
                    "Connection refused (os error 61)",
                ),
                Net::Down,
            ),
            (
                io(io::ErrorKind::TimedOut, "operation timed out"),
                Net::Down,
            ),
            (ureq::Error::ConnectionFailed, Net::Down),
            (ureq::Error::Timeout(ureq::Timeout::Connect), Net::Down),
            (ureq::Error::Timeout(ureq::Timeout::Global), Net::Slow),
            (ureq::Error::Timeout(ureq::Timeout::RecvResponse), Net::Slow),
            (
                io(
                    io::ErrorKind::InvalidData,
                    "invalid peer certificate: UnknownIssuer",
                ),
                Net::Tls,
            ),
            (ureq::Error::Tls("bad"), Net::Tls),
            (ureq::Error::TooManyRedirects, Net::Other),
        ];
        for (error, expected) in &cases {
            assert_eq!(&classify(error), expected, "{error}");
        }
        let dns = network_error("coolify.example.com", &cases[0].0);
        assert_eq!(
            dns.message(),
            "Hmm, coolify.example.com doesn't seem to exist."
        );
        let down = network_error("coolify.example.com", &cases[3].0);
        assert_eq!(
            down.message(),
            "coolify.example.com is there but not answering. Is Coolify running?"
        );
        assert_eq!(
            down.raw_cause(),
            Some("io: Connection refused (os error 61)")
        );
        let slow = network_error("coolify.example.com", &cases[7].0);
        assert_eq!(slow.message(), "coolify.example.com didn't answer in time.");
        let tls = network_error("coolify.example.com", &cases[9].0);
        assert_eq!(
            tls.message(),
            "Couldn't verify coolify.example.com's certificate."
        );
    }

    #[test]
    fn statuses_get_plain_copy() {
        let host = "coolify.example.com";
        let e = status_error(401, b"{\"message\":\"Unauthenticated.\"}", host);
        assert_eq!(
            (e.kind(), e.message()),
            (Kind::Auth, "That token didn't work.")
        );
        let e = status_error(
            403,
            b"{\"message\":\"Missing required permissions: read\"}",
            host,
        );
        assert_eq!(e.message(), "That token is missing the read permission.");
        let e = status_error(
            403,
            b"{\"success\":false,\"message\":\"API is disabled.\"}",
            host,
        );
        assert_eq!(e.message(), "The API is turned off on coolify.example.com.");
        // Another reason shows as Coolify says it, without control characters.
        let e = status_error(403, b"{\"message\":\"Root team only.\\u001b[2J\"}", host);
        assert_eq!(
            e.message(),
            "coolify.example.com refused that (403): Root team only. [2J"
        );
        let e = status_error(404, b"{\"message\":\"Project not found.\"}", host);
        assert_eq!(
            e.message(),
            "coolify.example.com doesn't have that (404): Project not found."
        );
        let e = status_error(404, b"{\"message\":\"Not found.\",\"docs\":\"x\"}", host);
        assert_eq!(e.message(), "coolify.example.com doesn't have that (404).");
        let e = status_error(
            422,
            b"{\"errors\":{\"host_path\":[\"This field is not allowed.\"],\"name\":[\"The name field is required.\"]}}",
            host,
        );
        assert_eq!(
            e.next_step(),
            Some("host_path: This field is not allowed. The name field is required.")
        );
        let e = status_error(
            403,
            b"{\"message\":\"Missing required permissions: read\\u001b[31m\"}",
            host,
        );
        assert!(!e.message().contains('\u{1b}'));
        assert_eq!(status_error(404, b"", host).kind(), Kind::NotFound);
        assert!(status_error(302, b"", host).message().contains("302"));
        assert_eq!(status_error(500, b"", host).raw_cause(), Some("HTTP 500"));
        // A conflict says Coolify's reason, without control characters.
        let e = status_error(
            409,
            b"{\"message\":\"Environment variable already exists.\\u001b[2J\"}",
            host,
        );
        assert_eq!(
            e.message(),
            "coolify.example.com answered with 409: Environment variable already exists. [2J"
        );
    }
}

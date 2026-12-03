#![allow(dead_code)] // Each test crate uses a different part of this module.

use serde_json::{Value, json};
use std::{
    fs,
    io::{self, BufRead, BufReader, Write},
    net::TcpListener,
    path::PathBuf,
    process::{Command, Output, Stdio},
    thread,
    time::{Duration, Instant},
};
use tempfile::{TempDir, tempdir};

/// A temporary home folder with a Coolify config that has two contexts.
pub struct Fixture {
    pub home: TempDir,
    pub path: PathBuf,
}

impl Fixture {
    pub fn new(url: &str) -> Self {
        let home = tempdir().unwrap();
        let base = if cfg!(windows) {
            home.path().to_owned()
        } else {
            home.path().join(".config")
        };
        let dir = base.join("coolify");
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("config.json");
        let doc = json!({"lastUpdateCheckTime":"unchanged","future":[1,2],
            "instances":[{"name":"first","fqdn":"https://one.invalid","token":"first-secret","default":true},
            {"name":"second","fqdn":url,"token":"second-secret","extra":{"enabled":true}}]});
        fs::write(&path, doc.to_string()).unwrap();
        Self { home, path }
    }

    pub fn run(&self, args: &[&str]) -> Output {
        self.run_with_env(args, &[])
    }

    /// Runs the CLI with only the given Coolify variables set, so the
    /// developer's own `COOLIFY_*` variables cannot change a test.
    pub fn run_with_env(&self, args: &[&str], vars: &[(&str, &str)]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_coolify"))
            .args(args)
            .env("HOME", self.home.path())
            .env("APPDATA", self.home.path())
            .env_remove("COOLIFY_URL")
            .env_remove("COOLIFY_TOKEN")
            .env_remove("COOLIFY_STYLE")
            .envs(vars.iter().copied())
            .output()
            .unwrap()
    }

    /// Runs the CLI in the folder `dir`.
    pub fn run_in(&self, dir: &std::path::Path, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_coolify"))
            .args(args)
            .current_dir(dir)
            .env("HOME", self.home.path())
            .env("APPDATA", self.home.path())
            .env_remove("COOLIFY_URL")
            .env_remove("COOLIFY_TOKEN")
            .env_remove("COOLIFY_STYLE")
            .output()
            .unwrap()
    }

    /// Runs the CLI with `input` on stdin.
    pub fn run_with_stdin(&self, args: &[&str], vars: &[(&str, &str)], input: &str) -> Output {
        let mut child = Command::new(env!("CARGO_BIN_EXE_coolify"))
            .args(args)
            .env("HOME", self.home.path())
            .env("APPDATA", self.home.path())
            .env_remove("COOLIFY_URL")
            .env_remove("COOLIFY_TOKEN")
            .env_remove("COOLIFY_STYLE")
            .envs(vars.iter().copied())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        child
            .stdin
            .take()
            .unwrap()
            .write_all(input.as_bytes())
            .unwrap();
        child.wait_with_output().unwrap()
    }

    pub fn read(&self) -> Value {
        serde_json::from_slice(&fs::read(&self.path).unwrap()).unwrap()
    }

    pub fn write(&self, doc: &Value) {
        fs::write(&self.path, doc.to_string()).unwrap();
    }
}

/// Builds a raw HTTP/1.1 response.
pub fn response(status: &str, body: &[u8]) -> Vec<u8> {
    let mut out = format!(
        "HTTP/1.1 {status}\r\nLocation: http://127.0.0.1:1/\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    )
    .into_bytes();
    out.extend_from_slice(body);
    out
}

/// One request, as the test server read it.
struct Seen {
    /// The request line and the headers.
    head: Vec<String>,
    body: String,
}

impl Seen {
    /// `METHOD /path`, without the HTTP version.
    fn line(&self) -> String {
        self.head[0].trim_end_matches(" HTTP/1.1").to_owned()
    }
}

/// Starts a server on a loopback port that answers `count` requests, one
/// connection each. `answer` gives the reply to request number `n`, and
/// `finish` turns the requests into what the test wants back. The server
/// gives up after 15 seconds without a request, so a CLI that never
/// connects fails the test instead of hanging it.
///
/// It always reads the whole request, body included, before it answers: a
/// server that closes a socket with unread bytes resets the connection on
/// Windows.
fn start<T: Send + 'static>(
    count: usize,
    mut answer: impl FnMut(usize, &Seen) -> Vec<u8> + Send + 'static,
    finish: impl FnOnce(Vec<Seen>) -> T + Send + 'static,
) -> (String, thread::JoinHandle<T>) {
    let server = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", server.local_addr().unwrap());
    server.set_nonblocking(true).unwrap();
    let handle = thread::spawn(move || {
        let mut seen: Vec<Seen> = Vec::new();
        while seen.len() < count {
            let deadline = Instant::now() + Duration::from_secs(15);
            let stream = loop {
                match server.accept() {
                    Ok((stream, _)) => break stream,
                    Err(e)
                        if e.kind() == io::ErrorKind::WouldBlock && Instant::now() < deadline =>
                    {
                        thread::sleep(Duration::from_millis(10));
                    }
                    Err(e) => panic!("the CLI sent {} of {count} requests: {e}", seen.len()),
                }
            };
            stream.set_nonblocking(false).unwrap();
            stream
                .set_read_timeout(Some(Duration::from_secs(10)))
                .unwrap();
            let mut reader = BufReader::new(&stream);
            let mut head = Vec::new();
            loop {
                let mut line = String::new();
                reader.read_line(&mut line).unwrap();
                let line = line.trim_end().to_owned();
                if line.is_empty() {
                    break;
                }
                head.push(line);
            }
            let length = head
                .iter()
                .find_map(|h| {
                    let (name, value) = h.split_once(':')?;
                    name.eq_ignore_ascii_case("content-length")
                        .then(|| value.trim().parse::<usize>().unwrap())
                })
                .unwrap_or(0);
            let mut body = vec![0; length];
            io::Read::read_exact(&mut reader, &mut body).unwrap();
            let request = Seen {
                head,
                // Lossy: an upload can be binary, such as a .tar.gz.
                body: String::from_utf8_lossy(&body).into_owned(),
            };
            // The CLI can close the connection early, for example on a large body.
            (&stream).write_all(&answer(seen.len(), &request)).ok();
            seen.push(request);
        }
        finish(seen)
    });
    (url, handle)
}

/// Serves one response and returns the URL (with a trailing slash) and
/// the request head.
pub fn serve(response: Vec<u8>) -> (String, thread::JoinHandle<Vec<String>>) {
    let (url, handle) = start(
        1,
        move |_, _| response.clone(),
        |mut seen| seen.remove(0).head,
    );
    (format!("{url}/"), handle)
}

/// Like `serve`, but also returns the request body after the head.
pub fn serve_body(response: Vec<u8>) -> (String, thread::JoinHandle<(Vec<String>, String)>) {
    start(
        1,
        move |_, _| response.clone(),
        |mut seen| {
            let request = seen.remove(0);
            (request.head, request.body)
        },
    )
}

/// Runs one command with `--context second` against a server that gives
/// one answer. Returns the output, the request line (`METHOD /path
/// HTTP/1.1`), and the request body.
pub fn exchange(args: &[&str], stdin: &str, status: &str, body: &str) -> (Output, String, String) {
    let (url, server) = serve_body(response(status, body.as_bytes()));
    let f = Fixture::new(&url);
    let mut args = args.to_vec();
    args.extend(["--context", "second"]);
    let out = f.run_with_stdin(&args, &[], stdin);
    let (head, sent) = server.join().unwrap();
    (out, head[0].clone(), sent)
}

/// Serves one response per request, chosen by path, for `count` requests.
/// Returns the request heads in order.
pub fn serve_routes(
    routes: Vec<(&'static str, Vec<u8>)>,
    count: usize,
) -> (String, thread::JoinHandle<Vec<Vec<String>>>) {
    let answer = move |_, request: &Seen| {
        let path = request.head[0].split(' ').nth(1).unwrap_or_default();
        let (_, reply) = routes
            .iter()
            .find(|(p, _)| *p == path)
            .unwrap_or_else(|| panic!("unexpected request: {path}"));
        reply.clone()
    };
    start(count, answer, |seen| {
        seen.into_iter().map(|r| r.head).collect()
    })
}

/// Serves `count` requests. Each request gets the reply of the route whose
/// key is its `METHOD /path` (with the query). Returns each request line and
/// body, in order.
pub fn serve_requests(
    routes: Vec<(&'static str, Vec<u8>)>,
    count: usize,
) -> (String, thread::JoinHandle<Vec<(String, String)>>) {
    let answer = move |_, request: &Seen| {
        let line = request.line();
        let (_, reply) = routes
            .iter()
            .find(|(key, _)| *key == line)
            .unwrap_or_else(|| panic!("unexpected request: {line}"));
        reply.clone()
    };
    start(count, answer, |seen| {
        seen.into_iter().map(|r| (r.line(), r.body)).collect()
    })
}

/// Answers one request after the other with `responses`, in order, and
/// returns the first line of each request.
pub fn serve_sequence(responses: Vec<Vec<u8>>) -> (String, thread::JoinHandle<Vec<String>>) {
    let count = responses.len();
    start(
        count,
        move |n, _| responses[n].clone(),
        |seen| seen.into_iter().map(|r| r.head[0].clone()).collect(),
    )
}

/// A healthy Coolify: health, version, and team.
pub fn coolify_routes() -> Vec<(&'static str, Vec<u8>)> {
    vec![
        ("/api/health", response("200 OK", b"OK")),
        ("/api/v1/version", response("200 OK", b"4.7.10\n")),
        (
            "/api/v1/teams/current",
            response("200 OK", br#"{"id":0,"name":"Root Team"}"#),
        ),
    ]
}

/// Parses the JSON error that a failed `--format json` command prints.
pub fn json_error(output: &Output) -> (String, String) {
    let error: Value = serde_json::from_slice(&output.stderr).unwrap();
    (
        error["error"]["kind"].as_str().unwrap().to_owned(),
        error["error"]["message"].as_str().unwrap().to_owned(),
    )
}

/// One command of the CLI, from `llms-full.txt`.
pub struct Cli {
    pub path: Vec<String>,
    /// The choices of each positional argument (empty: any text).
    pub positionals: Vec<Vec<String>>,
    /// The name of each positional argument: `UUID`, `FILE`.
    pub positional_names: Vec<String>,
    pub flags: Vec<Flag>,
}

pub struct Flag {
    pub name: String,
    /// `--flag <VALUE>`.
    pub takes_value: bool,
    /// `--flag[=<BOOL>]`.
    pub optional_value: bool,
    /// `FILE` in `--flag <FILE>`.
    pub value_name: String,
    /// The help says `(required)`.
    pub required: bool,
    pub choices: Vec<String>,
}

/// The choices in a help line: `(required; values: a, b)`.
fn choices(line: &str) -> Vec<String> {
    line.split_once("values: ")
        .map_or_else(Vec::new, |(_, rest)| {
            rest.trim_end_matches(')')
                .split(", ")
                .map(|choice| choice.trim_matches('`').to_owned())
                .collect()
        })
}

/// Every command that only talks to the Coolify of the test. `update`
/// would download a release, and a context with a random address would
/// look that address up.
pub fn commands() -> Vec<Cli> {
    let text = fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/llms-full.txt")).unwrap();
    let mut commands = Vec::new();
    for section in text.split("\n## coolify ").skip(1) {
        let mut lines = section.lines();
        let path: Vec<String> = lines
            .next()
            .unwrap()
            .split(' ')
            .map(str::to_owned)
            .collect();
        let name = path.join(" ");
        if [
            "update",
            "context add",
            "context update",
            "context set-token",
        ]
        .contains(&name.as_str())
        {
            continue;
        }
        // `<--name <NAME>|--description <DESCRIPTION>>` in the usage line:
        // the command needs one of these flags. The first one is enough.
        let usage = section
            .lines()
            .find(|line| line.starts_with("Usage:"))
            .unwrap_or_default();
        let one_of: Vec<String> = usage
            .split("<--")
            .skip(1)
            .map(|rest| format!("--{}", rest.split([' ', '|', '>', '[']).next().unwrap()))
            .collect();
        let mut command = Cli {
            path,
            positionals: Vec::new(),
            positional_names: Vec::new(),
            flags: Vec::new(),
        };
        for line in lines.filter(|line| line.starts_with("  ")) {
            let line = line.trim_start();
            if let Some(rest) = line.strip_prefix('<') {
                command
                    .positional_names
                    .push(rest.split('>').next().unwrap().to_owned());
                command.positionals.push(choices(line));
            } else if let Some(start) = line.find("--") {
                let flag = line[start..].split("  ").next().unwrap();
                let name = flag.split([' ', '[']).next().unwrap().to_owned();
                // `--flag <VALUE>`: the name of the value.
                let value_name = flag
                    .split_once(" <")
                    .map(|(_, rest)| rest.trim_end_matches('>').to_owned())
                    .unwrap_or_default();
                command.flags.push(Flag {
                    value_name,
                    takes_value: flag.contains(" <"),
                    optional_value: flag.contains("[="),
                    required: line.contains("(required") || one_of.contains(&name),
                    choices: choices(line),
                    name,
                });
            }
        }
        commands.push(command);
    }
    assert!(
        commands.len() > 300,
        "llms-full.txt has only {} commands",
        commands.len()
    );
    commands
}

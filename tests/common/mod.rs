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

/// Serves one response on a loopback port and returns the URL and the
/// request head. The server gives up after 10 seconds, so a CLI that never
/// connects fails the test instead of hanging it.
pub fn serve(response: Vec<u8>) -> (String, thread::JoinHandle<Vec<String>>) {
    let server = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/", server.local_addr().unwrap());
    server.set_nonblocking(true).unwrap();
    let handle = thread::spawn(move || {
        let deadline = Instant::now() + Duration::from_secs(10);
        let stream = loop {
            match server.accept() {
                Ok((stream, _)) => break stream,
                Err(e) if e.kind() == io::ErrorKind::WouldBlock && Instant::now() < deadline => {
                    thread::sleep(Duration::from_millis(10));
                }
                Err(e) => panic!("the CLI sent no request: {e}"),
            }
        };
        stream.set_nonblocking(false).unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(10)))
            .unwrap();
        let head = BufReader::new(&stream)
            .lines()
            .map(Result::unwrap)
            .take_while(|line| !line.is_empty())
            .collect();
        // The CLI can close the connection early, for example on a large body.
        (&stream).write_all(&response).ok();
        head
    });
    (url, handle)
}

/// Like `serve`, but also reads the request body (by its Content-Length)
/// and returns it after the head.
pub fn serve_body(response: Vec<u8>) -> (String, thread::JoinHandle<(Vec<String>, String)>) {
    let server = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", server.local_addr().unwrap());
    server.set_nonblocking(true).unwrap();
    let handle = thread::spawn(move || {
        let deadline = Instant::now() + Duration::from_secs(10);
        let stream = loop {
            match server.accept() {
                Ok((stream, _)) => break stream,
                Err(e) if e.kind() == io::ErrorKind::WouldBlock && Instant::now() < deadline => {
                    thread::sleep(Duration::from_millis(10));
                }
                Err(e) => panic!("the CLI sent no request: {e}"),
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
        (&stream).write_all(&response).ok();
        (head, String::from_utf8(body).unwrap())
    });
    (url, handle)
}

/// Serves one response per request, chosen by path, for `count` requests.
/// Returns the request heads in order. Like `serve`, it gives up after 10
/// seconds without a request.
pub fn serve_routes(
    routes: Vec<(&'static str, Vec<u8>)>,
    count: usize,
) -> (String, thread::JoinHandle<Vec<Vec<String>>>) {
    let server = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", server.local_addr().unwrap());
    server.set_nonblocking(true).unwrap();
    let handle = thread::spawn(move || {
        let mut heads = Vec::new();
        while heads.len() < count {
            let deadline = Instant::now() + Duration::from_secs(10);
            let stream = loop {
                match server.accept() {
                    Ok((stream, _)) => break stream,
                    Err(e)
                        if e.kind() == io::ErrorKind::WouldBlock && Instant::now() < deadline =>
                    {
                        thread::sleep(Duration::from_millis(10));
                    }
                    Err(e) => panic!("the CLI sent {} of {count} requests: {e}", heads.len()),
                }
            };
            stream.set_nonblocking(false).unwrap();
            stream
                .set_read_timeout(Some(Duration::from_secs(10)))
                .unwrap();
            let head: Vec<String> = BufReader::new(&stream)
                .lines()
                .map(Result::unwrap)
                .take_while(|line| !line.is_empty())
                .collect();
            let path = head[0].split(' ').nth(1).unwrap_or_default().to_owned();
            let (_, reply) = routes
                .iter()
                .find(|(p, _)| *p == path)
                .unwrap_or_else(|| panic!("unexpected request: {path}"));
            (&stream).write_all(reply).ok();
            heads.push(head);
        }
        heads
    });
    (url, handle)
}

/// Serves `count` requests. Each request gets the reply of the route whose
/// key is its `METHOD /path` (with the query). Returns each request line and
/// body, in order. Like `serve`, it gives up after 10 seconds.
pub fn serve_requests(
    routes: Vec<(&'static str, Vec<u8>)>,
    count: usize,
) -> (String, thread::JoinHandle<Vec<(String, String)>>) {
    let server = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", server.local_addr().unwrap());
    server.set_nonblocking(true).unwrap();
    let handle = thread::spawn(move || {
        let mut seen = Vec::new();
        while seen.len() < count {
            let deadline = Instant::now() + Duration::from_secs(10);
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
            let line = head[0].trim_end_matches(" HTTP/1.1").to_owned();
            let (_, reply) = routes
                .iter()
                .find(|(key, _)| *key == line)
                .unwrap_or_else(|| panic!("unexpected request: {line}"));
            (&stream).write_all(reply).ok();
            seen.push((line, String::from_utf8(body).unwrap()));
        }
        seen
    });
    (url, handle)
}

/// A healthy Coolify: health, version, and team.
pub fn coolify_routes() -> Vec<(&'static str, Vec<u8>)> {
    vec![
        ("/api/health", response("200 OK", b"OK")),
        ("/api/v1/version", response("200 OK", b"4.0.0-beta.460\n")),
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

/// Answers one request after the other with `responses`, in order, and
/// returns the first line of each request.
pub fn serve_sequence(responses: Vec<Vec<u8>>) -> (String, thread::JoinHandle<Vec<String>>) {
    let server = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", server.local_addr().unwrap());
    server.set_nonblocking(true).unwrap();
    let handle = thread::spawn(move || {
        let mut lines = Vec::new();
        for response in responses {
            let deadline = Instant::now() + Duration::from_secs(15);
            let stream = loop {
                match server.accept() {
                    Ok((stream, _)) => break stream,
                    Err(e)
                        if e.kind() == io::ErrorKind::WouldBlock && Instant::now() < deadline =>
                    {
                        thread::sleep(Duration::from_millis(10));
                    }
                    Err(e) => panic!("the CLI sent {} requests: {e}", lines.len()),
                }
            };
            stream.set_nonblocking(false).unwrap();
            stream
                .set_read_timeout(Some(Duration::from_secs(10)))
                .unwrap();
            let head: Vec<String> = BufReader::new(&stream)
                .lines()
                .map(Result::unwrap)
                .take_while(|line| !line.is_empty())
                .collect();
            (&stream).write_all(&response).ok();
            lines.push(head[0].clone());
        }
        lines
    });
    (url, handle)
}

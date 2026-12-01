//! Servers that break the rules of HTTP, and one that follows them slowly.
//! The CLI must end in time with an error of its own (never a crash or a
//! hang), must not read without end, and must never follow a redirect: it
//! would carry the API token to another host.
use serde_json::Value;
use std::{
    io::{BufRead, BufReader, Read, Write},
    net::{TcpListener, TcpStream},
    process::{Command, Output, Stdio},
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    thread,
    time::{Duration, Instant},
};
use tempfile::tempdir;

/// Reads one request (head and body) and returns its head.
fn read_request(stream: &TcpStream) -> String {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
    let mut reader = BufReader::new(stream);
    let mut head = String::new();
    let mut length = 0;
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line).unwrap_or(0) == 0 || line.trim_end().is_empty() {
            break;
        }
        if let Some((name, value)) = line.split_once(':')
            && name.eq_ignore_ascii_case("content-length")
        {
            length = value.trim().parse().unwrap_or(0);
        }
        head.push_str(&line);
    }
    let mut body = vec![0; length];
    let _ = reader.read_exact(&mut body);
    head
}

/// A server on a loopback port. `answer` gets each connection after its
/// request was read. Returns the URL and the number of connections so far.
fn server(answer: impl Fn(TcpStream, &str) + Send + 'static) -> (String, Arc<AtomicUsize>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let count = Arc::new(AtomicUsize::new(0));
    let shared = Arc::clone(&count);
    thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            shared.fetch_add(1, Ordering::SeqCst);
            let head = read_request(&stream);
            answer(stream, &head);
        }
    });
    (url, count)
}

/// Runs the CLI against `url`. A run that does not end in `limit` seconds
/// fails the test.
fn run(url: &str, args: &[&str], limit: u64) -> (Output, Duration) {
    let home = tempdir().unwrap();
    let mut child = Command::new(env!("CARGO_BIN_EXE_coolify"))
        .args(args)
        .env("HOME", home.path())
        .env("APPDATA", home.path())
        .env("COOLIFY_URL", url)
        .env("COOLIFY_TOKEN", "9|FaultTestToken")
        .env_remove("COOLIFY_STYLE")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let read = |mut pipe: Box<dyn Read + Send>| {
        thread::spawn(move || {
            let mut bytes = Vec::new();
            let _ = pipe.read_to_end(&mut bytes);
            bytes
        })
    };
    let stdout = read(Box::new(child.stdout.take().unwrap()));
    let stderr = read(Box::new(child.stderr.take().unwrap()));
    let start = Instant::now();
    let status = loop {
        if let Some(status) = child.try_wait().unwrap() {
            break status;
        }
        if start.elapsed() > Duration::from_secs(limit) {
            child.kill().unwrap();
            panic!("coolify {args:?} did not end in {limit} seconds");
        }
        thread::sleep(Duration::from_millis(5));
    };
    let out = Output {
        status,
        stdout: stdout.join().unwrap(),
        stderr: stderr.join().unwrap(),
    };
    (out, start.elapsed())
}

/// The command failed with an error of the CLI: one JSON line with a kind
/// and a message, and an exit code for an API or a network problem.
fn failed(out: &Output) -> String {
    let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
    assert!(
        matches!(out.status.code(), Some(1 | 6)),
        "exit {:?}: {stderr}",
        out.status.code()
    );
    assert!(!stderr.contains("panicked"), "{stderr}");
    let error: Value = serde_json::from_str(stderr.lines().last().unwrap_or_default())
        .unwrap_or_else(|e| panic!("no JSON error ({e}): {stderr}"));
    assert!(error["error"]["message"].is_string(), "{stderr}");
    assert!(
        out.stdout.len() < 1024,
        "an error printed {} bytes on stdout",
        out.stdout.len()
    );
    stderr
}

const LIST: &[&str] = &["project", "list", "--format", "json"];

#[test]
fn connections_that_break() {
    // Closed right after the request.
    let (url, _) = server(|stream, _| drop(stream));
    failed(&run(&url, LIST, 20).0);

    // Half a status line.
    let (url, _) = server(|mut stream, _| {
        let _ = stream.write_all(b"HTTP/1.1 2");
    });
    failed(&run(&url, LIST, 20).0);

    // The head, then nothing of the body that it promises.
    let (url, _) = server(|mut stream, _| {
        let _ = stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 100\r\n\r\n[{\"uuid\":");
    });
    failed(&run(&url, LIST, 20).0);

    // The same for a change: the CLI can't know if it went through.
    let (url, _) = server(|mut stream, _| {
        let _ = stream.write_all(b"HTTP/1.1 201 Created\r\nContent-Length: 50\r\n\r\n{\"uu");
    });
    let create = ["project", "create", "--name", "x", "--format", "json"];
    failed(&run(&url, &create, 20).0);

    // Bytes that are no HTTP, and a head without an end.
    let (url, _) = server(|mut stream, _| {
        let _ = stream.write_all(&[0, 159, 146, 150, 255, 13, 10, 13, 10]);
    });
    failed(&run(&url, LIST, 20).0);
    let (url, _) = server(|mut stream, _| {
        let _ = stream.write_all(b"HTTP/1.1 200 OK\r\nX-Long: ");
        let line = vec![b'a'; 64 * 1024];
        for _ in 0..64 {
            if stream.write_all(&line).is_err() {
                break;
            }
        }
    });
    failed(&run(&url, LIST, 30).0);
}

/// An answer without end: the CLI stops at its limit and reports it, and
/// does not keep it in memory or print it.
#[test]
fn answers_that_are_too_large() {
    let megabyte = vec![b'a'; 1024 * 1024];

    // A length over the limit of 16 MB.
    let chunk = megabyte.clone();
    let (url, _) = server(move |mut stream, _| {
        let _ = stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 67108864\r\n\r\n");
        for _ in 0..64 {
            if stream.write_all(&chunk).is_err() {
                break;
            }
        }
    });
    failed(&run(&url, LIST, 30).0);

    // Chunks that never stop. The CLI closes the connection, so the server
    // can't send all of its 256 MB.
    let sent = Arc::new(AtomicUsize::new(0));
    let (shared, chunk) = (Arc::clone(&sent), megabyte.clone());
    let (url, _) = server(move |mut stream, _| {
        let _ = stream.write_all(b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n");
        for _ in 0..256 {
            let ok = stream.write_all(b"100000\r\n").is_ok()
                && stream.write_all(&chunk).is_ok()
                && stream.write_all(b"\r\n").is_ok();
            if !ok {
                break;
            }
            shared.fetch_add(1, Ordering::SeqCst);
        }
    });
    failed(&run(&url, LIST, 30).0);
    thread::sleep(Duration::from_millis(300));
    assert!(
        sent.load(Ordering::SeqCst) < 64,
        "the CLI read {} MB",
        sent.load(Ordering::SeqCst)
    );

    // An error with a very long body: the reason at its start still shows.
    let chunk = megabyte;
    let (url, _) = server(move |mut stream, _| {
        let _ = stream
            .write_all(b"HTTP/1.1 500 Internal Server Error\r\nContent-Length: 8388608\r\n\r\n");
        for _ in 0..8 {
            if stream.write_all(&chunk).is_err() {
                break;
            }
        }
    });
    let stderr = failed(&run(&url, LIST, 30).0);
    assert!(stderr.contains("500"), "{stderr}");
}

/// A redirect is never followed, for any method: the token and the body
/// would go to the other host.
#[test]
fn redirects_are_not_followed() {
    let (other, connections) = server(|mut stream, _| {
        let _ = stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\n[]");
    });
    for status in [
        "301 Moved Permanently",
        "302 Found",
        "303 See Other",
        "307 Temporary Redirect",
        "308 Permanent Redirect",
    ] {
        let location = format!("{other}/api/v1/projects");
        let (url, _) = server(move |mut stream, _| {
            let answer =
                format!("HTTP/1.1 {status}\r\nLocation: {location}\r\nContent-Length: 0\r\n\r\n");
            let _ = stream.write_all(answer.as_bytes());
        });
        for args in [
            LIST,
            &["project", "create", "--name", "x", "--format", "json"][..],
            &["project", "delete", "p1", "--yes", "--format", "json"][..],
        ] {
            let (out, _) = run(&url, args, 20);
            assert_ne!(
                out.status.code(),
                Some(0),
                "{status}: {args:?} followed the redirect"
            );
            assert!(!String::from_utf8_lossy(&out.stderr).contains("panicked"));
        }
    }
    thread::sleep(Duration::from_millis(300));
    assert_eq!(
        connections.load(Ordering::SeqCst),
        0,
        "a request went to the other host"
    );
}

/// The token goes out only in the Authorization header: not in the path,
/// and not in another header.
#[test]
fn the_token_is_only_in_its_header() {
    let heads = Arc::new(std::sync::Mutex::new(Vec::new()));
    let shared = Arc::clone(&heads);
    let (url, _) = server(move |mut stream, head| {
        shared.lock().unwrap().push(head.to_owned());
        let _ = stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\n[]");
    });
    for args in [
        LIST,
        &["api", "/servers?token=no"][..],
        &["project", "create", "--name", "x"][..],
    ] {
        run(&url, args, 20);
    }
    let heads = heads.lock().unwrap();
    assert_eq!(heads.len(), 3);
    for head in heads.iter() {
        let with_token: Vec<String> = head
            .lines()
            .filter(|line| line.contains("FaultTestToken"))
            .map(str::to_lowercase)
            .collect();
        assert_eq!(
            with_token,
            ["authorization: bearer 9|faulttesttoken"],
            "{head}"
        );
        // No header tells more about this machine than the name of the CLI.
        let agent = head
            .lines()
            .find(|line| line.to_lowercase().starts_with("user-agent:"))
            .unwrap_or_default();
        assert!(
            agent.to_lowercase().starts_with("user-agent: coolify-cli/"),
            "{agent}"
        );
    }
}

/// A slow answer is still an answer.
#[test]
fn a_slow_answer_is_read() {
    let (url, _) = server(|mut stream, _| {
        thread::sleep(Duration::from_secs(3));
        let _ = stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 15\r\n\r\n");
        for part in [&b"[{\"uuid\""[..], b":\"p1\"}]"] {
            thread::sleep(Duration::from_secs(1));
            let _ = stream.write_all(part);
        }
    });
    let (out, _) = run(&url, LIST, 30);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&out.stdout).trim(),
        r#"[{"uuid":"p1"}]"#
    );
}

/// A server that takes the request and never answers: the CLI gives up at
/// its time limit and says that the work may still happen.
#[test]
fn a_server_that_never_answers() {
    let (url, _) = server(|stream, _| {
        thread::sleep(Duration::from_secs(60));
        drop(stream);
    });
    let (out, took) = run(
        &url,
        &["project", "create", "--name", "x", "--format", "json"],
        45,
    );
    assert_eq!(out.status.code(), Some(6));
    let stderr = failed(&out);
    assert!(stderr.contains("didn't answer in time"), "{stderr}");
    assert!(stderr.contains("may still do the work"), "{stderr}");
    assert!(
        took >= Duration::from_secs(25) && took <= Duration::from_secs(40),
        "{took:?}"
    );
}

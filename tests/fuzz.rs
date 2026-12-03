//! Random input for the CLI, without a Coolify: random arguments for every
//! command, random answers of the server, random `.env` files, and random
//! config files. Whatever comes in, the CLI must end with one of its exit
//! codes, never crash or hang, and print nothing that takes over a
//! terminal.
//!
//! Each test prints `FUZZ_SEED`; set it to repeat a run. `FUZZ_RUNS` sets
//! the number of cases of each test (CI runs many more than the default).
mod common;
mod live;

use common::{Cli, Flag, commands};
use live::{Random, STRANGE, check_exit, check_output};
use serde_json::{Value, json};
use std::{
    env, fs,
    io::{BufRead, BufReader, Read, Write},
    net::TcpListener,
    path::Path,
    process::{Command, Output, Stdio},
    sync::{Arc, Mutex},
    thread,
    time::{Duration, Instant},
};
use tempfile::{TempDir, tempdir};

/// The API token of every run. No output may ever have it.
const TOKEN: &str = "7|FuzzCanaryTokenZ9q";

/// A secret value that the test server sends. It may show only with
/// `--show-sensitive`.
const SECRET: &str = "CanarySecretValue7Qx";

fn runs() -> usize {
    env::var("FUZZ_RUNS")
        .ok()
        .and_then(|runs| runs.parse().ok())
        .unwrap_or(120)
}

/// What the test server sends next, and the body of the last request.
#[derive(Default)]
struct Exchange {
    answer: Vec<u8>,
    request: String,
    /// How many requests came in.
    count: usize,
}

/// A server on a loopback port that gives every request the current
/// answer. It runs until the test process ends.
fn server() -> (String, Arc<Mutex<Exchange>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let exchange = Arc::new(Mutex::new(Exchange::default()));
    let shared = Arc::clone(&exchange);
    thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(stream) = stream else { continue };
            let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
            let mut reader = BufReader::new(&stream);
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
            }
            let mut body = vec![0; length];
            let _ = reader.read_exact(&mut body);
            let answer = {
                let mut exchange = shared.lock().unwrap();
                exchange.request = String::from_utf8_lossy(&body).into_owned();
                exchange.count += 1;
                exchange.answer.clone()
            };
            let _ = (&stream).write_all(&answer);
        }
    });
    (url, exchange)
}

fn http(status: &str, body: &[u8]) -> Vec<u8> {
    let mut answer = format!(
        "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    )
    .into_bytes();
    answer.extend_from_slice(body);
    answer
}

/// Runs the CLI with a home folder of its own. A run that does not end in
/// 20 seconds is stopped: `None`.
fn run(home: &Path, url: Option<&str>, args: &[String], stdin: &str) -> Option<Output> {
    let mut command = Command::new(env!("CARGO_BIN_EXE_coolify"));
    command
        .args(args)
        .current_dir(home)
        .env("HOME", home)
        .env("APPDATA", home)
        .env_remove("COOLIFY_URL")
        .env_remove("COOLIFY_TOKEN")
        .env_remove("COOLIFY_STYLE")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if let Some(url) = url {
        command.env("COOLIFY_URL", url).env("COOLIFY_TOKEN", TOKEN);
    }
    let mut child = command
        .spawn()
        .unwrap_or_else(|e| panic!("coolify {args:?}: {e}"));
    let _ = child.stdin.take().unwrap().write_all(stdin.as_bytes());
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
        if start.elapsed() > Duration::from_secs(20) {
            child.kill().unwrap();
            child.wait().unwrap();
            return None;
        }
        thread::sleep(Duration::from_millis(2));
    };
    let out = Output {
        status,
        stdout: stdout.join().unwrap(),
        stderr: stderr.join().unwrap(),
    };
    // No command prints the token: not in an error, and not with --verbose.
    for text in [&out.stdout, &out.stderr] {
        assert!(
            !String::from_utf8_lossy(text).contains(TOKEN),
            "coolify {args:?} printed the API token"
        );
    }
    Some(out)
}

/// A value for an argument: mostly text that makes trouble.
fn value(random: &mut Random, choices: &[String]) -> String {
    if !choices.is_empty() && random.below(4) != 0 {
        return random.pick(choices).clone();
    }
    match random.below(8) {
        0 | 1 => (*random.pick(STRANGE)).to_owned(),
        2 | 3 => random.text(24),
        4 => random.below(100_000).to_string(),
        5 => "a1b2c3d4e5f6g7h8i9j0k1l2".to_owned(),
        6 => [
            "true",
            "false",
            "",
            "0",
            "daily",
            "/data",
            "https://a.example.com",
            "K=v",
        ][random.below(8)]
        .to_owned(),
        _ => "x".repeat(random.below(3000)),
    }
}

/// The field names that the answers of Coolify have most.
const KEYS: &[&str] = &[
    "uuid",
    "id",
    "name",
    "description",
    "status",
    "fqdn",
    "message",
    "errors",
    "settings",
    "data",
    "key",
    "value",
    "is_preview",
    "deployments",
    "deployment_uuid",
    "logs",
    "ip",
    "port",
    "created_at",
    "environments",
    "tags",
    "server",
    "destination",
    "image",
    "version",
    "executions",
    "private_key",
    "token",
    "applications",
    "databases",
    "persistent_storages",
    "file_storages",
    "resources",
    "team",
    "enabled",
    "frequency",
    "count",
    "real_value",
];

/// A random JSON value, at most a few levels deep.
fn any(random: &mut Random, depth: usize) -> Value {
    match random.below(if depth > 3 { 7 } else { 10 }) {
        0 => Value::Null,
        1 => json!(random.below(2) == 0),
        2 => json!(i64::try_from(random.next() >> 1).unwrap_or(0) - (1 << 62)),
        3 => json!(random.below(1000)),
        4 => json!((*random.pick(STRANGE))),
        5 => json!(random.text(30)),
        6 => json!(
            [
                "running:healthy",
                "exited",
                "finished",
                "failed",
                "in_progress",
                "queued"
            ][random.below(6)]
        ),
        7 | 8 => {
            let mut object = serde_json::Map::new();
            for _ in 0..random.below(8) {
                let key = if random.below(6) == 0 {
                    random.text(8)
                } else {
                    (*random.pick(KEYS)).to_owned()
                };
                object.insert(key, any(random, depth + 1));
            }
            Value::Object(object)
        }
        _ => Value::Array(
            (0..random.below(5))
                .map(|_| any(random, depth + 1))
                .collect(),
        ),
    }
}

/// A random answer of a server: what Coolify sends, what it sends with
/// every value replaced, and what no API should send.
fn answer(random: &mut Random) -> Vec<u8> {
    answer_with_status(random).1
}

/// `answer`, with the HTTP status when the answer is HTTP.
fn answer_with_status(random: &mut Random) -> (Option<u16>, Vec<u8>) {
    let status = *random.pick(&[
        "200 OK",
        "200 OK",
        "200 OK",
        "200 OK",
        "201 Created",
        "202 Accepted",
        "204 No Content",
        "400 Bad Request",
        "401 Unauthorized",
        "403 Forbidden",
        "404 Not Found",
        "409 Conflict",
        "422 Unprocessable Entity",
        "429 Too Many Requests",
        "500 Internal Server Error",
        "502 Bad Gateway",
        "503 Service Unavailable",
        "302 Found",
        "999 Odd",
    ]);
    let body = match random.below(12) {
        0 => Vec::new(),
        1 => b"<html><body>502 Bad Gateway \x1b[31mred\x1b[0m</body></html>".to_vec(),
        2 => {
            // JSON that stops in the middle.
            let text = any(random, 0).to_string();
            let cut = random.below(text.len() + 1);
            text.as_bytes()[..cut].to_vec()
        }
        3 => (0..random.below(200))
            .map(|_| u8::try_from(random.below(256)).unwrap())
            .collect(),
        4 => format!("[{}", "[".repeat(random.below(400))).into_bytes(),
        _ => any(random, 0).to_string().into_bytes(),
    };
    if random.below(25) == 0 {
        // No HTTP at all.
        return (None, body);
    }
    (status[..3].parse().ok(), http(status, &body))
}

/// A home folder with a saved context for `url`.
fn home(url: &str) -> TempDir {
    let home = tempdir().unwrap();
    let folder = if cfg!(windows) {
        home.path().join("coolify")
    } else {
        home.path().join(".config/coolify")
    };
    fs::create_dir_all(&folder).unwrap();
    let config =
        json!({"instances": [{"name": "fuzz", "fqdn": url, "token": TOKEN, "default": true}]});
    fs::write(folder.join("config.json"), config.to_string()).unwrap();
    home
}

/// Random commands with random flags and values, against random answers.
#[test]
fn random_arguments_and_answers() {
    let mut random = Random::new();
    let commands = commands();
    let (url, exchange) = server();
    let home = home(&url);
    let mut codes = [0; 7];
    for case in 0..runs() * 4 {
        let command = random.pick(&commands);
        let mut args = command.path.clone();
        // Half of the cases are a correct command line, so that they reach
        // the server and its random answer. The other half is random text
        // in every place.
        let correct = random.below(2) == 0;
        let plain = |random: &mut Random, choices: &[String]| {
            if choices.is_empty() {
                "a1".to_owned()
            } else {
                random.pick(choices).clone()
            }
        };
        for choices in &command.positionals {
            if correct {
                args.push(plain(&mut random, choices));
            } else if random.below(8) != 0 {
                args.push(value(&mut random, choices));
            }
        }
        let mut flags: Vec<&Flag> = Vec::new();
        for flag in &command.flags {
            // A correct command line also has --yes, which a delete needs.
            let needed = flag.required || flag.name == "--yes";
            if needed && (correct || random.below(10) != 0) {
                flags.push(flag);
            }
        }
        for _ in 0..random.below(if correct { 2 } else { 5 }) {
            if !command.flags.is_empty() {
                flags.push(random.pick(&command.flags));
            }
        }
        for flag in flags {
            if flag.optional_value {
                let text =
                    ["", "=true", "=false", "=maybe"][random.below(if correct { 3 } else { 4 })];
                args.push(format!("{}{text}", flag.name));
            } else {
                args.push(flag.name.clone());
                if flag.takes_value && correct {
                    args.push(plain(&mut random, &flag.choices));
                } else if flag.takes_value {
                    args.push(value(&mut random, &flag.choices));
                }
            }
        }
        match random.below(6) {
            0 => args.extend(["--format".to_owned(), "json".to_owned()]),
            1 => args.extend(["--format".to_owned(), "pretty".to_owned()]),
            2 => args.push("--yes".to_owned()),
            3 => args.push(value(&mut random, &[])),
            _ => {}
        }
        // Text with a NUL byte can't be an argument on any system.
        args.retain(|arg| !arg.contains('\0'));
        exchange.lock().unwrap().answer = answer(&mut random);
        let stdin = if random.below(3) == 0 {
            value(&mut random, &[])
        } else {
            String::new()
        };
        let Some(out) = run(home.path(), Some(&url), &args, &stdin) else {
            // Only a command that follows a log, or waits until Coolify says that a task ended,
            // may run until it is stopped: the test server gives every check the same answer.
            let endless = args
                .iter()
                .any(|arg| matches!(arg.as_str(), "--follow" | "-f" | "--wait"));
            assert!(endless, "case {case}: coolify {args:?} did not end");
            continue;
        };
        codes[usize::try_from(check_exit(&args, &out)).unwrap()] += 1;
    }
    // How far the cases got: 2 is an argument error, the others reached
    // the config or the server.
    eprintln!("exit codes 0 to 6: {codes:?}");
}

/// Every command that reads gets answers of every shape, in each format.
#[test]
fn random_answers_for_read_commands() {
    let mut random = Random::new();
    let commands: Vec<Cli> = commands()
        .into_iter()
        .filter(|command| {
            let last = command.path.last().unwrap().as_str();
            let reads = [
                "list",
                "get",
                "status",
                "show",
                "keys",
                "zones",
                "executions",
                "images",
                "logs",
                "current",
            ];
            reads.contains(&last) && command.positionals.iter().all(Vec::is_empty)
        })
        .collect();
    assert!(commands.len() > 60, "only {} read commands", commands.len());
    let (url, exchange) = server();
    let home = home(&url);
    for case in 0..runs() * 4 {
        let command = random.pick(&commands);
        let mut args = command.path.clone();
        args.extend(command.positionals.iter().map(|_| "a1".to_owned()));
        if command.path.join(" ") == "service logs" {
            args.extend(["--sub-service-name".to_owned(), "web".to_owned()]);
        }
        match random.below(4) {
            0 => args.extend(["--format".to_owned(), "json".to_owned()]),
            1 => args.extend(["--format".to_owned(), "pretty".to_owned()]),
            2 => args.push("--show-sensitive".to_owned()),
            _ => {}
        }
        let (status, bytes) = answer_with_status(&mut random);
        let before = {
            let mut exchange = exchange.lock().unwrap();
            exchange.answer = bytes;
            exchange.count
        };
        let out = run(home.path(), Some(&url), &args, "")
            .unwrap_or_else(|| panic!("case {case}: coolify {args:?} did not end"));
        let code = check_output(&args, &out);
        // Each status has its exit code, whatever the body is: a script
        // can tell "not found" from "token refused" from "try again".
        let expected = match status {
            Some(401 | 403) => Some(4),
            Some(404) => Some(5),
            Some(400 | 409 | 422 | 429 | 500..=599) => Some(1),
            _ => None,
        };
        // A command that sent no request (an argument error, or a command
        // that only reads the config) has no status to go by.
        let asked = exchange.lock().unwrap().count > before;
        if let Some(expected) = expected.filter(|_| asked) {
            assert_eq!(
                code,
                expected,
                "case {case}: coolify {args:?} with status {status:?}: {}",
                String::from_utf8_lossy(&out.stderr)
            );
        }
        // A list in plain text is a table: every row has the cells of its header.
        if out.status.success() && args.last().is_some_and(|last| last == "list") {
            live::check_table(&String::from_utf8_lossy(&out.stdout));
        }
    }
}

/// Random `.env` files: `env sync` refuses a file or sends pairs with keys
/// that Coolify can take.
#[test]
fn random_env_files() {
    const PIECES: &[&str] = &[
        "KEY",
        "A_B",
        "x",
        "=",
        "=",
        "=",
        "\n",
        "\n",
        "\r\n",
        " ",
        "\t",
        "\"",
        "'",
        "`",
        "#",
        "# note",
        "export ",
        "\\",
        "\\n",
        "\\\"",
        "$VAR",
        "${X:-y}",
        "$(id)",
        "value",
        "two words",
        "ünï",
        "🚀",
        "\u{feff}",
        "\0",
        "=\"multi\nline\"",
        "='single'",
        "K=v",
        "1BAD=x",
        "EMPTY=",
        ":",
        "-",
        ";",
        "&&",
    ];
    let mut random = Random::new();
    let (url, exchange) = server();
    let home = home(&url);
    let args: Vec<String> = ["app", "env", "sync", "a1", "--file", "-"]
        .map(str::to_owned)
        .to_vec();
    exchange.lock().unwrap().answer = http("200 OK", b"[]");
    for case in 0..runs() {
        let file: String = (0..random.below(40))
            .map(|_| {
                if random.below(10) == 0 {
                    random.text(12)
                } else {
                    (*random.pick(PIECES)).to_owned()
                }
            })
            .collect();
        exchange.lock().unwrap().request.clear();
        let out = run(home.path(), Some(&url), &args, &file)
            .unwrap_or_else(|| panic!("case {case}: {file:?} did not end"));
        let code = check_exit(&args, &out);
        let sent = exchange.lock().unwrap().request.clone();
        if code != 0 || sent.is_empty() {
            continue;
        }
        let body: Value = serde_json::from_str(&sent)
            .unwrap_or_else(|e| panic!("{file:?} sent no JSON ({e}): {sent}"));
        let pairs = body["data"]
            .as_array()
            .unwrap_or_else(|| panic!("{file:?} sent no data: {sent}"));
        let mut keys = Vec::new();
        for pair in pairs {
            let key = pair["key"]
                .as_str()
                .unwrap_or_else(|| panic!("{file:?}: a pair without a key: {sent}"));
            assert!(
                pair["value"].is_string(),
                "{file:?}: {key} has no text value: {sent}"
            );
            assert!(
                !key.is_empty()
                    && !key.contains(|c: char| c.is_whitespace() || c == '=' || c.is_control()),
                "{file:?} gave the key {key:?}"
            );
            assert!(!keys.contains(&key), "{file:?} gave the key {key:?} twice");
            keys.push(key);
        }
    }
}

/// Random config files: a command that reads them never crashes and never
/// writes them.
#[test]
fn random_config_files() {
    let mut random = Random::new();
    let good = json!({"instances": [
        {"name": "one", "fqdn": "http://127.0.0.1:1", "token": "1|x", "default": true},
        {"name": "two", "fqdn": "https://two.invalid", "token": "2|y"}]})
    .to_string();
    for case in 0..runs() {
        let dir = home("http://127.0.0.1:1");
        let folder = if cfg!(windows) {
            dir.path().join("coolify")
        } else {
            dir.path().join(".config/coolify")
        };
        let content: Vec<u8> = match random.below(6) {
            0 => (0..random.below(300)).map(|_| u8::try_from(random.below(256)).unwrap()).collect(),
            1 => {
                // The good file with some bytes changed.
                let mut bytes = good.clone().into_bytes();
                for _ in 0..=random.below(4) {
                    let at = random.below(bytes.len());
                    bytes[at] = u8::try_from(random.below(256)).unwrap();
                }
                bytes
            }
            2 => good.as_bytes()[..random.below(good.len())].to_vec(),
            3 => {
                let name = random.text(20);
                let fqdn = random.text(30);
                json!({"instances": [{"name": name, "fqdn": fqdn, "token": random.text(10), "default": random.below(2) == 0}]})
                    .to_string()
                    .into_bytes()
            }
            4 => json!({"instances": (0..random.below(4)).map(|_| json!({"name": STRANGE[random.below(STRANGE.len())]})).collect::<Vec<_>>()})
                .to_string()
                .into_bytes(),
            _ => (*random.pick(&["", "null", "[]", "{}", "{\"instances\":null}", "{\"instances\":{}}", "\u{feff}{}"])).as_bytes().to_vec(),
        };
        let file = folder.join(if random.below(4) == 0 {
            "cli.json"
        } else {
            "config.json"
        });
        fs::write(&file, &content).unwrap();
        for command in [
            "context list",
            "context list --format json",
            "context get",
            "project list",
            "version",
            "style",
        ] {
            let args: Vec<String> = command.split(' ').map(str::to_owned).collect();
            let out = run(dir.path(), None, &args, "")
                .unwrap_or_else(|| panic!("case {case}: {command} did not end"));
            let code = check_exit(&args, &out);
            assert!(
                matches!(code, 0 | 2 | 3 | 6),
                "case {case}: {command} ended with {code} for {content:?}"
            );
        }
        assert_eq!(
            fs::read(&file).unwrap(),
            content,
            "case {case}: a read command changed {}",
            file.display()
        );
    }
}

/// Puts secrets into an answer: under each kind of key that holds one, at
/// every depth, and as the value of a variable.
fn with_secrets(value: &mut Value, random: &mut Random) {
    const KEYS: &[&str] = &[
        "password",
        "postgres_password",
        "mysql_root_password",
        "client_secret",
        "webhook_secret",
        "manual_webhook_secret_github",
        "token",
        "api_token",
        "provider_token",
        "private_key",
        "internal_db_url",
        "external_db_url",
        "discord_webhook_url",
        "smtp_password",
        "passphrase",
        "authorization",
        "apiKey",
        "license_key",
        "pushover_user_key",
    ];
    match value {
        Value::Object(object) => {
            for child in object.values_mut() {
                with_secrets(child, random);
            }
            let secret = match random.below(4) {
                0 => json!({"nested": SECRET, "list": [SECRET]}),
                1 => json!([SECRET, {"deep": SECRET}]),
                _ => json!(SECRET),
            };
            object.insert((*random.pick(KEYS)).to_owned(), secret);
            if random.below(3) == 0 {
                object.insert("key".to_owned(), json!("API_KEY"));
                object.insert("value".to_owned(), json!(SECRET));
                object.insert("real_value".to_owned(), json!(SECRET));
            }
        }
        Value::Array(items) => {
            for item in items.iter_mut() {
                with_secrets(item, random);
            }
            items.push(json!({"uuid": "a1", "name": "a1", "password": SECRET}));
        }
        other => *other = json!({"uuid": "a1", "token": SECRET, "was": other.clone()}),
    }
}

/// An answer can have a secret in any place. Without --show-sensitive, no
/// read command shows it, in any format.
#[test]
fn secrets_never_show_by_default() {
    let mut random = Random::new();
    let commands: Vec<Cli> = commands()
        .into_iter()
        .filter(|command| {
            let last = command.path.last().unwrap().as_str();
            [
                "list",
                "get",
                "status",
                "show",
                "keys",
                "current",
                "executions",
            ]
            .contains(&last)
                && command.positionals.iter().all(Vec::is_empty)
        })
        .collect();
    let (url, exchange) = server();
    let home = home(&url);

    // The test can see a secret at all: with --show-sensitive it shows.
    exchange.lock().unwrap().answer = http(
        "200 OK",
        json!({"uuid": "a1", "token": SECRET})
            .to_string()
            .as_bytes(),
    );
    let args: Vec<String> = "project get a1 --format json --show-sensitive"
        .split(' ')
        .map(str::to_owned)
        .collect();
    let out = run(home.path(), Some(&url), &args, "").unwrap();
    assert!(
        String::from_utf8_lossy(&out.stdout).contains(SECRET),
        "{out:?}"
    );

    for case in 0..runs() * 4 {
        let command = random.pick(&commands);
        let mut args = command.path.clone();
        args.extend(command.positionals.iter().map(|_| "a1".to_owned()));
        match random.below(4) {
            0 => args.extend(["--format".to_owned(), "json".to_owned()]),
            1 => args.extend(["--format".to_owned(), "pretty".to_owned()]),
            2 => args.push("--verbose".to_owned()),
            _ => {}
        }
        let mut value = any(&mut random, 1);
        with_secrets(&mut value, &mut random);
        // The reason of an error is text of Coolify for the user, not data:
        // it shows as it is.
        if let Value::Object(object) = &mut value {
            object.insert("message".to_owned(), json!("Refused."));
            object.remove("errors");
        }
        let status = *random.pick(&[
            "200 OK",
            "200 OK",
            "200 OK",
            "400 Bad Request",
            "422 Unprocessable Entity",
            "500 Odd",
        ]);
        exchange.lock().unwrap().answer = http(status, value.to_string().as_bytes());
        let out = run(home.path(), Some(&url), &args, "")
            .unwrap_or_else(|| panic!("case {case}: coolify {args:?} did not end"));
        check_exit(&args, &out);
        for (name, text) in [("stdout", &out.stdout), ("stderr", &out.stderr)] {
            assert!(
                !String::from_utf8_lossy(text).contains(SECRET),
                "case {case}: coolify {args:?} shows a secret on {name}. The answer: {value}"
            );
        }
    }
}

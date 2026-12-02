//! The CLI at a real terminal: prompts, pickers, keys, and signals.
//!
//! Each test runs the binary at a pseudo terminal, types into it, and reads
//! the screen. The pseudo terminal comes from `tests/terminal/driver.py`
//! (Python has one in its standard library on every Unix; Rust would need
//! unsafe code or one more dependency for it).
#![cfg(unix)]

use serde_json::{Value, json};
use std::{
    fs,
    io::{BufRead, BufReader, Read, Write},
    net::TcpListener,
    path::Path,
    process::{Command, Stdio},
    thread,
    time::Duration,
};
use tempfile::{TempDir, tempdir};

/// A Coolify that answers the requests of these tests. It runs until the
/// test process ends.
fn coolify() -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
            let mut reader = BufReader::new(&stream);
            let mut first = String::new();
            let _ = reader.read_line(&mut first);
            let (mut length, mut token) = (0, String::new());
            loop {
                let mut line = String::new();
                if reader.read_line(&mut line).unwrap_or(0) == 0 || line.trim_end().is_empty() {
                    break;
                }
                if let Some((name, value)) = line.split_once(':') {
                    if name.eq_ignore_ascii_case("content-length") {
                        length = value.trim().parse().unwrap_or(0);
                    } else if name.eq_ignore_ascii_case("authorization") {
                        value.trim().clone_into(&mut token);
                    }
                }
            }
            let mut body = vec![0; length];
            let _ = reader.read_exact(&mut body);
            let path = first.split(' ').nth(1).unwrap_or_default();
            let (status, body) = match path {
                "/api/health" => ("200 OK", "OK".to_owned()),
                _ if token != "Bearer 5|GoodToken" => ("401 Unauthorized", r#"{"message":"Unauthenticated."}"#.to_owned()),
                "/api/v1/version" => ("200 OK", "4.7.10".to_owned()),
                "/api/v1/teams/current" => ("200 OK", r#"{"id":0,"name":"Root Team"}"#.to_owned()),
                // A name that tries to take over the terminal, in three ways.
                "/api/v1/projects" => (
                    "200 OK",
                    json!([
                        {"uuid": "p1", "name": "shop \u{1b}[31mred\u{1b}[2J", "description": "a\u{9b}31mb\u{202e}c"},
                        {"uuid": "p2", "name": "x".repeat(300), "description": null},
                    ])
                    .to_string(),
                ),
                // A log that tries the same.
                _ if path.starts_with("/api/v1/applications/a1/logs") => (
                    "200 OK",
                    json!({"logs": "line one\n\u{1b}[31mred\u{1b}[2J\nline\u{90}three\u{9b}31m\rend\n"})
                        .to_string(),
                ),
                _ => ("404 Not Found", r#"{"message":"Not found."}"#.to_owned()),
            };
            let answer = format!(
                "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            let _ = (&stream).write_all(answer.as_bytes());
        }
    });
    url
}

/// A home folder with the contexts `first` (active) and `second`.
fn home(url: &str) -> TempDir {
    let home = tempdir().unwrap();
    let folder = home.path().join(".config/coolify");
    fs::create_dir_all(&folder).unwrap();
    let config = json!({"instances": [
        {"name": "first", "fqdn": url, "token": "5|GoodToken", "default": true},
        {"name": "second", "fqdn": url, "token": "5|GoodToken"}]});
    fs::write(folder.join("config.json"), config.to_string()).unwrap();
    home
}

fn config(home: &Path) -> Value {
    serde_json::from_slice(&fs::read(home.join(".config/coolify/config.json")).unwrap()).unwrap()
}

/// Runs the CLI at a terminal of `columns` and plays the steps (see the
/// driver). Returns what the driver saw.
fn terminal(home: &Path, args: &[&str], columns: u16, steps: &Value) -> Value {
    play(home, args, columns, steps, false)
}

/// `terminal`. With `detached`, the CLI has no controlling terminal, as
/// under `nohup` or in `docker exec`: no hangup signal tells it that the
/// terminal is gone.
fn play(home: &Path, args: &[&str], columns: u16, steps: &Value, detached: bool) -> Value {
    let mut all = vec![env!("CARGO_BIN_EXE_coolify")];
    all.extend(args);
    let spec = json!({
        "args": all,
        "env": {"HOME": home, "TERM": "xterm-256color", "COOLIFY_STYLE": "minimal", "LANG": "en_US.UTF-8"},
        "columns": columns,
        "steps": steps,
        "detached": detached,
    });
    let driver = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/terminal/driver.py");
    let mut child = Command::new("python3")
        .args(["-I", driver])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .expect("these tests need python3 for the pseudo terminal");
    child
        .stdin
        .take()
        .unwrap()
        .write_all(spec.to_string().as_bytes())
        .unwrap();
    let out = child.wait_with_output().unwrap();
    let result: Value = serde_json::from_slice(&out.stdout).expect("the driver prints JSON");
    assert!(
        result["missing"].is_null(),
        "the screen never showed {}. It showed: {}",
        result["missing"],
        result["text"]
    );
    result
}

/// The terminal is as the shell had it: line mode on, cursor shown.
fn restored(result: &Value) {
    assert_eq!(result["line_mode"], true, "the terminal stayed in raw mode");
    assert_eq!(result["cursor_shown"], true, "the cursor stayed hidden");
}

const URL_QUESTION: &str = "Where does it live?";
const TOKEN_QUESTION: &str = "Paste an API token";
const NAME_QUESTION: &str = "What should we call it?";

#[test]
fn the_wizard_connects_an_instance() {
    let url = coolify();
    let home = tempdir().unwrap();
    let result = terminal(
        home.path(),
        &["context", "add"],
        80,
        &json!([
            {"expect": URL_QUESTION},
            {"send": format!("{url}\r")},
            {"expect": TOKEN_QUESTION},
            {"send": "5|GoodToken\r"},
            {"expect": NAME_QUESTION},
            {"send": "\r"},
            {"expect": "You're all set"},
        ]),
    );
    assert_eq!(result["exit"], 0, "{}", result["text"]);
    restored(&result);
    let text = result["text"].as_str().unwrap();
    assert!(text.contains("Found Coolify 4.7.10"), "{text}");
    assert!(text.contains("Root Team"), "{text}");
    // The token never shows: each character is a dot.
    assert!(
        !result["raw"].as_str().unwrap().contains("GoodToken"),
        "the token is on the screen"
    );
    let saved = config(home.path());
    assert_eq!(saved["instances"][0]["token"], "5|GoodToken");
    assert_eq!(saved["instances"][0]["fqdn"], url.as_str());
    assert_eq!(saved["instances"][0]["default"], true);
}

/// A wrong address and a wrong token show the problem and ask again. The
/// line keys of a shell work in the answers.
#[test]
fn the_wizard_shows_a_problem_and_takes_a_new_answer() {
    let url = coolify();
    let home = tempdir().unwrap();
    let result = terminal(
        home.path(),
        &["context", "add"],
        80,
        &json!([
            {"expect": URL_QUESTION},
            {"send": "http://127.0.0.1:1\r"},
            {"expect": "not answering"},
            // Ctrl+U clears the line.
            {"send": format!("\u{15}{url}\r")},
            {"expect": TOKEN_QUESTION},
            {"send": "5|WrongToken\r"},
            {"expect": "didn't work"},
            {"send": "\u{15}5|GoodToken\r"},
            {"expect": NAME_QUESTION},
            // "zzzprod": Ctrl+A to the start, Ctrl+D three times, Ctrl+E to
            // the end, "-euXY", two times Backspace: "prod-eu".
            {"send": "zzzprod\u{1}\u{4}\u{4}\u{4}\u{5}-euXY\u{7f}\u{7f}\r"},
            {"expect": "You're all set"},
        ]),
    );
    assert_eq!(result["exit"], 0, "{}", result["text"]);
    restored(&result);
    assert_eq!(config(home.path())["instances"][0]["name"], "prod-eu");
}

/// More keys: Ctrl+W deletes a word, Ctrl+K the rest of the line, and a
/// paste of more than one line gives its first line.
#[test]
fn editing_keys_and_a_paste() {
    let url = coolify();
    let home = tempdir().unwrap();
    let result = terminal(
        home.path(),
        &["context", "add", "--url", &url, "--token", "5|GoodToken"],
        80,
        &json!([
            {"expect": NAME_QUESTION},
            // "one two", Ctrl+W: "one ". Ctrl+A, Ctrl+K: "". Then a paste
            // of two lines, in the brackets that a terminal puts around one.
            {"send": "one two\u{17}\u{1}\u{b}\u{1b}[200~pasted-name\nsecond-line\u{1b}[201~\r"},
            {"expect": "You're all set"},
        ]),
    );
    assert_eq!(result["exit"], 0, "{}", result["text"]);
    assert_eq!(config(home.path())["instances"][0]["name"], "pasted-name");
}

/// `--token -` at a terminal asks for the token, hidden, and uses it for
/// this command only: the saved token, which Coolify refuses here, stays.
#[test]
fn the_token_flag_asks_hidden_at_a_terminal() {
    let url = coolify();
    let home = home(&url);
    let mut doc = config(home.path());
    doc["instances"][0]["token"] = "5|OldToken".into();
    fs::write(
        home.path().join(".config/coolify/config.json"),
        doc.to_string(),
    )
    .unwrap();
    let result = terminal(
        home.path(),
        &["project", "list", "--token", "-"],
        100,
        &json!([
            {"expect": "Paste the API token"},
            {"send": "5|GoodToken\r"},
            {"wait": 0.5},
        ]),
    );
    assert_eq!(result["exit"], 0, "{}", result["text"]);
    restored(&result);
    let raw = result["raw"].as_str().unwrap();
    assert!(raw.contains("shop"), "{raw:?}");
    assert!(!raw.contains("GoodToken"), "the token showed: {raw:?}");
    assert_eq!(config(home.path())["instances"][0]["token"], "5|OldToken");
}

#[test]
fn ctrl_c_and_esc_cancel_and_restore_the_terminal() {
    let url = coolify();
    for key in ["\u{3}", "\u{1b}"] {
        let home = tempdir().unwrap();
        let result = terminal(
            home.path(),
            &["context", "add"],
            80,
            &json!([{"expect": URL_QUESTION}, {"send": format!("{url}\r")}, {"expect": TOKEN_QUESTION}, {"send": key}]),
        );
        assert_eq!(result["exit"], 130, "{key:?}: {}", result["text"]);
        restored(&result);
        assert!(
            !home.path().join(".config/coolify/config.json").exists(),
            "{key:?}: something was saved"
        );
    }
}

/// Ctrl+Z stops the CLI as in any program: the terminal is normal while it
/// is stopped, and the prompt comes back with what was typed.
#[test]
fn ctrl_z_stops_and_comes_back() {
    let home = tempdir().unwrap();
    let result = terminal(
        home.path(),
        &["context", "add"],
        80,
        &json!([
            {"expect": URL_QUESTION},
            {"send": "abc"},
            {"expect": "abc"},
            {"send": "\u{1a}"},
            {"wait": 1.5},
            {"record": "stopped"},
            {"signal": "CONT"},
            {"expect": "abc", "new": true},
            {"wait": 1.0},
            {"record": "back"},
            {"send": "\u{3}"},
        ]),
    );
    assert_eq!(
        result["records"]["stopped"],
        json!({"stopped": true, "line_mode": true, "cursor_shown": true})
    );
    assert_eq!(result["records"]["back"]["stopped"], false);
    assert_eq!(
        result["records"]["back"]["line_mode"], false,
        "the prompt needs raw mode again"
    );
    assert_eq!(result["exit"], 130);
    restored(&result);
}

/// A signal that ends the CLI at a prompt puts the terminal back first,
/// and the shell sees the signal as the cause.
#[test]
fn a_kill_signal_at_a_prompt_restores_the_terminal() {
    for (name, number) in [("TERM", 15), ("HUP", 1), ("INT", 2), ("QUIT", 3)] {
        let home = tempdir().unwrap();
        let result = terminal(
            home.path(),
            &["context", "add"],
            80,
            &json!([{"expect": URL_QUESTION}, {"send": "abc"}, {"wait": 0.2}, {"signal": name}]),
        );
        assert_eq!(result["signal"], number, "{name}: {}", result["text"]);
        restored(&result);
    }
}

/// `context use` without a name shows a list. The arrow keys and the first
/// letter of a name move in it.
#[test]
fn a_picker_takes_arrows_letters_and_cancel() {
    let url = coolify();
    for (keys, active) in [
        ("\u{1b}[B\r", "second"),
        ("s\r", "second"),
        ("sf\r", "first"),
        ("\r", "first"),
    ] {
        let home = home(&url);
        let result = terminal(
            home.path(),
            &["context", "use"],
            80,
            &json!([{"expect": "second"}, {"send": keys}, {"wait": 0.5}]),
        );
        assert_eq!(result["exit"], 0, "{keys:?}: {}", result["text"]);
        restored(&result);
        let saved = config(home.path());
        let now: Vec<&str> = saved["instances"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|instance| instance["default"] == true)
            .filter_map(|instance| instance["name"].as_str())
            .collect();
        assert_eq!(now, [active], "{keys:?}");
    }
    let home = home(&url);
    let result = terminal(
        home.path(),
        &["context", "use"],
        80,
        &json!([{"expect": "second"}, {"send": "\u{1b}[B\u{1b}"}]),
    );
    assert_eq!(result["exit"], 130);
    restored(&result);
    assert_eq!(
        config(home.path())["instances"][0]["default"],
        true,
        "a cancel changed the config"
    );
}

/// A delete asks first at a terminal. Only a clear yes deletes.
#[test]
fn a_delete_asks_first() {
    let url = coolify();
    for (keys, left) in [("\r", 2), ("n\r", 2), ("\u{3}", 2), ("y\r", 1)] {
        let home = home(&url);
        let result = terminal(
            home.path(),
            &["context", "delete", "second"],
            80,
            &json!([{"expect": "second"}, {"wait": 0.3}, {"send": keys}, {"wait": 0.5}]),
        );
        restored(&result);
        let count = config(home.path())["instances"].as_array().unwrap().len();
        assert_eq!(count, left, "{keys:?}: {}", result["text"]);
    }
}

/// Text from a server can't steer the terminal: not in a table, and not
/// in JSON, which a terminal shows too.
#[test]
fn server_text_cannot_steer_the_terminal() {
    let url = coolify();
    let home = home(&url);
    for format in ["table", "json", "pretty"] {
        let result = terminal(
            home.path(),
            &["project", "list", "--format", format],
            100,
            &json!([{"wait": 0.3}]),
        );
        assert_eq!(result["exit"], 0, "{format}: {}", result["text"]);
        restored(&result);
        let raw = result["raw"].as_str().unwrap();
        assert!(raw.contains("shop"), "{format}: {raw:?}");
        for (what, bytes) in [
            ("a color escape", "\u{1b}[31mred"),
            ("a clear-screen escape", "\u{1b}[2J"),
            ("an 8-bit escape", "\u{9b}"),
            ("a right-to-left override", "\u{202e}"),
        ] {
            assert!(
                !raw.contains(bytes),
                "{format}: {what} from the server reached the terminal: {raw:?}"
            );
        }
    }
}

/// A log line can't steer the terminal either: its escape sequences and
/// its other control characters are not printed.
#[test]
fn log_text_cannot_steer_the_terminal() {
    let url = coolify();
    let home = home(&url);
    let result = terminal(
        home.path(),
        &["app", "logs", "a1"],
        100,
        &json!([{"wait": 0.3}]),
    );
    assert_eq!(result["exit"], 0, "{}", result["text"]);
    restored(&result);
    let raw = result["raw"].as_str().unwrap();
    for text in ["line one", "red", "three", "end"] {
        assert!(raw.contains(text), "{text} is not there: {raw:?}");
    }
    for (what, bytes) in [
        ("a color escape", "\u{1b}[31mred"),
        ("the rest of a color escape", "[31mred"),
        ("a clear-screen escape", "\u{1b}[2J"),
        ("a device control string", "\u{90}"),
        ("an 8-bit escape", "\u{9b}"),
        ("a carriage return in a line", "31m\rend"),
    ] {
        assert!(
            !raw.contains(bytes),
            "{what} from the log reached the terminal: {raw:?}"
        );
    }
}

/// A table at a terminal is as wide as the terminal, however long a value is.
#[test]
fn a_table_fits_the_terminal() {
    let url = coolify();
    let home = home(&url);
    for columns in [40, 80, 120] {
        let result = terminal(
            home.path(),
            &["project", "list"],
            columns,
            &json!([{"wait": 0.3}]),
        );
        assert_eq!(result["exit"], 0, "{}", result["text"]);
        let text = result["text"].as_str().unwrap();
        assert!(text.contains("p2"), "{text}");
        // The rows of the table (the status line above it is drawn again
        // and again in one place, which is no long line).
        let rows: Vec<&str> = text
            .split(['\r', '\n'])
            .filter(|line| line.contains("p1") || line.contains("p2"))
            .collect();
        assert_eq!(rows.len(), 2, "{text}");
        for row in rows {
            let width = row.chars().count();
            assert!(
                width <= usize::from(columns),
                "a row of {width} at {columns} columns: {row:?}"
            );
        }
        // The long name is cut with a mark, not wrapped.
        assert!(text.contains('…'), "{text}");
    }
}

/// A kill signal ends the CLI also while the terminal does not take its
/// output (paused with Ctrl+S, for example).
#[test]
fn a_signal_ends_the_cli_while_its_output_waits() {
    let home = tempdir().unwrap();
    let folder = home.path().join(".config/coolify");
    fs::create_dir_all(&folder).unwrap();
    let instances: Vec<Value> = (0..20_000)
        .map(|n| json!({"name": format!("context-{n}"), "fqdn": "https://coolify.example.com", "token": "1|x"}))
        .collect();
    fs::write(
        folder.join("config.json"),
        json!({"instances": instances}).to_string(),
    )
    .unwrap();
    let result = terminal(
        home.path(),
        &["context", "list"],
        80,
        // Nobody reads for some seconds, so the output backs up and the
        // CLI waits in a write.
        &json!([{"idle": 4}, {"record": "waiting"}, {"signal": "TERM"}, {"idle": 1}]),
    );
    assert_eq!(result["records"]["waiting"]["stopped"], false);
    assert_eq!(result["signal"], 15, "the signal did not end it");
    let shown = result["text"].as_str().unwrap().matches("context-").count();
    assert!(
        shown < 20_000,
        "the whole list was printed before the signal took effect"
    );
}

/// The terminal goes away and no hangup signal comes. The CLI must end by
/// itself, and not wait for a key at full CPU load.
#[test]
fn the_cli_ends_when_the_terminal_goes_away() {
    let url = coolify();
    for (args, first) in [
        (&["context", "add"][..], URL_QUESTION),
        (&["context", "use"][..], "second"),
    ] {
        let home = home(&url);
        let result = play(
            home.path(),
            args,
            80,
            &json!([{"expect": first}, {"send": "ab"}, {"wait": 0.3}, {"hangup": true, "for": 3}]),
            true,
        );
        assert_eq!(result["ended"], true, "{args:?} runs on without a terminal");
        // The exit code of a hangup.
        assert_eq!(result["exit"], 129, "{args:?}");
        let cpu = result["cpu_after_hangup"].as_f64().unwrap();
        assert!(
            cpu < 1.0,
            "{args:?} used {cpu} CPU seconds after the terminal was gone"
        );
    }
}

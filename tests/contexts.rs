mod common;

use common::Fixture;
use serde_json::Value;
use std::fs;

#[test]
fn context_round_trip() {
    let f = Fixture::new("https://two.invalid");
    let mut expected = f.read();
    for args in [
        vec!["context", "list"],
        vec!["context", "list", "--format", "json"],
        vec!["context", "get", "second", "--format", "json"],
        vec!["context", "use", "second", "--format", "json"],
    ] {
        let out = f.run(&args);
        assert!(out.status.success(), "{:?}", out.stderr);
        assert_eq!(String::from_utf8_lossy(&out.stderr), "");
        let stdout = String::from_utf8(out.stdout).unwrap();
        assert!(
            !stdout.contains("secret") && !stdout.contains("extra") && !stdout.contains("token")
        );
        if args.contains(&"json") {
            let rows: Vec<Value> = serde_json::from_str(&stdout).unwrap();
            assert_eq!(rows.last().unwrap()["name"], "second");
        }
    }
    // Like the Go CLI, a write omits `"default": false`.
    expected["instances"][0]
        .as_object_mut()
        .unwrap()
        .remove("default");
    expected["instances"][1]["default"] = true.into();
    assert_eq!(f.read(), expected);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            fs::metadata(&f.path).unwrap().permissions().mode() & 0o077,
            0
        );
    }
    let bytes = fs::read(&f.path).unwrap();
    assert!(f.run(&["context", "use", "second"]).status.success());
    assert!(!f.run(&["context", "use", "missing"]).status.success());
    assert_eq!(fs::read(&f.path).unwrap(), bytes);
}

#[test]
fn invalid_configs_are_unchanged() {
    let f = Fixture::new("https://two.invalid");
    let mut duplicate = f.read();
    duplicate["instances"][1]["name"] = "first".into();
    for data in [duplicate.to_string(), "{first-secret".into()] {
        fs::write(&f.path, &data).unwrap();
        let out = f.run(&["context", "use", "first"]);
        assert_eq!(out.status.code(), Some(3));
        assert_eq!(String::from_utf8_lossy(&out.stdout), "");
        assert!(!String::from_utf8(out.stderr).unwrap().contains("secret"));
        assert_eq!(fs::read_to_string(&f.path).unwrap(), data);
    }
}

#[test]
fn ambiguous_or_missing_default_is_a_config_error() {
    let f = Fixture::new("https://two.invalid");
    let mut doc = f.read();
    doc["instances"][1]["default"] = true.into();
    f.write(&doc);
    let out = f.run(&["project", "list", "--format", "json"]);
    assert_eq!(out.status.code(), Some(3));
    assert!(common::json_error(&out).1.contains("More than one context"));
    doc["instances"][0]["default"] = false.into();
    doc["instances"][1]["default"] = false.into();
    f.write(&doc);
    let out = f.run(&["project", "list", "--format", "json"]);
    assert_eq!(out.status.code(), Some(3));
    assert!(common::json_error(&out).1.contains("No context is active"));
}

#[test]
fn missing_config_names_the_path() {
    let f = Fixture::new("https://two.invalid");
    std::fs::remove_file(&f.path).unwrap();
    let out = f.run(&["context", "list", "--format", "json"]);
    assert_eq!(out.status.code(), Some(3));
    assert!(common::json_error(&out).1.contains("config.json"));
}

#[test]
fn config_errors_do_not_quote_values() {
    let f = Fixture::new("https://two.invalid");
    let mut doc = f.read();
    doc["instances"][1]["default"] = "second-secret".into();
    f.write(&doc);
    let out = f.run(&["context", "list", "--format", "json"]);
    assert_eq!(out.status.code(), Some(3));
    let message = common::json_error(&out).1;
    assert!(message.contains("line 1"), "{message}");
    assert!(!message.contains("secret"), "{message}");
}

#[cfg(unix)]
#[test]
fn switching_keeps_a_linked_config() {
    let f = Fixture::new("https://two.invalid");
    let target = f.home.path().join("dotfiles-config.json");
    fs::rename(&f.path, &target).unwrap();
    std::os::unix::fs::symlink(&target, &f.path).unwrap();
    assert!(f.run(&["context", "use", "second"]).status.success());
    assert!(fs::symlink_metadata(&f.path).unwrap().is_symlink());
    let doc: Value = serde_json::from_slice(&fs::read(&target).unwrap()).unwrap();
    assert_eq!(doc["instances"][1]["default"], true);
}

/// A pipe in place of the config file is refused. Reading it would wait
/// for a writer without end, so the test stops the command after 10 s.
#[cfg(unix)]
#[test]
fn a_pipe_as_config_is_refused() {
    use std::{
        process::{Command, Stdio},
        time::{Duration, Instant},
    };
    let f = Fixture::new("https://two.invalid");
    fs::remove_file(&f.path).unwrap();
    assert!(
        Command::new("mkfifo")
            .arg(&f.path)
            .status()
            .unwrap()
            .success()
    );
    let mut child = Command::new(env!("CARGO_BIN_EXE_coolify"))
        .args(["context", "list"])
        .env("HOME", f.home.path())
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let start = Instant::now();
    while child.try_wait().unwrap().is_none() {
        if start.elapsed() > Duration::from_secs(10) {
            child.kill().unwrap();
            panic!("the command waits on the pipe");
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    let out = child.wait_with_output().unwrap();
    assert_eq!(out.status.code(), Some(3));
    let message = String::from_utf8_lossy(&out.stderr);
    assert!(
        message.contains("config.json isn't a regular file."),
        "{message}"
    );
}

/// `--format pretty` prints the same JSON as `--format json`, indented.
#[test]
fn pretty_is_indented_json() {
    let f = Fixture::new("https://two.invalid");
    let json = f.run(&["context", "list", "--format", "json"]);
    let pretty = f.run(&["context", "list", "--format", "pretty"]);
    assert!(pretty.status.success());
    let text = String::from_utf8(pretty.stdout).unwrap();
    assert!(text.starts_with("[\n  {\n    \""), "{text}");
    assert!(text.ends_with("]\n"), "{text}");
    let parsed: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(
        parsed,
        serde_json::from_slice::<Value>(&json.stdout).unwrap()
    );
    // Errors stay one JSON line on stderr.
    let out = f.run(&["context", "get", "missing", "--format", "pretty"]);
    assert_eq!(String::from_utf8_lossy(&out.stderr).lines().count(), 1);
}

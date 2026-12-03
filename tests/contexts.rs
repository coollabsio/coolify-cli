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

/// Many CLI processes change the config at the same time. The file is
/// always whole JSON, keeps every context and every field that the CLI
/// does not know, and has one active context at the end.
#[test]
fn writers_at_the_same_time_keep_the_config_whole() {
    let f = Fixture::new("https://two.invalid");
    let home = f.home.path().to_owned();
    let writers: Vec<_> = (0..16)
        .map(|n| {
            let home = home.clone();
            std::thread::spawn(move || {
                let args: Vec<String> = match n % 4 {
                    0 => vec!["context".into(), "use".into(), "first".into()],
                    1 => vec!["context".into(), "use".into(), "second".into()],
                    2 => vec![
                        "context".into(),
                        "update".into(),
                        "first".into(),
                        "--name".into(),
                        "first".into(),
                    ],
                    _ => vec!["style".into(), "minimal".into()],
                };
                std::process::Command::new(env!("CARGO_BIN_EXE_coolify"))
                    .args(&args)
                    .env("HOME", &home)
                    .env("APPDATA", &home)
                    .env_remove("COOLIFY_URL")
                    .env_remove("COOLIFY_TOKEN")
                    .output()
                    .unwrap()
            })
        })
        .collect();
    // A reader in the middle of the writes never sees half a file.
    for _ in 0..10 {
        let out = f.run(&["context", "list", "--format", "json"]);
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
    }
    for writer in writers {
        let out = writer.join().unwrap();
        // Each writer waits for its turn and then works.
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
    }
    let doc = f.read();
    let instances = doc["instances"].as_array().unwrap();
    assert_eq!(instances.len(), 2, "{doc}");
    assert_eq!(
        instances.iter().filter(|i| i["default"] == true).count(),
        1,
        "{doc}"
    );
    assert_eq!(instances[0]["token"], "first-secret");
    assert_eq!(instances[1]["token"], "second-secret");
    assert_eq!(
        doc["future"],
        serde_json::json!([1, 2]),
        "an unknown field is gone"
    );
    assert_eq!(instances[1]["extra"]["enabled"], true);
    let prefs: Value =
        serde_json::from_slice(&fs::read(f.path.with_file_name("cli.json")).unwrap()).unwrap();
    assert_eq!(prefs["style"], "minimal");
    // No temporary file or lock is left for the next command to trip on.
    let left: Vec<String> = fs::read_dir(f.path.parent().unwrap())
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|name| name.contains(".tmp"))
        .collect();
    assert!(left.is_empty(), "{left:?}");
}

#[test]
fn current_reports_the_effective_target_offline() {
    let f = Fixture::new("https://two.invalid");
    let env = [
        ("COOLIFY_URL", "env.invalid"),
        ("COOLIFY_TOKEN", "test-secret"),
    ];
    let args = ["context", "current", "--format", "json", "--show-sensitive"];
    for (out, source, url) in [
        (f.run(&args), "default", "https://one.invalid"),
        (
            f.run_with_env(&args, &env),
            "environment",
            "https://env.invalid",
        ),
        (
            f.run_with_env(&[args.as_slice(), &["--context", "second"]].concat(), &env),
            "explicit",
            "https://two.invalid",
        ),
    ] {
        assert!(out.status.success());
        assert_eq!(out.stderr.as_slice(), b"");
        let target: Value = serde_json::from_slice(&out.stdout).unwrap();
        assert_eq!(target["source"], source);
        assert_eq!(target["fqdn"], url);
        assert_eq!(target.as_object().unwrap().len(), 3);
        assert!(target["name"].is_string());
    }
}

/// A `.coolify.json` in a folder or above it chooses the context
/// (coollabsio/coolify-cli#58), after `--context` and `COOLIFY_URL`.
#[test]
fn a_folder_file_chooses_the_context() {
    let f = Fixture::new("https://two.invalid");
    let repo = tempfile::tempdir().unwrap();
    let nested = repo.path().join("web/src");
    fs::create_dir_all(&nested).unwrap();
    fs::write(repo.path().join(".coolify.json"), r#"{"context":"second"}"#).unwrap();
    let current = |dir: &std::path::Path, extra: &[&str]| {
        let args = [&["context", "current", "--format", "json"][..], extra].concat();
        let out = f.run_in(dir, &args);
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        serde_json::from_slice::<Value>(&out.stdout).unwrap()
    };
    // From a folder under it, with the path of the file.
    let target = current(&nested, &[]);
    assert_eq!(target["name"], "second");
    assert_eq!(target["source"], "folder");
    // The end of the path: the start can differ (/private/var on macOS).
    let folder = repo.path().file_name().unwrap().to_str().unwrap();
    let end = format!("{folder}{}.coolify.json", std::path::MAIN_SEPARATOR);
    let file = target["file"].as_str().unwrap();
    assert!(file.ends_with(&end), "{file}");
    // --context comes first.
    assert_eq!(
        current(&nested, &["--context", "first"])["source"],
        "explicit"
    );
    // The nearest file wins, also without a context: then the active one.
    fs::write(nested.join(".coolify.json"), r#"{"application_uuid":"a1"}"#).unwrap();
    assert_eq!(current(&nested, &[])["source"], "default");
    fs::remove_file(nested.join(".coolify.json")).unwrap();

    // COOLIFY_URL and COOLIFY_TOKEN come before the file, as in CI.
    let out = std::process::Command::new(env!("CARGO_BIN_EXE_coolify"))
        .args(["context", "current", "--format", "json"])
        .current_dir(&nested)
        .env("HOME", f.home.path())
        .env("APPDATA", f.home.path())
        .env("COOLIFY_URL", "env.invalid")
        .env("COOLIFY_TOKEN", "test-secret")
        .output()
        .unwrap();
    let target: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(target["source"], "environment");

    // A context that isn't there, and a file that isn't JSON, are errors:
    // never another Coolify.
    for (text, says) in [
        (r#"{"context":"gone"}"#, "names the context gone"),
        ("{context", "Couldn't read"),
        (r#"{"context":7}"#, "Couldn't read"),
    ] {
        fs::write(repo.path().join(".coolify.json"), text).unwrap();
        let out = f.run_in(&nested, &["project", "list"]);
        assert_eq!(out.status.code(), Some(3), "{text}");
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(stderr.contains(says), "{text}: {stderr}");
    }
}

#[test]
fn machine_usage_errors_and_login_help() {
    let f = Fixture::new("https://two.invalid");
    for args in [
        vec!["--format", "json", "projet", "list"],
        vec!["projet", "list", "--format=pretty"],
        vec!["context", "add", "--format", "json"],
    ] {
        let out = f.run(&args);
        assert_eq!(out.status.code(), Some(2));
        assert_eq!(out.stdout.as_slice(), b"");
        let error: Value = serde_json::from_slice(&out.stderr).unwrap();
        assert_eq!(error["error"]["kind"], "usage");
        assert!(error["error"]["message"].is_string());
    }
    let out = f.run(&["login", "--help"]);
    assert!(out.status.success());
    assert!(
        String::from_utf8(out.stdout)
            .unwrap()
            .contains("/security/api-tokens")
    );
}

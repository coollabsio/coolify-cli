mod common;

use std::process::Output;

/// Runs the CLI with a scratch home folder and without the developer's
/// `COOLIFY_*` variables.
fn run(args: &[&str]) -> Output {
    common::Fixture::new("http://127.0.0.1:1").run(args)
}

fn stdout(output: &Output) -> &str {
    std::str::from_utf8(&output.stdout).unwrap()
}

#[test]
fn version_output() {
    let version = env!("CARGO_PKG_VERSION");
    let output = run(&["version"]);
    assert!(output.status.success());
    assert_eq!(stdout(&output), format!("{version}\n"));
    assert_eq!(String::from_utf8_lossy(&output.stderr), "");
    for args in [["--version"], ["-V"]] {
        let output = run(&args);
        assert!(output.status.success());
        assert_eq!(stdout(&output), format!("coolify {version}\n"));
    }
    for args in [
        &["version", "--format", "json"][..],
        &["version", "--format=json"],
        &["--format", "json", "version"],
    ] {
        let output = run(args);
        assert!(output.status.success());
        assert_eq!(stdout(&output), format!("{{\"version\":\"{version}\"}}\n"));
        assert_eq!(String::from_utf8_lossy(&output.stderr), "");
    }
}

#[test]
fn help_and_usage_errors() {
    for args in [
        &[][..],
        &["help"],
        &["--help"],
        &["-h"],
        &["version", "--help"],
        &["help", "version"],
        &["help", "context", "use"],
        &["project", "list", "--help"],
    ] {
        let output = run(args);
        assert!(output.status.success(), "{args:?}");
        assert!(stdout(&output).contains("Usage: coolify"), "{args:?}");
        assert_eq!(String::from_utf8_lossy(&output.stderr), "");
    }
    for args in [
        &["unknown"][..],
        &["version", "extra"],
        &["version", "--format", "bad"],
        &["context", "list", "--context", "x"],
        &["context", "get"],
    ] {
        let output = run(args);
        assert_eq!(output.status.code(), Some(2), "{args:?}");
        assert_eq!(String::from_utf8_lossy(&output.stdout), "");
        assert!(output.stderr.starts_with(b"error:"));
    }
}

/// A mistyped flag gets the nearest flag of its command, never a tip to
/// pass it as a value after `--`.
#[test]
fn flag_typos_get_the_nearest_flag() {
    for (args, tip) in [
        (&["app", "delete", "x", "--yse"][..], Some("'--yes'")),
        (&["app", "logs", "x", "--lnies", "5"], Some("'--lines'")),
        (&["--contxt", "a", "project", "list"], Some("'--context'")),
        (&["app", "delete", "x", "--zzzz"], None),
    ] {
        let output = run(args);
        let said = String::from_utf8_lossy(&output.stderr);
        assert_eq!(output.status.code(), Some(2), "{args:?}: {said}");
        assert!(!said.contains("as a value"), "{args:?}: {said}");
        match tip {
            Some(tip) => assert!(
                said.contains(&format!("similar argument exists: {tip}")),
                "{said}"
            ),
            None => assert!(!said.contains("tip:"), "{said}"),
        }
    }
    // A subcommand with the same meaning, not only the same spelling.
    for (args, tip) in [
        (&["context", "remove", "devbox"][..], Some("'delete'")),
        (&["app", "ls"], Some("'list'")),
        (&["project", "show", "x"], Some("'get'")),
        (&["context", "zzzz"], None),
    ] {
        let output = run(args);
        let said = String::from_utf8_lossy(&output.stderr);
        assert_eq!(output.status.code(), Some(2), "{args:?}: {said}");
        match tip {
            Some(tip) => assert!(
                said.contains(&format!("similar subcommand exists: {tip}")),
                "{said}"
            ),
            None => assert!(!said.contains("tip:"), "{said}"),
        }
    }
    // The image flags of `app create dockerimage` and `app update` work on both.
    for args in [
        &["app", "update", "x", "--docker-registry-image-tag", "1"][..],
        &[
            "app",
            "update",
            "x",
            "--docker-registry-image-name",
            "nginx",
        ],
        &[
            "app",
            "create",
            "dockerimage",
            "--docker-image",
            "nginx",
            "--docker-tag",
            "1",
            "--help",
        ],
    ] {
        let said = String::from_utf8_lossy(&run(args).stderr).into_owned();
        assert!(!said.contains("unexpected argument"), "{args:?}: {said}");
    }
}

#[test]
fn shell_completion() {
    for shell in ["bash", "zsh", "fish", "powershell", "elvish"] {
        let output = run(&["completion", shell]);
        assert!(output.status.success(), "{shell}");
        assert!(stdout(&output).contains("coolify"));
    }
}

/// clap repeats a wrong value in its error. Control characters in it are
/// shown escaped, so an argument can't steer the terminal.
#[test]
fn argument_errors_escape_control_characters() {
    let out = run(&["project", "get", "a\u{9b}31mred\u{1b}[0m\u{202e}x"]);
    assert_eq!(out.status.code(), Some(2));
    let stderr = String::from_utf8(out.stderr).unwrap();
    // clap drops the escape sequence itself; the rest shows escaped.
    assert!(stderr.contains("a\\u{9b}31mred\\u{202e}x"), "{stderr}");
    assert!(
        !stderr.contains(|c: char| c.is_control() && c != '\n'),
        "{stderr:?}"
    );
    // A normal error is not changed.
    let out = run(&["project", "get"]);
    assert_eq!(out.status.code(), Some(2));
    // The program name in the usage line is coolify.exe on Windows.
    let stderr = String::from_utf8(out.stderr).unwrap();
    assert!(
        stderr.contains("Usage: coolify") && stderr.contains("project get"),
        "{stderr}"
    );
}

/// A stderr without a reader (`coolify … 2>&1 | true`) is not a panic: each
/// error ends with its own exit code, not 101.
#[test]
fn a_closed_stderr_keeps_the_exit_code() {
    let fixture = common::Fixture::new("http://127.0.0.1:1");
    for (args, code) in [
        (&["--format", "json", "projet", "list"][..], 2),
        (&["projet", "list"], 2),
        (
            &["project", "list", "--context", "nope", "--format", "json"],
            3,
        ),
        (&["project", "list", "--context", "nope"], 3),
    ] {
        let (reader, writer) = std::io::pipe().unwrap();
        drop(reader);
        let status = std::process::Command::new(env!("CARGO_BIN_EXE_coolify"))
            .args(args)
            .env("HOME", fixture.home.path())
            .env("APPDATA", fixture.home.path())
            .env_remove("COOLIFY_URL")
            .env_remove("COOLIFY_TOKEN")
            .stdout(std::process::Stdio::null())
            .stderr(writer)
            .status()
            .unwrap();
        assert_eq!(status.code(), Some(code), "{args:?}");
    }
}

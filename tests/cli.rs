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

#[test]
fn shell_completion() {
    for shell in ["bash", "zsh", "fish", "powershell", "elvish"] {
        let output = run(&["completion", shell]);
        assert!(output.status.success(), "{shell}");
        assert!(stdout(&output).contains("coolify"));
    }
}

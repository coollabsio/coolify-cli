use std::process::{Command, Output};

fn run(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_coolify"))
        .args(args)
        .output()
        .unwrap()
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
    assert!(output.stderr.is_empty());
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
        assert!(output.stderr.is_empty());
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
        assert!(output.stderr.is_empty());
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
        assert!(output.stdout.is_empty());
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

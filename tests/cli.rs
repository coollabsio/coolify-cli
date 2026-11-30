use std::process::{Command, Output};

fn run(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_coolify"))
        .args(args)
        .output()
        .unwrap()
}

#[test]
fn version_output() {
    let version = env!("CARGO_PKG_VERSION");
    for args in [["version"], ["--version"], ["-V"]] {
        let output = run(&args);
        assert!(output.status.success());
        assert_eq!(output.stdout, format!("{version}\n").as_bytes());
        assert!(output.stderr.is_empty());
    }
    let output = run(&["version", "--format", "json"]);
    assert!(output.status.success());
    assert_eq!(
        output.stdout,
        format!("{{\"version\":\"{version}\"}}\n").as_bytes()
    );
    assert!(output.stderr.is_empty());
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
    ] {
        let output = run(args);
        assert!(output.status.success());
        assert!(output.stdout.starts_with(b"Usage: coolify"));
        assert!(output.stderr.is_empty());
    }
    for args in [
        &["unknown"][..],
        &["version", "extra"],
        &["version", "--format", "bad"],
    ] {
        let output = run(args);
        assert_eq!(output.status.code(), Some(2));
        assert!(output.stdout.is_empty());
        assert!(output.stderr.starts_with(b"error:"));
    }
}

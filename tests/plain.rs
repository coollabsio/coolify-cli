//! Snapshots of plain output: what scripts and agents see when stdout is
//! not a terminal. No mascot, no escape codes, stable columns.

mod common;

use common::{Fixture, response, serve};

fn text(bytes: &[u8]) -> String {
    String::from_utf8(bytes.to_vec()).unwrap()
}

#[test]
fn context_list_and_get() {
    let f = Fixture::new("https://two.invalid");
    let out = f.run(&["context", "list"]);
    assert_eq!(
        text(&out.stdout),
        "NAME\tURL\tDEFAULT\nfirst\thttps://one.invalid\ttrue\nsecond\thttps://two.invalid\tfalse\n"
    );
    let out = f.run(&["context", "get", "second"]);
    assert_eq!(
        text(&out.stdout),
        "NAME\tURL\tDEFAULT\nsecond\thttps://two.invalid\tfalse\n"
    );
    assert_eq!(text(&out.stderr), "");
}

#[test]
fn project_list() {
    let body = r#"[{"uuid":"k8s2","name":"storefront","description":"web shop"},{"uuid":"p0q9","name":"billing","description":null}]"#;
    let (url, server) = serve(response("200 OK", body.as_bytes()));
    let f = Fixture::new(&url);
    let out = f.run(&["project", "list", "--context", "second"]);
    server.join().unwrap();
    assert_eq!(
        text(&out.stdout),
        "UUID\tNAME\tDESCRIPTION\nk8s2\tstorefront\tweb shop\np0q9\tbilling\t\n"
    );
    assert_eq!(text(&out.stderr), "");
}

#[test]
fn errors_go_to_stderr_without_a_prefix() {
    let f = Fixture::new("https://two.invalid");
    let out = f.run(&["project", "list", "--context", "nope"]);
    assert_eq!(out.status.code(), Some(3));
    assert_eq!(text(&out.stdout), "");
    assert_eq!(
        text(&out.stderr),
        "There's no context called nope.\nhint: See them all with coolify context list.\n"
    );
}

#[test]
fn quiet_and_forced_colors_keep_plain_output_clean() {
    let f = Fixture::new("https://two.invalid");
    for vars in [&[][..], &[("CLICOLOR_FORCE", "1")], &[("NO_COLOR", "1")]] {
        let out = f.run_with_env(&["context", "list", "--quiet"], vars);
        assert!(out.status.success());
        assert!(!out.stdout.contains(&0x1b), "{vars:?}");
        assert!(text(&out.stdout).starts_with("NAME\tURL\tDEFAULT\n"));
    }
}

#[test]
fn a_closed_pipe_ends_quietly() {
    use std::{
        io::Read,
        process::{Command, Stdio},
    };
    // Far more than a pipe buffer, so the CLI is still writing when the
    // reader goes away, like `coolify project list | head -1`.
    let projects: Vec<String> = (0..5000)
        .map(|i| {
            format!(
                r#"{{"uuid":"u{i}","name":"project-{i}","description":"{}"}}"#,
                "x".repeat(40)
            )
        })
        .collect();
    let body = format!("[{}]", projects.join(","));
    let (url, server) = serve(response("200 OK", body.as_bytes()));
    let f = Fixture::new(&url);
    let mut child = Command::new(env!("CARGO_BIN_EXE_coolify"))
        .args(["project", "list", "--context", "second"])
        .env("HOME", f.home.path())
        .env("APPDATA", f.home.path())
        .env_remove("COOLIFY_URL")
        .env_remove("COOLIFY_TOKEN")
        .env_remove("COOLIFY_STYLE")
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut first = [0; 16];
    child.stdout.take().unwrap().read_exact(&mut first).unwrap();
    // The read end is dropped here.
    let out = child.wait_with_output().unwrap();
    server.join().unwrap();
    let stderr = text(&out.stderr);
    assert!(!stderr.contains("panicked"), "{stderr}");
    assert_eq!(out.status.code(), Some(0), "{stderr}");
}

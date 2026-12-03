//! `--token`: the token of one command, as in v1. It replaces the token of
//! the context or of `COOLIFY_TOKEN`; the address stays where it was.
mod common;

use common::{Fixture, response, serve_body, serve_routes};
use std::process::Output;

/// The `Authorization` header of a request head.
fn bearer(head: &[String]) -> String {
    head.iter()
        .find_map(|line| {
            let (name, value) = line.split_once(':')?;
            name.eq_ignore_ascii_case("authorization")
                .then(|| value.trim().to_owned())
        })
        .unwrap_or_default()
}

/// Runs `project list` with `args` against a server that answers it, and
/// gives the `Authorization` header that the server got.
fn project_list(f: &Fixture, args: &[&str], vars: &[(&str, &str)], stdin: &str) -> String {
    let (url, server) = serve_routes(vec![("/api/v1/projects", response("200 OK", b"[]"))], 1);
    let vars: Vec<(&str, &str)> = vars
        .iter()
        .map(|&(name, value)| (name, if value == "URL" { url.as_str() } else { value }))
        .collect();
    // The context `second` points at this server.
    let mut doc = f.read();
    doc["instances"][1]["fqdn"] = url.clone().into();
    f.write(&doc);
    let out = f.run_with_stdin(args, &vars, stdin);
    assert!(out.status.success(), "{args:?}: {}", said(&out));
    assert!(
        !text(&out).contains("flag-token"),
        "the token is in the output"
    );
    bearer(&server.join().unwrap()[0])
}

fn said(out: &Output) -> String {
    String::from_utf8_lossy(&out.stderr).into_owned()
}

fn text(out: &Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    )
}

#[test]
fn the_token_of_one_command() {
    let f = Fixture::new("http://127.0.0.1:1");
    // With --context, before or behind the command.
    for args in [
        &[
            "project",
            "list",
            "--context",
            "second",
            "--token",
            "flag-token",
        ][..],
        &[
            "--token",
            "flag-token",
            "--context",
            "second",
            "project",
            "list",
        ],
        &["--token=flag-token", "project", "list", "--context=second"],
    ] {
        assert_eq!(
            project_list(&f, args, &[], ""),
            "Bearer flag-token",
            "{args:?}"
        );
    }
    // Without it, the token of the context.
    let args = ["project", "list", "--context", "second"];
    assert_eq!(project_list(&f, &args, &[], ""), "Bearer second-secret");

    // With the active context.
    assert!(f.run(&["context", "use", "second"]).status.success());
    let args = ["project", "list", "--token", "flag-token"];
    assert_eq!(project_list(&f, &args, &[], ""), "Bearer flag-token");

    // With COOLIFY_URL: the flag replaces COOLIFY_TOKEN, or stands in for it.
    let env = [("COOLIFY_URL", "URL"), ("COOLIFY_TOKEN", "env-token")];
    assert_eq!(project_list(&f, &args, &env, ""), "Bearer flag-token");
    let args = ["project", "list"];
    assert_eq!(project_list(&f, &args, &env, ""), "Bearer env-token");
    let args = ["project", "list", "--token", "flag-token"];
    assert_eq!(
        project_list(&f, &args, &[("COOLIFY_URL", "URL")], ""),
        "Bearer flag-token"
    );

    // `-`: the first line of stdin.
    let args = ["project", "list", "--token", "-"];
    assert_eq!(
        project_list(&f, &args, &[], "flag-token\n"),
        "Bearer flag-token"
    );
    assert_eq!(
        project_list(&f, &args, &[], "  flag-token"),
        "Bearer flag-token"
    );

    // The token of the context in the file stays as it was.
    assert_eq!(f.read()["instances"][1]["token"], "second-secret");
}

/// `--token -` reads only the first line, so a command that reads stdin
/// too gets the rest.
#[test]
fn the_rest_of_stdin_stays_for_the_command() {
    let (url, server) = serve_body(response("201 Created", br#"{"uuid":"e1"}"#));
    let f = Fixture::new(&url);
    let out = f.run_with_stdin(
        &[
            "app",
            "env",
            "create",
            "a1",
            "--key",
            "API_KEY",
            "--value",
            "-",
            "--token",
            "-",
            "--context",
            "second",
        ],
        &[],
        "flag-token\nthe value\n",
    );
    assert!(out.status.success(), "{}", said(&out));
    let (head, body) = server.join().unwrap();
    assert_eq!(bearer(&head), "Bearer flag-token");
    let body: serde_json::Value = serde_json::from_str(&body).unwrap();
    assert_eq!(body["key"], "API_KEY");
    assert!(
        body["value"].as_str().unwrap().starts_with("the value"),
        "{body}"
    );
    assert!(
        !text(&out).contains("flag-token"),
        "the token is in the output"
    );
}

#[test]
fn what_the_token_flag_refuses() {
    let f = Fixture::new("http://127.0.0.1:1");
    // An empty stdin, or an empty first line.
    for stdin in ["", "\nflag-token\n"] {
        let out = f.run_with_stdin(
            &["project", "list", "--context", "second", "--token", "-"],
            &[],
            stdin,
        );
        assert_eq!(out.status.code(), Some(3), "{stdin:?}: {}", said(&out));
        assert!(
            said(&out).contains("--token - got an empty line"),
            "{}",
            said(&out)
        );
    }
    // A token that can't be one is refused before a request.
    let out = f.run(&["project", "list", "--context", "second", "--token", "a b"]);
    assert_eq!(out.status.code(), Some(3), "{}", said(&out));
    assert!(!said(&out).contains("a b"), "{}", said(&out));
    // COOLIFY_TOKEN alone is still an error, also with the flag.
    let out = f.run_with_env(
        &["project", "list", "--token", "flag-token"],
        &[("COOLIFY_TOKEN", "env-token")],
    );
    assert_eq!(out.status.code(), Some(3), "{}", said(&out));
    assert!(said(&out).contains("Set both COOLIFY_URL and COOLIFY_TOKEN"));
    // The commands of a context keep their own --token.
    let out = f.run(&["context", "update", "second", "--token", "new-secret"]);
    assert!(out.status.success(), "{}", said(&out));
    assert_eq!(f.read()["instances"][1]["token"], "new-secret");
}

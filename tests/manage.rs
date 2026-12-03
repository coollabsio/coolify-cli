//! `context delete`, `update`, `set-token`, `verify`, `version`, and the
//! `set-default` alias.
mod common;

use common::{Fixture, coolify_routes, json_error, response, serve_routes};
use serde_json::{Value, json};
use std::fs;

#[test]
fn delete_moves_the_active_mark() {
    let f = Fixture::new("https://two.invalid");
    let out = f.run(&["context", "delete", "first", "--yes", "--format", "json"]);
    assert!(out.status.success(), "{:?}", out.stderr);
    assert_eq!(
        serde_json::from_slice::<Value>(&out.stdout).unwrap(),
        json!({"deleted": "first", "active": "second"})
    );
    let cfg = f.read();
    assert_eq!(cfg["instances"].as_array().unwrap().len(), 1);
    assert_eq!(cfg["instances"][0]["default"], true);
    // Unknown fields of the file and of the row that stays are kept.
    assert_eq!(cfg["future"], json!([1, 2]));
    assert_eq!(cfg["instances"][0]["extra"], json!({"enabled": true}));

    // It asks first, so without a terminal it needs --yes.
    let out = f.run(&["context", "delete", "second"]);
    assert_eq!(out.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&out.stderr).contains("--yes"));
    let out = f.run(&["context", "delete", "second", "-y"]);
    assert_eq!(
        String::from_utf8(out.stdout).unwrap(),
        "Context second deleted\n"
    );
    let out = f.run(&["context", "delete", "second", "--format", "json"]);
    assert_eq!(out.status.code(), Some(3));
    assert_eq!(json_error(&out).1, "There's no context called second.");
}

#[test]
fn update_changes_only_what_is_given() {
    let f = Fixture::new("https://two.invalid");
    let out = f.run_with_stdin(
        &[
            "context",
            "update",
            "second",
            "--name",
            "prod",
            "--url",
            "c.example.com",
            "--token",
            "-",
        ],
        &[],
        "new-secret\n",
    );
    assert!(out.status.success(), "{:?}", out.stderr);
    assert!(!String::from_utf8(out.stdout).unwrap().contains("secret"));
    let row = &f.read()["instances"][1];
    assert_eq!(row["name"], "prod");
    assert_eq!(row["fqdn"], "https://c.example.com");
    assert_eq!(row["token"], "new-secret");
    assert_eq!(row["extra"], json!({"enabled": true}));

    let before = fs::read(&f.path).unwrap();
    for (args, code, message) in [
        (vec!["context", "update", "prod"], 2, ""),
        (
            vec!["context", "update", "prod", "--name", "first"],
            3,
            "You already have one called first.",
        ),
        (
            vec!["context", "update", "prod", "--name=-x"],
            3,
            "A name can't start with a dash.",
        ),
        (
            vec!["context", "update", "prod", "--url", "http://x.example"],
            3,
            "Plain HTTP only works for localhost without --insecure.",
        ),
        (
            vec!["context", "update", "nope", "--name", "x"],
            3,
            "There's no context called nope.",
        ),
        // The token is for c.example.com: it doesn't go to another host.
        (
            vec!["context", "update", "prod", "--url", "d.example.com"],
            3,
            "prod has a token for c.example.com, not for d.example.com.",
        ),
    ] {
        let mut args = args;
        args.extend(["--format", "json"]);
        let out = f.run(&args);
        assert_eq!(out.status.code(), Some(code), "{args:?}");
        if code == 3 {
            assert_eq!(json_error(&out).1, message);
        }
    }
    assert_eq!(fs::read(&f.path).unwrap(), before);

    // The same host with another path or letter case keeps the token. A
    // new host works with its own token.
    let out = f.run(&[
        "context",
        "update",
        "prod",
        "--url",
        "https://C.example.com/",
    ]);
    assert!(out.status.success(), "{:?}", out.stderr);
    assert_eq!(f.read()["instances"][1]["token"], "new-secret");
    let out = f.run(&[
        "context",
        "update",
        "prod",
        "--url",
        "d.example.com",
        "--token",
        "d-secret",
    ]);
    assert!(out.status.success(), "{:?}", out.stderr);
    let row = &f.read()["instances"][1];
    assert_eq!(row["fqdn"], "https://d.example.com");
    assert_eq!(row["token"], "d-secret");
}

#[test]
fn set_token_checks_the_token_before_saving() {
    let (url, server) = serve_routes(coolify_routes()[1..].to_vec(), 2);
    let f = Fixture::new(&url);
    let out = f.run_with_stdin(
        &["context", "set-token", "second", "--token", "-"],
        &[],
        "fresh\n",
    );
    let heads = server.join().unwrap();
    assert!(out.status.success(), "{:?}", out.stderr);
    assert!(heads.iter().all(|h| {
        h.iter()
            .any(|l| l.eq_ignore_ascii_case("authorization: Bearer fresh"))
    }));
    assert_eq!(
        String::from_utf8(out.stdout).unwrap(),
        "Token updated for context second (Coolify 4.7.10, Root Team)\n"
    );
    assert_eq!(f.read()["instances"][1]["token"], "fresh");

    // A rejected token is not saved.
    let (url, server) = serve_routes(
        vec![("/api/v1/version", response("401 Unauthorized", b"{}"))],
        1,
    );
    let f = Fixture::new(&url);
    let before = fs::read(&f.path).unwrap();
    let out = f.run_with_stdin(
        &["context", "set-token", "second", "--token", "-"],
        &[],
        "bad\n",
    );
    server.join().unwrap();
    assert_eq!(out.status.code(), Some(4));
    assert_eq!(fs::read(&f.path).unwrap(), before);

    // Without a terminal, the token must come from --token.
    assert_eq!(
        f.run(&["context", "set-token", "second"]).status.code(),
        Some(2)
    );
}

#[test]
fn verify_and_version_ask_the_instance() {
    let (url, server) = serve_routes(coolify_routes()[1..].to_vec(), 3);
    let f = Fixture::new(&url);
    let out = f.run(&[
        "context",
        "verify",
        "--context",
        "second",
        "--format",
        "json",
    ]);
    assert!(out.status.success(), "{:?}", out.stderr);
    assert_eq!(
        serde_json::from_slice::<Value>(&out.stdout).unwrap(),
        json!({"context": "second", "version": "4.7.10", "team": "Root Team"})
    );
    let out = f.run(&["context", "version", "--context", "second"]);
    assert_eq!(String::from_utf8(out.stdout).unwrap(), "4.7.10\n");
    server.join().unwrap();
}

#[test]
fn set_default_is_use() {
    let f = Fixture::new("https://two.invalid");
    assert!(
        f.run(&["context", "set-default", "second"])
            .status
            .success()
    );
    assert_eq!(f.read()["instances"][1]["default"], true);
}

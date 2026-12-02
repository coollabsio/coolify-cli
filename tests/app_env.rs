mod common;

use common::{Fixture, response, serve_body, serve_requests};
use serde_json::{Value, json};

const ENVS: &str = r#"[
    {"uuid":"e1","key":"API_KEY","value":"secret-1","real_value":"secret-1","is_preview":false,"is_buildtime":true,"is_runtime":true,"is_literal":false},
    {"uuid":"e2","key":"API_KEY","value":"preview-secret","is_preview":true,"is_buildtime":true,"is_runtime":true,"is_literal":false},
    {"uuid":"e3","key":"PORT","value":"3000","is_preview":false,"is_buildtime":false,"is_runtime":true,"is_literal":true}]"#;

fn run(f: &Fixture, args: &[&str], stdin: &str) -> std::process::Output {
    let mut args = args.to_vec();
    args.extend(["--context", "second"]);
    f.run_with_stdin(&args, &[], stdin)
}

fn text(out: &std::process::Output) -> String {
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout.clone()).unwrap()
}

#[test]
fn list_filters_previews_and_hides_values() {
    for (args, expected) in [
        (
            &["app", "env", "list", "a1"][..],
            "UUID\tKEY\tVALUE\tBUILD\tRUNTIME\tPREVIEW\tLITERAL\ne1\tAPI_KEY\t********\ttrue\ttrue\tfalse\tfalse\ne3\tPORT\t********\tfalse\ttrue\tfalse\ttrue\n",
        ),
        (
            &["app", "envs", "list", "a1", "--preview"],
            "UUID\tKEY\tVALUE\tBUILD\tRUNTIME\tPREVIEW\tLITERAL\ne2\tAPI_KEY\t********\ttrue\ttrue\ttrue\tfalse\n",
        ),
    ] {
        let (url, server) = serve_body(response("200 OK", ENVS.as_bytes()));
        let out = run(&Fixture::new(&url), args, "");
        assert_eq!(
            server.join().unwrap().0[0],
            "GET /api/v1/applications/a1/envs HTTP/1.1"
        );
        assert_eq!(text(&out), expected, "{args:?}");
    }
    let (url, server) = serve_body(response("200 OK", ENVS.as_bytes()));
    let out = run(
        &Fixture::new(&url),
        &[
            "app", "env", "list", "a1", "--all", "--format", "json", "-s",
        ],
        "",
    );
    server.join().unwrap();
    let items: Value = serde_json::from_str(&text(&out)).unwrap();
    assert_eq!(items[0]["real_value"], "secret-1");
    assert_eq!(items[2]["uuid"], "e2", "previews come last");
}

#[test]
fn get_finds_by_key_or_uuid() {
    for key in ["PORT", "e3"] {
        let (url, server) = serve_body(response("200 OK", ENVS.as_bytes()));
        let out = run(
            &Fixture::new(&url),
            &["app", "env", "get", "a1", key, "-s"],
            "",
        );
        server.join().unwrap();
        assert!(text(&out).contains("\nKey\tPORT\nValue\t3000\n"), "{key}");
    }
    let (url, server) = serve_body(response("200 OK", ENVS.as_bytes()));
    let out = run(
        &Fixture::new(&url),
        &["app", "env", "get", "a1", "NOPE"],
        "",
    );
    server.join().unwrap();
    assert_eq!(out.status.code(), Some(5));
}

#[test]
fn create_update_and_delete() {
    let (url, server) = serve_body(response("201 Created", br#"{"uuid":"e9"}"#));
    let out = run(
        &Fixture::new(&url),
        &[
            "app",
            "env",
            "create",
            "a1",
            "--key",
            "TOKEN",
            "--value",
            "-",
            "--is-literal",
        ],
        "s3cr3t\n",
    );
    let (head, sent) = server.join().unwrap();
    assert_eq!(text(&out), "Added TOKEN.\ne9\n");
    assert_eq!(head[0], "POST /api/v1/applications/a1/envs HTTP/1.1");
    assert_eq!(
        serde_json::from_str::<Value>(&sent).unwrap(),
        json!({"key": "TOKEN", "value": "s3cr3t", "is_literal": true})
    );

    // Update by UUID: the CLI looks up the key, then sends it.
    let list = response("200 OK", ENVS.as_bytes());
    let (url, server) = serve_requests(
        vec![
            ("GET /api/v1/applications/a1/envs", list.clone()),
            (
                "PATCH /api/v1/applications/a1/envs",
                response("201 Created", b"{}"),
            ),
        ],
        2,
    );
    let out = run(
        &Fixture::new(&url),
        &[
            "app",
            "env",
            "update",
            "a1",
            "e3",
            "--value",
            "8080",
            "--runtime=false",
        ],
        "",
    );
    assert_eq!(text(&out), "Updated PORT.\n");
    let requests = server.join().unwrap();
    assert_eq!(
        serde_json::from_str::<Value>(&requests[1].1).unwrap(),
        json!({"key": "PORT", "value": "8080", "is_runtime": false, "is_preview": false})
    );

    // Delete by key: the CLI looks up the UUID.
    let f = Fixture::new("http://127.0.0.1:1");
    assert_eq!(
        run(&f, &["app", "env", "delete", "a1", "PORT"], "")
            .status
            .code(),
        Some(6),
        "a lookup comes first"
    );
    let (url, server) = serve_requests(
        vec![
            ("GET /api/v1/applications/a1/envs", list),
            (
                "DELETE /api/v1/applications/a1/envs/e3",
                response("200 OK", b"{}"),
            ),
        ],
        2,
    );
    let out = run(
        &Fixture::new(&url),
        &["app", "env", "delete", "a1", "PORT", "-f"],
        "",
    );
    assert_eq!(text(&out), "Deleted PORT.\n");
    server.join().unwrap();
}

#[test]
fn sync_refuses_ambiguous_preview_before_writing() {
    let rows = br#"[{"uuid":"p1","key":"KEY","is_preview":true},{"uuid":"p2","key":"KEY","is_preview":true}]"#;
    let (url, server) = serve_requests(
        vec![("GET /api/v1/applications/a1/envs", response("200 OK", rows))],
        1,
    );
    let out = run(
        &Fixture::new(&url),
        &["app", "env", "sync", "a1", "--preview", "-f", "-"],
        "NEW=one\nKEY=two\n",
    );
    assert_eq!(out.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&out.stderr).contains("p1, p2"));
    assert_eq!(server.join().unwrap().len(), 1);
}

#[test]
fn sync_changes_existing_keys_and_adds_new_ones() {
    let file = "# app\nPORT=8080\nNEW_ONE=\"multi\nline\"\n";
    let (url, server) = serve_requests(
        vec![
            (
                "GET /api/v1/applications/a1/envs",
                response("200 OK", ENVS.as_bytes()),
            ),
            (
                "PATCH /api/v1/applications/a1/envs/bulk",
                response("201 Created", b"[]"),
            ),
        ],
        2,
    );
    let out = run(
        &Fixture::new(&url),
        &["app", "env", "sync", "a1", "-f", "-", "--build-time=false"],
        file,
    );
    assert_eq!(text(&out), "Synced 2 variables: 1 existing, 1 added.\n");
    // One bulk request changes the existing key and adds the new one.
    let requests = server.join().unwrap();
    assert_eq!(
        serde_json::from_str::<Value>(&requests[1].1).unwrap(),
        json!({"data": [
            {"key": "PORT", "value": "8080", "is_buildtime": false},
            {"key": "NEW_ONE", "value": "multi\nline", "is_buildtime": false, "is_multiline": true}
        ]})
    );
}

/// A variable that the API sends back after a change keeps its value
/// hidden, and other secret keys are hidden too, unless `-s`.
#[test]
fn answers_to_changes_hide_values() {
    let answer = r#"{"uuid":"e1","key":"API_KEY","value":"secret-1","real_value":"secret-1","nested":{"password":"pw"}}"#;
    for (extra, hidden) in [(&[][..], true), (&["-s"][..], false)] {
        let (url, server) = serve_body(response("200 OK", answer.as_bytes()));
        let mut args = vec![
            "app", "env", "create", "a1", "--key", "API_KEY", "--value", "-", "--format", "json",
        ];
        args.extend(extra);
        let out = text(&run(&Fixture::new(&url), &args, "new"));
        server.join().unwrap();
        let value: Value = serde_json::from_str(&out).unwrap();
        for (path, secret) in [
            ("/value", "secret-1"),
            ("/real_value", "secret-1"),
            ("/nested/password", "pw"),
        ] {
            let expected = if hidden { "********" } else { secret };
            assert_eq!(value.pointer(path).unwrap(), expected, "{path} {extra:?}");
        }
    }
}

#[test]
fn list_hides_every_secret_key() {
    let body = r#"[{"uuid":"e1","key":"A","value":"v","token":"t"}]"#;
    let (url, server) = serve_body(response("200 OK", body.as_bytes()));
    let out = text(&run(
        &Fixture::new(&url),
        &["app", "env", "list", "a1", "--format", "json"],
        "",
    ));
    server.join().unwrap();
    assert_eq!(
        out.trim(),
        r#"[{"key":"A","token":"********","uuid":"e1","value":"********"}]"#
    );
}

/// Updating the preview variable by its UUID changes the preview one, not
/// the normal variable with the same key.
#[test]
fn update_keeps_the_preview_kind() {
    let (url, server) = serve_requests(
        vec![
            (
                "GET /api/v1/applications/a1/envs",
                response("200 OK", ENVS.as_bytes()),
            ),
            (
                "PATCH /api/v1/applications/a1/envs",
                response("200 OK", b"{}"),
            ),
        ],
        2,
    );
    let out = run(
        &Fixture::new(&url),
        &["app", "env", "update", "a1", "e2", "--value", "new"],
        "",
    );
    assert_eq!(text(&out), "Updated API_KEY.\n");
    let requests = server.join().unwrap();
    let body: Value = serde_json::from_str(&requests[1].1).unwrap();
    assert_eq!(body["is_preview"], true);
}

/// Services and databases don't take the application-only options, so
/// they are a usage error instead of being dropped.
#[test]
fn app_only_options_are_refused_elsewhere() {
    let f = Fixture::new("http://127.0.0.1:1");
    for args in [
        &[
            "service",
            "env",
            "create",
            "s1",
            "--key",
            "A",
            "--value",
            "1",
            "--runtime=false",
        ][..],
        &[
            "database",
            "env",
            "update",
            "d1",
            "A",
            "--value",
            "1",
            "--build-time",
        ],
        &[
            "service",
            "env",
            "sync",
            "s1",
            "--file",
            "x.env",
            "--preview",
        ],
    ] {
        let out = run(&f, args, "");
        assert_eq!(out.status.code(), Some(2), "{args:?}");
        assert!(String::from_utf8_lossy(&out.stderr).contains("for application variables"));
    }
}

/// A key that exists already (409) gets Coolify's reason and a hint to
/// update it instead.
#[test]
fn creating_an_existing_key_says_how_to_update_it() {
    let body =
        br#"{"message":"Environment variable already exists. Use PATCH request to update it."}"#;
    let (url, server) = serve_body(response("409 Conflict", body));
    let out = run(
        &Fixture::new(&url),
        &["app", "env", "create", "a1", "--key", "A", "--value", "1"],
        "",
    );
    server.join().unwrap();
    assert_eq!(out.status.code(), Some(1));
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("answered with 409: Environment variable already exists."),
        "{stderr}"
    );
    assert!(
        stderr.contains("coolify app env update a1 A --value"),
        "{stderr}"
    );
}

/// A key that is in the file twice is sent once, with its last value, and
/// a UTF-8 byte order mark is not part of the first key.
#[test]
fn sync_takes_the_last_value_of_a_repeated_key() {
    let (url, server) = serve_requests(
        vec![
            (
                "GET /api/v1/applications/a1/envs",
                response("200 OK", b"[]"),
            ),
            (
                "PATCH /api/v1/applications/a1/envs/bulk",
                response("201 Created", b"[]"),
            ),
        ],
        2,
    );
    let out = run(
        &Fixture::new(&url),
        &["app", "env", "sync", "a1", "-f", "-"],
        "\u{feff}A=1\nB=x\nA=2\n",
    );
    assert_eq!(text(&out), "Synced 2 variables: 0 existing, 2 added.\n");
    let requests = server.join().unwrap();
    assert_eq!(
        serde_json::from_str::<Value>(&requests[1].1).unwrap(),
        json!({"data": [{"key": "A", "value": "2"}, {"key": "B", "value": "x"}]})
    );
}

/// A key means the normal variable; `--preview` means the copy for preview
/// deployments. A key that only has the other kind is not found, and the
/// hint says which flag finds it.
#[test]
fn a_key_means_the_normal_variable_unless_preview_is_given() {
    // The preview variable comes first here, as when it was made first.
    let envs = r#"[
        {"uuid":"p1","key":"API_KEY","value":"preview-secret","is_preview":true},
        {"uuid":"n1","key":"API_KEY","value":"secret","is_preview":false},
        {"uuid":"p2","key":"ONLY_PREVIEW","value":"x","is_preview":true},
        {"uuid":"n3","key":"ONLY_NORMAL","value":"y","is_preview":false}]"#;
    let get = |args: &[&str]| {
        let (url, server) = serve_body(response("200 OK", envs.as_bytes()));
        let mut all = vec!["app", "env", "get", "a1"];
        all.extend(args);
        all.extend(["-s", "--format", "json"]);
        let out = run(&Fixture::new(&url), &all, "");
        server.join().unwrap();
        out
    };
    let uuid = |out: &std::process::Output| {
        serde_json::from_str::<Value>(&text(out)).unwrap()["uuid"].clone()
    };
    assert_eq!(uuid(&get(&["API_KEY"])), "n1");
    assert_eq!(uuid(&get(&["API_KEY", "--preview"])), "p1");
    // A UUID is exact, with or without the flag.
    assert_eq!(uuid(&get(&["p1"])), "p1");

    let out = get(&["ONLY_PREVIEW"]);
    assert_eq!(out.status.code(), Some(5));
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("only a variable of preview deployments: add --preview"),
        "{stderr}"
    );
    let out = get(&["ONLY_NORMAL", "--preview"]);
    assert_eq!(out.status.code(), Some(5));
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("is a normal variable: leave out --preview"),
        "{stderr}"
    );

    // Delete and update take the same one.
    for (flags, deleted) in [(&[][..], "n1"), (&["--preview"][..], "p1")] {
        let path: &'static str =
            Box::leak(format!("DELETE /api/v1/applications/a1/envs/{deleted}").into_boxed_str());
        let (url, server) = serve_requests(
            vec![
                (
                    "GET /api/v1/applications/a1/envs",
                    response("200 OK", envs.as_bytes()),
                ),
                (path, response("200 OK", b"{}")),
            ],
            2,
        );
        let mut args = vec!["app", "env", "delete", "a1", "API_KEY", "--yes"];
        args.extend(flags);
        text(&run(&Fixture::new(&url), &args, ""));
        server.join().unwrap();
    }
    let (url, server) = serve_requests(
        vec![
            (
                "GET /api/v1/applications/a1/envs",
                response("200 OK", envs.as_bytes()),
            ),
            (
                "PATCH /api/v1/applications/a1/envs",
                response("201 Created", b"{}"),
            ),
        ],
        2,
    );
    text(&run(
        &Fixture::new(&url),
        &["app", "env", "update", "a1", "API_KEY", "--value", "new"],
        "",
    ));
    let requests = server.join().unwrap();
    let body: Value = serde_json::from_str(&requests[1].1).unwrap();
    assert_eq!(
        body["is_preview"], false,
        "the normal one changes, also when the preview one is listed first"
    );

    // Services and databases have no preview variables.
    let f = Fixture::new("http://127.0.0.1:1");
    for command in ["service", "database"] {
        let out = run(&f, &[command, "env", "get", "x1", "KEY", "--preview"], "");
        assert_eq!(out.status.code(), Some(2), "{command}");
    }
}

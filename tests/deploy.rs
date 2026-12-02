mod common;

use common::{Fixture, response, serve_body, serve_requests, serve_sequence};
use serde_json::json;
use std::process::Output;

const STARTED: &str = r#"{"deployments":[{"message":"queued","resource_uuid":"a1","deployment_uuid":"d1"},{"message":"queued","resource_uuid":"a2","deployment_uuid":"d2"}]}"#;
const RESOURCES: &str = r#"[{"uuid":"a1","name":"shop","type":"application"},{"uuid":"a2","name":"blog","type":"application"}]"#;

fn run(url: &str, args: &[&str]) -> Output {
    let f = Fixture::new(url);
    let mut args = args.to_vec();
    args.extend(["--context", "second"]);
    f.run(&args)
}

fn text(out: &Output) -> String {
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout.clone()).unwrap()
}

#[test]
fn deploy_by_uuid_name_batch_and_tag() {
    let (url, server) = serve_body(response("200 OK", STARTED.as_bytes()));
    let out = run(
        &url,
        &[
            "deploy",
            "uuid",
            "a1,a2",
            "--force",
            "--cancel-previous",
            "queued",
        ],
    );
    assert_eq!(text(&out), "d1\nd2\n");
    assert_eq!(
        server.join().unwrap().0[0],
        "POST /api/v1/deploy?uuid=a1,a2&force=true&cancel_previous=queued HTTP/1.1"
    );

    let one = r#"{"deployments":[{"deployment_uuid":"d1","resource_uuid":"a1"}]}"#;
    let (url, server) = serve_requests(
        vec![
            (
                "GET /api/v1/resources",
                response("200 OK", RESOURCES.as_bytes()),
            ),
            (
                "POST /api/v1/deploy?uuid=a1&pull_request_id=7",
                response("200 OK", one.as_bytes()),
            ),
        ],
        2,
    );
    assert_eq!(
        text(&run(&url, &["deploy", "name", "shop", "--pr", "7"])),
        "d1\n"
    );
    server.join().unwrap();

    let (url, server) = serve_requests(
        vec![
            (
                "GET /api/v1/resources",
                response("200 OK", RESOURCES.as_bytes()),
            ),
            (
                "POST /api/v1/deploy?uuid=a2,a1",
                response("200 OK", STARTED.as_bytes()),
            ),
        ],
        2,
    );
    text(&run(&url, &["deploy", "batch", "blog, shop"]));
    server.join().unwrap();

    let (url, server) = serve_requests(
        vec![(
            "GET /api/v1/resources",
            response("200 OK", RESOURCES.as_bytes()),
        )],
        1,
    );
    assert_eq!(
        run(&url, &["deploy", "name", "nope"]).status.code(),
        Some(5)
    );
    server.join().unwrap();

    let (url, server) = serve_body(response("200 OK", STARTED.as_bytes()));
    text(&run(&url, &["deploy", "tag", "web,eu west"]));
    assert_eq!(
        server.join().unwrap().0[0],
        "POST /api/v1/deploy?tag=web,eu%20west HTTP/1.1"
    );

    assert_eq!(
        run(
            "http://127.0.0.1:1",
            &["deploy", "uuid", "a1", "--docker-tag", "v2"]
        )
        .status
        .code(),
        Some(2)
    );
}

#[test]
fn list_get_and_cancel() {
    let deployment = r#"{"deployment_uuid":"d1","application_name":"shop","status":"in_progress","commit":"abc","server_name":"web-1","created_at":"2026-11-30"}"#;
    let (url, server) = serve_body(response("200 OK", format!("[{deployment}]").as_bytes()));
    assert_eq!(
        text(&run(&url, &["deployment", "list"])),
        "UUID\tAPPLICATION\tSTATUS\tCOMMIT\tSERVER\tCREATED\nd1\tshop\tin_progress\tabc\tweb-1\t2026-11-30\n"
    );
    assert_eq!(
        server.join().unwrap().0[0],
        "GET /api/v1/deployments HTTP/1.1"
    );
    let (url, server) = serve_body(response("200 OK", deployment.as_bytes()));
    text(&run(&url, &["deploy", "get", "d1"]));
    assert_eq!(
        server.join().unwrap().0[0],
        "GET /api/v1/deployments/d1 HTTP/1.1"
    );
    let (url, server) = serve_body(response(
        "200 OK",
        br#"{"status":"failed","application_uuid":"a1"}"#,
    ));
    let out = run(&url, &["deploy", "get", "d1"]);
    assert!(out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("coolify app deployments logs a1 d1"));
    server.join().unwrap();
    // Coolify sends the application only in the URL of the deployment.
    let (url, server) = serve_body(response(
        "200 OK",
        br#"{"status":"failed","deployment_url":"/project/p1/environment/e1/application/a2/deployment/d1"}"#,
    ));
    let out = run(&url, &["deploy", "get", "d1"]);
    assert!(out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("coolify app deployments logs a2 d1"));
    server.join().unwrap();
    assert_eq!(
        run("http://127.0.0.1:1", &["deploy", "cancel", "d1"])
            .status
            .code(),
        Some(2)
    );
    let (url, server) = serve_body(response("200 OK", br#"{"message":"cancelled"}"#));
    assert_eq!(
        text(&run(&url, &["deploy", "cancel", "d1", "-f"])),
        "Cancelled deployment d1.\n"
    );
    assert_eq!(
        server.join().unwrap().0[0],
        "POST /api/v1/deployments/d1/cancel HTTP/1.1"
    );
}

#[test]
fn app_deployments_and_build_logs() {
    let logs = json!([
        {"output": "Building.", "batch": 1, "order": 1, "hidden": false},
        {"output": "docker build .", "batch": 1, "order": 2, "hidden": true},
        {"output": "Done.", "batch": 1, "order": 3, "hidden": false}
    ])
    .to_string();
    let deployment = json!({"deployment_uuid": "d1", "status": "finished", "logs": logs});
    let page = json!({"count": 1, "deployments": [deployment]}).to_string();

    let (url, server) = serve_body(response("200 OK", page.as_bytes()));
    assert!(
        text(&run(
            &url,
            &["app", "deployments", "list", "a1", "--take", "5"]
        ))
        .starts_with("UUID\tAPPLICATION\tSTATUS")
    );
    assert_eq!(
        server.join().unwrap().0[0],
        "GET /api/v1/deployments/applications/a1?take=5 HTTP/1.1"
    );

    let (url, server) = serve_body(response("200 OK", page.as_bytes()));
    assert_eq!(
        text(&run(&url, &["app", "deployments", "logs", "a1"])),
        "Building.\nDone.\n"
    );
    assert_eq!(
        server.join().unwrap().0[0],
        "GET /api/v1/deployments/applications/a1?skip=0&take=1 HTTP/1.1"
    );

    let (url, server) = serve_body(response("200 OK", deployment.to_string().as_bytes()));
    assert_eq!(
        text(&run(
            &url,
            &[
                "app",
                "deployments",
                "logs",
                "a1",
                "d1",
                "--debuglogs",
                "-n",
                "2"
            ]
        )),
        "docker build .\nDone.\n"
    );
    assert_eq!(
        server.join().unwrap().0[0],
        "GET /api/v1/deployments/d1 HTTP/1.1"
    );
}

fn deployment(status: &str, outputs: &[&str]) -> Vec<u8> {
    let logs: Vec<_> = outputs
        .iter()
        .enumerate()
        .map(|(i, o)| json!({"output": o, "batch": 1, "order": i, "hidden": false}))
        .collect();
    let body = json!({"deployment_uuid": "d1", "status": status, "logs": json!(logs).to_string()});
    response("200 OK", body.to_string().as_bytes())
}

/// `--follow` prints new lines until the deployment ends, and stops at
/// once when it has already ended.
#[test]
fn follow_ends_with_the_deployment() {
    let (url, server) = serve_sequence(vec![
        deployment("in_progress", &["Building."]),
        deployment("finished", &["Building.", "Done."]),
    ]);
    let out = run(
        &url,
        &["app", "deployments", "logs", "a1", "d1", "--follow"],
    );
    assert_eq!(text(&out), "Building.\nDone.\n");
    assert_eq!(server.join().unwrap().len(), 2);

    let (url, server) = serve_sequence(vec![deployment("failed", &["Oops."])]);
    let out = run(
        &url,
        &["app", "deployments", "logs", "a1", "d1", "--follow"],
    );
    assert_eq!(text(&out), "Oops.\n");
    server.join().unwrap();
}

/// An error that won't pass, such as a rejected token, ends `--follow`
/// with its exit code instead of polling forever.
#[test]
fn follow_stops_on_a_lasting_error() {
    let (url, server) = serve_sequence(vec![
        deployment("in_progress", &["Building."]),
        response("401 Unauthorized", br#"{"message":"Unauthenticated."}"#),
    ]);
    let out = run(
        &url,
        &["app", "deployments", "logs", "a1", "d1", "--follow"],
    );
    server.join().unwrap();
    assert_eq!(out.status.code(), Some(4));
    assert_eq!(String::from_utf8_lossy(&out.stdout), "Building.\n");
}

/// `app logs --follow` keeps going after an error that may pass (502 while
/// Coolify restarts), and stops on one that won't (404).
#[test]
fn container_logs_follow_retries_and_stops() {
    let logs = |text: &str| response("200 OK", json!({ "logs": text }).to_string().as_bytes());
    let (url, server) = serve_sequence(vec![
        logs("one"),
        response("502 Bad Gateway", b"<html>restarting</html>"),
        logs("one\ntwo"),
        response("404 Not Found", br#"{"message":"Not found."}"#),
    ]);
    let out = run(&url, &["app", "logs", "a1", "--follow"]);
    assert_eq!(server.join().unwrap().len(), 4);
    assert_eq!(out.status.code(), Some(5));
    assert_eq!(String::from_utf8_lossy(&out.stdout), "one\ntwo\n");
}

/// Without `read:sensitive`, Coolify leaves the log out; that is an error
/// with a hint, not an empty log.
#[test]
fn a_hidden_log_is_an_error() {
    let body = json!({"deployment_uuid": "d1", "status": "finished"}).to_string();
    let (url, server) = serve_body(response("200 OK", body.as_bytes()));
    let out = run(&url, &["app", "deployments", "logs", "a1", "d1"]);
    server.join().unwrap();
    assert_eq!(out.status.code(), Some(4));
    assert!(String::from_utf8_lossy(&out.stderr).contains("read:sensitive"));
}

#[test]
fn an_empty_batch_is_a_usage_error() {
    let out = run("http://127.0.0.1:1", &["deploy", "batch", " , "]);
    assert_eq!(out.status.code(), Some(2));
}

/// `--format pretty` only re-indents JSON: log lines that are JSON stay
/// one line, and `coolify api` keeps key order and numbers as sent.
#[test]
fn pretty_keeps_logs_and_raw_json() {
    let line = r#"{"msg":"hi","n":12345678901234567890123}"#;
    let body = json!({ "logs": format!("{line}\n") }).to_string();
    // The 404 ends `--follow`.
    let (url, server) = serve_sequence(vec![
        response("200 OK", body.as_bytes()),
        response("404 Not Found", b"{}"),
    ]);
    let out = run(
        &url,
        &["app", "logs", "a1", "--follow", "--format", "pretty"],
    );
    server.join().unwrap();
    assert_eq!(String::from_utf8_lossy(&out.stdout), format!("{line}\n"));

    let raw = r#"{"z":1,"a":1e5}"#;
    let (url, server) = serve_body(response("200 OK", raw.as_bytes()));
    let out = run(&url, &["api", "/x", "--format", "pretty"]);
    server.join().unwrap();
    assert_eq!(
        String::from_utf8_lossy(&out.stdout),
        "{\n  \"z\": 1,\n  \"a\": 1e5\n}\n"
    );
}

/// The answers of a real Coolify: by tag the deployments are in
/// `details`; an entry without `deployment_uuid` is not a deployment; and
/// an unknown UUID gets no entry at all.
#[test]
fn deploy_reads_every_answer_shape() {
    let by_tag = r#"{"message":["Application web deployment queued."],"details":[{"resource_uuid":"a1","deployment_uuid":"d1"}]}"#;
    let (url, server) = serve_body(response("200 OK", by_tag.as_bytes()));
    let out = run(&url, &["deploy", "tag", " Prod "]);
    let (head, _) = server.join().unwrap();
    // Coolify saves tags in lowercase.
    assert_eq!(head[0], "POST /api/v1/deploy?tag=prod HTTP/1.1");
    assert_eq!(text(&out), "d1\n");

    let mixed = r#"{"deployments":[{"message":"queued","resource_uuid":"a1","deployment_uuid":"d1"},{"message":"Pull request 7 not found for this resource.","resource_uuid":"a2"}]}"#;
    let (url, server) = serve_body(response("200 OK", mixed.as_bytes()));
    let out = run(&url, &["deploy", "uuid", "a1,a2,a3", "--pr", "7"]);
    server.join().unwrap();
    assert_eq!(text(&out), "d1\n");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("a2: Pull request 7 not found for this resource."),
        "{stderr}"
    );
    assert!(
        stderr.contains("has no resource a3; it was skipped."),
        "{stderr}"
    );
}

#[test]
fn deploy_refuses_what_coolify_would_misread() {
    // Pull request 0 would deploy production.
    let out = run("http://127.0.0.1:1", &["deploy", "uuid", "a1", "--pr", "0"]);
    assert_eq!(out.status.code(), Some(2));
    // A tag can't take a pull request.
    let out = run(
        "http://127.0.0.1:1",
        &["deploy", "tag", "prod", "--pr", "3"],
    );
    assert_eq!(out.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&out.stderr).contains("work only with `deploy uuid`"));
}

/// `--format json` gives the log as `{"logs": …}`, like `app logs`, and
/// `-n all` works as in the other log commands.
#[test]
fn deployment_logs_match_the_other_log_commands() {
    let body = deployment("finished", &["one", "two"]);
    let (url, server) = serve_sequence(vec![body.clone(), body]);
    let out = run(
        &url,
        &["app", "deployments", "logs", "a1", "d1", "--format", "json"],
    );
    assert_eq!(text(&out), "{\"logs\":\"one\\ntwo\\n\"}\n");
    let out = run(
        &url,
        &["app", "deployments", "logs", "a1", "d1", "-n", "all"],
    );
    assert_eq!(text(&out), "one\ntwo\n");
    server.join().unwrap();
}

/// `--wait` checks each deployment until it ends: exit 0 when all finish,
/// 1 with the build log command when one fails or the time is up.
#[test]
fn wait_ends_with_the_deployments() {
    let one = r#"{"deployments":[{"deployment_uuid":"d1","resource_uuid":"a1"}]}"#;
    let (url, server) = serve_sequence(vec![
        response("200 OK", one.as_bytes()),
        deployment("in_progress", &[]),
        deployment("finished", &[]),
    ]);
    let out = run(&url, &["deploy", "uuid", "a1", "--wait"]);
    assert_eq!(text(&out), "d1\n");
    let requests = server.join().unwrap();
    assert_eq!(requests.len(), 3);
    assert!(
        requests[2].starts_with("GET /api/v1/deployments/d1 "),
        "{requests:?}"
    );

    // Both deployments are checked; one failure fails the command.
    let (url, server) = serve_requests(
        vec![
            (
                "POST /api/v1/deploy?uuid=a1,a2",
                response("200 OK", STARTED.as_bytes()),
            ),
            ("GET /api/v1/deployments/d1", deployment("finished", &[])),
            ("GET /api/v1/deployments/d2", deployment("failed", &[])),
        ],
        3,
    );
    let out = run(
        &url,
        &["deploy", "uuid", "a1,a2", "--wait", "--format", "json"],
    );
    server.join().unwrap();
    assert_eq!(out.status.code(), Some(1));
    let error: serde_json::Value = serde_json::from_slice(&out.stderr).unwrap();
    assert_eq!(error["error"]["message"], "Deployment d2 failed.");
    assert_eq!(
        error["error"]["hint"],
        "See its build log with: coolify app deployments logs a2 d2"
    );

    // `app restart --wait` and a cancelled deployment.
    let (url, server) = serve_sequence(vec![
        response("200 OK", br#"{"deployment_uuid":"d1"}"#),
        deployment("cancelled-by-user", &[]),
    ]);
    let out = run(&url, &["app", "restart", "a1", "--wait"]);
    server.join().unwrap();
    assert_eq!(out.status.code(), Some(1));
    assert!(
        String::from_utf8_lossy(&out.stderr).contains("Deployment d1 ended as cancelled-by-user."),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );

    // --timeout: the deployment goes on, the command stops.
    let (url, server) = serve_sequence(vec![
        response("200 OK", br#"{"deployment_uuid":"d1"}"#),
        deployment("queued", &[]),
        deployment("in_progress", &[]),
    ]);
    let out = run(&url, &["app", "deploy", "a1", "--wait", "--timeout", "1"]);
    server.join().unwrap();
    assert_eq!(out.status.code(), Some(1));
    let said = String::from_utf8_lossy(&out.stderr);
    assert!(
        said.contains("Deployment d1 still runs after 1 seconds."),
        "{said}"
    );
    assert!(
        said.contains("coolify app deployments logs a1 d1 --follow"),
        "{said}"
    );
    // --timeout needs --wait.
    assert_eq!(
        run(&url, &["app", "deploy", "a1", "--timeout", "1"])
            .status
            .code(),
        Some(2)
    );
}

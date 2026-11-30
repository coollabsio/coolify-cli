mod common;

use common::{Fixture, response, serve_body, serve_requests};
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

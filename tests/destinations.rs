mod common;

use common::{Fixture, response, serve_body};
use serde_json::{Value, json};
use std::process::Output;

const DESTINATION: &str = r#"{"uuid":"d1","name":"web","network":"web-net","type":"standalone","server_uuid":"s1","created_at":"2026-11-30"}"#;

fn call(args: &[&str], status: &str, body: &str) -> (Output, String, String) {
    let (url, server) = serve_body(response(status, body.as_bytes()));
    let f = Fixture::new(&url);
    let mut args = args.to_vec();
    args.extend(["--context", "second"]);
    let out = f.run(&args);
    let (head, sent) = server.join().unwrap();
    (out, head[0].clone(), sent)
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
fn lists_all_or_by_server() {
    let list = format!("[{DESTINATION}]");
    let row = "UUID\tNAME\tNETWORK\tTYPE\tSERVER\nd1\tweb\tweb-net\tstandalone\ts1\n";
    for (args, path) in [
        (&["destination", "list"][..], "/api/v1/destinations"),
        (
            &["destinations", "list", "--server", "s1"],
            "/api/v1/servers/s1/destinations",
        ),
        (
            &["server", "destinations", "list", "s1"],
            "/api/v1/servers/s1/destinations",
        ),
    ] {
        let (out, line, _) = call(args, "200 OK", &list);
        assert_eq!(line, format!("GET {path} HTTP/1.1"), "{args:?}");
        assert_eq!(text(&out), row);
    }
    let (out, line, _) = call(&["destination", "get", "d1"], "200 OK", DESTINATION);
    assert_eq!(line, "GET /api/v1/destinations/d1 HTTP/1.1");
    assert!(text(&out).starts_with("FIELD\tVALUE\nUUID\td1\nName\tweb\nNetwork\tweb-net\n"));
}

#[test]
fn create_rename_and_delete() {
    let (out, line, sent) = call(
        &[
            "server",
            "destinations",
            "create",
            "s1",
            "--network",
            "web-net",
            "--type",
            "swarm",
        ],
        "201 Created",
        DESTINATION,
    );
    assert_eq!(line, "POST /api/v1/servers/s1/destinations HTTP/1.1");
    assert_eq!(
        serde_json::from_str::<Value>(&sent).unwrap(),
        json!({"network": "web-net", "type": "swarm"})
    );
    assert_eq!(
        text(&out),
        "Created destination web-net on server s1.\nd1\n"
    );

    let (out, line, sent) = call(
        &["destination", "update", "d1", "--name", "edge"],
        "200 OK",
        DESTINATION,
    );
    text(&out);
    assert_eq!(line, "PATCH /api/v1/destinations/d1 HTTP/1.1");
    assert_eq!(sent, r#"{"name":"edge"}"#);

    let f = Fixture::new("http://127.0.0.1:1");
    assert_eq!(
        f.run(&["destination", "delete", "d1", "--context", "second"])
            .status
            .code(),
        Some(2)
    );
    let (out, line, _) = call(
        &["destination", "remove", "d1", "--yes"],
        "200 OK",
        r#"{"message":"Deleted."}"#,
    );
    assert_eq!(text(&out), "Deleted destination d1.\n");
    assert_eq!(line, "DELETE /api/v1/destinations/d1 HTTP/1.1");
}

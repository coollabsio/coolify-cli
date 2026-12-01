mod common;

use common::{Fixture, json_error, response, serve_body};
use serde_json::{Value, json};

const SERVER: &str = r#"{"uuid":"s1","name":"web-1","ip":"203.0.113.7","user":"root","port":22,
    "proxy_type":"traefik","settings":{"is_reachable":true,"is_usable":true,"server_role":"both",
    "sentinel_token":"sentinel-secret","logdrain_axiom_api_key":"axiom-secret"}}"#;

/// Runs one command against a server that answers `status` and `body`, and
/// returns the output, the request line, and the request body.
fn run(args: &[&str], status: &str, body: &str) -> (std::process::Output, String, String) {
    let (url, server) = serve_body(response(status, body.as_bytes()));
    let f = Fixture::new(&url);
    let mut args = args.to_vec();
    args.extend(["--context", "second"]);
    let out = f.run(&args);
    let (head, sent) = server.join().unwrap();
    (out, head[0].clone(), sent)
}

fn stdout(out: &std::process::Output) -> String {
    String::from_utf8(out.stdout.clone()).unwrap()
}

#[test]
fn list_hides_secrets_unless_asked() {
    let list = format!("[{SERVER}]");
    let (out, line, _) = run(&["server", "list", "--format", "json"], "200 OK", &list);
    assert!(out.status.success(), "{:?}", out.stderr);
    assert_eq!(line, "GET /api/v1/servers HTTP/1.1");
    let value: Value = serde_json::from_str(&stdout(&out)).unwrap();
    assert_eq!(value[0]["settings"]["sentinel_token"], "********");
    assert_eq!(value[0]["settings"]["logdrain_axiom_api_key"], "********");
    assert_eq!(value[0]["ip"], "203.0.113.7");

    let (out, _, _) = run(
        &["server", "list", "--format", "json", "-s"],
        "200 OK",
        &list,
    );
    assert!(stdout(&out).contains("sentinel-secret"));

    let (out, _, _) = run(&["server", "list"], "200 OK", &list);
    assert_eq!(
        stdout(&out),
        "UUID\tNAME\tIP\tUSER\tPORT\tREACHABLE\tUSABLE\ns1\tweb-1\t203.0.113.7\troot\t22\ttrue\ttrue\n"
    );
}

#[test]
fn get_shows_fields_or_resources() {
    let (out, line, _) = run(&["server", "get", "s1"], "200 OK", SERVER);
    assert!(out.status.success(), "{:?}", out.stderr);
    assert_eq!(line, "GET /api/v1/servers/s1 HTTP/1.1");
    let text = stdout(&out);
    assert!(
        text.starts_with("FIELD\tVALUE\nUUID\ts1\nName\tweb-1\n"),
        "{text}"
    );
    assert!(text.contains("\nRole\tboth\n"), "{text}");
    assert!(!text.contains("secret"), "{text}");

    let resources =
        r#"[{"uuid":"a1","name":"shop","type":"application","status":"running:healthy"}]"#;
    let (out, line, _) = run(&["server", "get", "s1", "--resources"], "200 OK", resources);
    assert_eq!(line, "GET /api/v1/servers/s1/resources HTTP/1.1");
    assert_eq!(
        stdout(&out),
        "UUID\tNAME\tTYPE\tSTATUS\na1\tshop\tapplication\trunning:healthy\n"
    );

    let domains = r#"[{"ip":"203.0.113.7","domains":["a.example","b.example"]}]"#;
    let (out, line, _) = run(&["server", "domains", "s1"], "200 OK", domains);
    assert_eq!(line, "GET /api/v1/servers/s1/domains HTTP/1.1");
    assert_eq!(
        stdout(&out),
        "IP\tDOMAINS\n203.0.113.7\ta.example, b.example\n"
    );
}

#[test]
fn add_sends_the_server() {
    let (out, line, sent) = run(
        &[
            "server",
            "add",
            "web-1",
            "203.0.113.7",
            "k1",
            "--role",
            "build",
            "--validate",
        ],
        "201 Created",
        r#"{"uuid":"s9"}"#,
    );
    assert!(out.status.success(), "{:?}", out.stderr);
    assert_eq!(line, "POST /api/v1/servers HTTP/1.1");
    assert_eq!(
        serde_json::from_str::<Value>(&sent).unwrap(),
        json!({"name": "web-1", "ip": "203.0.113.7", "port": 22, "user": "root",
            "private_key_uuid": "k1", "server_role": "build", "instant_validate": true})
    );
    assert_eq!(stdout(&out), "Added server web-1.\ns9\n");
}

#[test]
fn update_sends_only_the_changes() {
    let (out, line, sent) = run(
        &[
            "server",
            "update",
            "s1",
            "--name",
            "web-2",
            "--port",
            "2222",
            "--timezone",
            "Europe/Berlin",
        ],
        "201 Created",
        SERVER,
    );
    assert!(out.status.success(), "{:?}", out.stderr);
    assert_eq!(line, "PATCH /api/v1/servers/s1 HTTP/1.1");
    assert_eq!(
        serde_json::from_str::<Value>(&sent).unwrap(),
        json!({"name": "web-2", "port": 2222, "server_timezone": "Europe/Berlin"})
    );
}

#[test]
fn remove_needs_yes_without_a_terminal() {
    // A closed port: a request would be a network error, not exit code 2.
    let f = Fixture::new("http://127.0.0.1:1");
    let out = f.run(&["server", "remove", "s1", "--context", "second"]);
    assert_eq!(out.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&out.stderr).contains("--yes"));

    let (out, line, sent) = run(
        &["server", "remove", "s1", "--yes", "--force"],
        "200 OK",
        r#"{"message":"Server deleted."}"#,
    );
    assert!(out.status.success(), "{:?}", out.stderr);
    assert_eq!(line, "DELETE /api/v1/servers/s1?force=true HTTP/1.1");
    assert_eq!(sent, "");
    assert_eq!(stdout(&out), "Removed server s1.\n");
}

#[test]
fn validate_can_install_docker() {
    let (out, line, sent) = run(
        &["server", "validate", "s1", "--install", "--format", "json"],
        "201 Created",
        r#"{"message":"Validation started."}"#,
    );
    assert!(out.status.success(), "{:?}", out.stderr);
    assert_eq!(line, "POST /api/v1/servers/s1/validate HTTP/1.1");
    assert_eq!(sent, r#"{"install":true}"#);
    assert_eq!(stdout(&out), "{\"message\":\"Validation started.\"}\n");
}

#[test]
fn bad_input_fails_before_the_network() {
    let f = Fixture::new("http://127.0.0.1:1");
    for args in [
        &["server", "get", "../x"][..],
        &["server", "update", "s1"],
        &["server", "add", "n", "1.2.3.4", "k1", "--role", "boss"],
    ] {
        let out = f.run(args);
        assert_eq!(out.status.code(), Some(2), "{args:?}");
    }
    let (out, _, _) = run(
        &["server", "get", "s1", "--format", "json"],
        "404 Not Found",
        "{}",
    );
    assert_eq!(out.status.code(), Some(5));
    assert_eq!(json_error(&out).0, "not_found");
}

#[test]
fn remove_and_update_send_the_newer_options() {
    let (_, line, _) = run(
        &[
            "server",
            "remove",
            "s1",
            "-y",
            "--force",
            "--keep-resources-on-server",
            "--remove-ssh-key",
        ],
        "200 OK",
        "{}",
    );
    assert_eq!(
        line,
        "DELETE /api/v1/servers/s1?force=true&remove_resources_from_server=false&remove_ssh_key=true HTTP/1.1"
    );
    // Keeping the resources is an option of --force.
    let f = Fixture::new("http://127.0.0.1:1");
    let out = f.run(&[
        "server",
        "remove",
        "s1",
        "-y",
        "--keep-resources-on-server",
        "--context",
        "second",
    ]);
    assert_eq!(out.status.code(), Some(2));

    let (_, _, sent) = run(
        &[
            "server",
            "update",
            "s1",
            "--public-ipv4",
            "203.0.113.9",
            "--public-ipv6",
            "",
        ],
        "200 OK",
        "{}",
    );
    assert_eq!(
        serde_json::from_str::<Value>(&sent).unwrap(),
        json!({"public_ipv4": "203.0.113.9", "public_ipv6": null})
    );
}

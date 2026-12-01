//! The request of every data-changing command that has no test of its own
//! elsewhere: method, path, and body.
mod common;

use common::{Fixture, response, serve_body, serve_requests};
use serde_json::{Value, json};

/// Runs one command and returns its request line and body.
fn sent(args: &[&str]) -> (String, Value) {
    let (url, server) = serve_body(response("200 OK", br#"{"uuid":"n1","message":"ok"}"#));
    let mut args = args.to_vec();
    args.extend(["--context", "second"]);
    let out = Fixture::new(&url).run(&args);
    let (head, body) = server.join().unwrap();
    assert!(
        out.status.success(),
        "{args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let body = if body.is_empty() {
        Value::Null
    } else {
        serde_json::from_str(&body).unwrap()
    };
    (head[0].trim_end_matches(" HTTP/1.1").to_owned(), body)
}

#[test]
fn tokens_keys_and_storages() {
    for (args, line, body) in [
        (
            &["cloud-token", "update", "c1", "--name", "new"][..],
            "PATCH /api/v1/cloud-tokens/c1",
            json!({"name": "new"}),
        ),
        (
            &["cloud-token", "delete", "c1", "-y"],
            "DELETE /api/v1/cloud-tokens/c1",
            Value::Null,
        ),
        (
            &["integration-token", "update", "i1", "--name", "new"],
            "PATCH /api/v1/security/integration-tokens/i1",
            json!({"name": "new"}),
        ),
        (
            &["integration-token", "delete", "i1", "-y"],
            "DELETE /api/v1/security/integration-tokens/i1",
            Value::Null,
        ),
        (
            &["s3", "remove", "s1", "-y"],
            "DELETE /api/v1/s3-storages/s1",
            Value::Null,
        ),
        (
            &["private-key", "update", "k1", "--description", "d"],
            "PATCH /api/v1/security/keys/k1",
            json!({"description": "d"}),
        ),
    ] {
        assert_eq!(sent(args), (line.to_owned(), body), "{args:?}");
    }
}

#[test]
fn moves_and_copies() {
    for (args, line, body) in [
        (
            &["database", "move", "d1", "--environment-uuid", "e2"][..],
            "POST /api/v1/databases/d1/move",
            json!({"environment_uuid": "e2"}),
        ),
        (
            &["dbs", "clone", "d1", "--destination", "dst1"],
            "POST /api/v1/databases/d1/clone",
            json!({"destination_uuid": "dst1"}),
        ),
        (
            &["service", "move", "v1", "--environment-uuid", "e2"],
            "POST /api/v1/services/v1/move",
            json!({"environment_uuid": "e2"}),
        ),
        (
            &["service", "clone", "v1", "--destination", "dst1"],
            "POST /api/v1/services/v1/clone",
            json!({"destination_uuid": "dst1"}),
        ),
    ] {
        assert_eq!(sent(args), (line.to_owned(), body), "{args:?}");
    }
}

#[test]
fn shared_variables_of_every_scope() {
    for (args, line, body) in [
        (
            &[
                "shared-env",
                "project",
                "create",
                "p1",
                "--key",
                "K",
                "--value",
                "v",
            ][..],
            "POST /api/v1/projects/p1/envs",
            json!({"key": "K", "value": "v"}),
        ),
        (
            &[
                "shared-env",
                "environment",
                "update",
                "p1",
                "eu west",
                "7",
                "--value",
                "v2",
            ],
            "PATCH /api/v1/projects/p1/environments/eu%20west/envs/7",
            json!({"value": "v2"}),
        ),
        (
            &["shared-env", "server", "delete", "s1", "9", "-y"],
            "DELETE /api/v1/servers/s1/envs/9",
            Value::Null,
        ),
    ] {
        assert_eq!(sent(args), (line.to_owned(), body), "{args:?}");
    }
}

#[test]
fn switches_and_servers() {
    for (args, line, body) in [
        (
            &["mcp", "disable"][..],
            "POST /api/v1/mcp/disable",
            Value::Null,
        ),
        (&["mcp", "enable"], "POST /api/v1/mcp/enable", Value::Null),
        (
            &["server", "cf-tunnel", "disable", "s1"],
            "POST /api/v1/servers/s1/cloudflare-tunnel/disable",
            Value::Null,
        ),
        (
            &["servers", "host-key", "reset", "s1"],
            "POST /api/v1/servers/s1/host-key/reset",
            json!({}),
        ),
        (
            &[
                "server",
                "digitalocean",
                "create",
                "--region",
                "fra1",
                "--size",
                "s-1vcpu-1gb",
                "--image",
                "123",
                "--cloud-token",
                "ct1",
                "--private-key",
                "k1",
                "--name",
                "box",
            ],
            "POST /api/v1/servers/digitalocean",
            json!({"cloud_provider_token_uuid": "ct1", "image": "123", "instant_validate": false,
                "name": "box", "private_key_uuid": "k1", "region": "fra1", "size": "s-1vcpu-1gb"}),
        ),
    ] {
        assert_eq!(sent(args), (line.to_owned(), body), "{args:?}");
    }
}

/// `gitlab update` finds the app by its ID first, then changes it.
#[test]
fn gitlab_update_finds_the_app_first() {
    let (url, server) = serve_requests(
        vec![
            (
                "GET /api/v1/gitlab-apps",
                response("200 OK", br#"[{"id":5,"uuid":"g5","name":"acme"}]"#),
            ),
            ("PATCH /api/v1/gitlab-apps/5", response("200 OK", b"{}")),
        ],
        2,
    );
    let args = [
        "gitlab",
        "update",
        "5",
        "--name",
        "new",
        "--context",
        "second",
    ];
    let out = Fixture::new(&url).run(&args);
    let requests = server.join().unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(
        serde_json::from_str::<Value>(&requests[1].1).unwrap(),
        json!({"name": "new"})
    );
}

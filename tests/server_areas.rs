//! The server areas: docker-cleanup, image-scanning, log-drains, sentinel,
//! cloudflare-tunnel, proxy, registry, host-key, migrate, and transfer.
mod common;

use common::{Fixture, response, serve_routes};
use serde_json::{Value, json};
use std::process::Output;

/// Runs one command against a server that answers `status` and `body`,
/// with `stdin` as input. Returns the output, the request line, and the
/// request body.
fn call(args: &[&str], stdin: &str, status: &str, body: &str) -> (Output, String, String) {
    let (out, line, sent) = common::exchange(args, stdin, status, body);
    (out, line, sent)
}

fn ok(out: &Output) {
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
}

fn body(sent: &str) -> Value {
    serde_json::from_str(sent).unwrap()
}

/// Commands that must fail with `code` before any request: the context
/// points at a closed port, so a request would be a network error (6).
fn fails_early(args: &[&str], code: i32) {
    let f = Fixture::new("http://127.0.0.1:1");
    let mut args = args.to_vec();
    args.extend(["--context", "second"]);
    let out = f.run_with_stdin(&args, &[], "");
    assert_eq!(
        out.status.code(),
        Some(code),
        "{args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
}

#[test]
fn settings_show_every_field_and_hide_secrets() {
    let settings =
        r#"{"is_metrics_enabled":true,"sentinel_token":"secret-value","traffic_topn":10}"#;
    let (out, line, _) = call(&["server", "sentinel", "get", "s1"], "", "200 OK", settings);
    ok(&out);
    assert_eq!(line, "GET /api/v1/servers/s1/sentinel HTTP/1.1");
    assert_eq!(
        String::from_utf8(out.stdout).unwrap(),
        "FIELD\tVALUE\nis_metrics_enabled\ttrue\nsentinel_token\t********\ntraffic_topn\t10\n"
    );
}

#[test]
fn docker_cleanup_sends_only_the_given_flags() {
    let (out, line, sent) = call(
        &[
            "server",
            "docker-cleanup",
            "update",
            "s1",
            "--frequency",
            "daily",
            "--force",
            "--delete-unused-volumes=false",
        ],
        "",
        "200 OK",
        "{}",
    );
    ok(&out);
    assert_eq!(line, "PATCH /api/v1/servers/s1/docker-cleanup HTTP/1.1");
    assert_eq!(
        body(&sent),
        json!({"docker_cleanup_frequency": "daily", "force_docker_cleanup": true, "delete_unused_volumes": false})
    );
    fails_early(&["server", "docker-cleanup", "update", "s1"], 2);

    let (out, line, sent) = call(
        &[
            "server",
            "docker-cleanup",
            "run",
            "s1",
            "--delete-unused-networks",
        ],
        "",
        "200 OK",
        r#"{"message":"Docker cleanup started."}"#,
    );
    ok(&out);
    assert_eq!(line, "POST /api/v1/servers/s1/docker-cleanup/run HTTP/1.1");
    assert_eq!(
        body(&sent),
        json!({"delete_unused_networks": true, "delete_unused_volumes": false})
    );

    let runs = r#"[{"uuid":"e1","status":"success","finished_at":"2026-11-30","message":"ok"}]"#;
    let (out, line, _) = call(
        &["server", "docker-cleanup", "executions", "s1"],
        "",
        "200 OK",
        runs,
    );
    assert_eq!(
        line,
        "GET /api/v1/servers/s1/docker-cleanup/executions HTTP/1.1"
    );
    assert_eq!(
        String::from_utf8(out.stdout).unwrap(),
        "UUID\tSTATUS\tFINISHED\tMESSAGE\ne1\tsuccess\t2026-11-30\tok\n"
    );
    // Coolify v4.8 sends pages.
    let (_, line, _) = call(
        &[
            "server",
            "docker-cleanup",
            "executions",
            "s1",
            "--page",
            "2",
            "--per-page",
            "50",
        ],
        "",
        "200 OK",
        runs,
    );
    assert_eq!(
        line,
        "GET /api/v1/servers/s1/docker-cleanup/executions?page=2&per_page=50 HTTP/1.1"
    );
}

#[test]
fn image_scanning_keeps_number_types() {
    let (out, line, sent) = call(
        &[
            "server",
            "image-scanning",
            "update",
            "s1",
            "--enabled",
            "--cpus",
            "0.5",
            "--memory-mb",
            "2048",
        ],
        "",
        "200 OK",
        "",
    );
    ok(&out);
    assert_eq!(line, "PATCH /api/v1/servers/s1/image-scanning HTTP/1.1");
    assert_eq!(
        body(&sent),
        json!({"is_image_scan_enabled": true, "image_scan_cpus": 0.5, "image_scan_memory_mb": 2048})
    );
    // An empty answer still prints valid JSON.
    let (out, _, _) = call(
        &[
            "server",
            "image-scanning",
            "update",
            "s1",
            "--enabled=false",
            "--format",
            "json",
        ],
        "",
        "200 OK",
        "",
    );
    assert_eq!(String::from_utf8(out.stdout).unwrap(), "{}\n");
}

#[test]
fn json_settings_read_stdin() {
    let fields = r#"{"is_logdrain_axiom_enabled":true,"logdrain_axiom_api_key":"k"}"#;
    let (out, line, sent) = call(
        &["server", "log-drains", "update", "s1", "--json", "-"],
        fields,
        "200 OK",
        "",
    );
    ok(&out);
    assert_eq!(line, "PATCH /api/v1/servers/s1/log-drains HTTP/1.1");
    assert_eq!(body(&sent), serde_json::from_str::<Value>(fields).unwrap());
    fails_early(&["server", "sentinel", "update", "s1", "--json", "[1]"], 3);
    fails_early(&["server", "sentinel", "update", "s1", "--json", "{}"], 3);
}

#[test]
fn cloudflare_tunnel_and_proxy() {
    let (out, line, sent) = call(
        &["server", "cloudflare-tunnel", "enable", "s1"],
        "",
        "200 OK",
        "{}",
    );
    ok(&out);
    assert_eq!(
        line,
        "POST /api/v1/servers/s1/cloudflare-tunnel/enable HTTP/1.1"
    );
    assert_eq!(sent, "");
    let (out, _, sent) = call(
        &[
            "server",
            "cloudflare-tunnel",
            "update",
            "s1",
            "--enabled=false",
        ],
        "",
        "200 OK",
        "{}",
    );
    ok(&out);
    assert_eq!(body(&sent), json!({"is_cloudflare_tunnel": false}));
    fails_early(&["server", "cloudflare-tunnel", "update", "s1"], 2);

    let (out, line, sent) = call(
        &["server", "proxy", "update", "s1", "--proxy-type", "caddy"],
        "",
        "200 OK",
        "{}",
    );
    ok(&out);
    assert_eq!(line, "PATCH /api/v1/servers/s1/proxy HTTP/1.1");
    assert_eq!(body(&sent), json!({"proxy_type": "caddy"}));
    let config = "services:\n  traefik: {}\n";
    let (out, line, sent) = call(
        &[
            "server",
            "proxy",
            "set-config",
            "s1",
            "--configuration-file",
            "-",
        ],
        config,
        "200 OK",
        r#"{"message":"Saved."}"#,
    );
    ok(&out);
    assert_eq!(line, "PUT /api/v1/servers/s1/proxy/configuration HTTP/1.1");
    assert_eq!(body(&sent), json!({"configuration": config}));
    let (out, line, _) = call(
        &["server", "proxy", "restart", "s1"],
        "",
        "200 OK",
        r#"{"message":"ok"}"#,
    );
    ok(&out);
    assert_eq!(line, "POST /api/v1/servers/s1/proxy/restart HTTP/1.1");
}

#[test]
fn registry_logins() {
    let list = r#"{"registries":[{"registry":"ghcr.io","logged_in":true,"source":"coolify","username":"me","used_by":["shop"]}],"error":null}"#;
    let (out, line, _) = call(&["server", "registry", "list", "s1"], "", "200 OK", list);
    ok(&out);
    assert_eq!(line, "GET /api/v1/servers/s1/registries HTTP/1.1");
    assert_eq!(
        String::from_utf8(out.stdout).unwrap(),
        "REGISTRY\tLOGGED IN\tSOURCE\tUSERNAME\tUSED BY\nghcr.io\ttrue\tcoolify\tme\tshop\n"
    );

    let (out, line, sent) = call(
        &[
            "server",
            "registry",
            "login",
            "s1",
            "--registry",
            "ghcr.io",
            "-u",
            "me",
            "--password-stdin",
        ],
        "pat-123\n",
        "200 OK",
        r#"{"message":"Logged in."}"#,
    );
    ok(&out);
    assert_eq!(line, "POST /api/v1/servers/s1/registries HTTP/1.1");
    assert_eq!(
        body(&sent),
        json!({"registry": "ghcr.io", "username": "me", "password": "pat-123"})
    );
    assert!(!String::from_utf8(out.stdout).unwrap().contains("pat-123"));

    // One password, one request per server.
    let reply = response("200 OK", br#"{"message":"Logged in."}"#);
    let (url, server) = serve_routes(
        vec![
            ("/api/v1/servers/s1/registries", reply.clone()),
            ("/api/v1/servers/s2/registries", reply),
        ],
        2,
    );
    let f = Fixture::new(&url);
    let out = f.run_with_stdin(
        &[
            "server",
            "registry",
            "login",
            "s1",
            "s2",
            "--registry",
            "ghcr.io",
            "-u",
            "me",
            "--password-stdin",
            "--context",
            "second",
        ],
        &[],
        "pat",
    );
    ok(&out);
    assert_eq!(server.join().unwrap().len(), 2);

    fails_early(
        &[
            "server",
            "registry",
            "login",
            "s1",
            "--registry",
            "ghcr.io",
            "-u",
            "me",
        ],
        2,
    );
    fails_early(
        &[
            "server",
            "registry",
            "login",
            "s1",
            "--registry",
            "a/b",
            "-u",
            "me",
        ],
        2,
    );
    fails_early(&["server", "registry", "logout", "s1", "ghcr.io"], 2);
    let (out, line, _) = call(
        &["server", "registry", "logout", "s1", "ghcr.io", "--force"],
        "",
        "200 OK",
        "{}",
    );
    ok(&out);
    assert_eq!(
        line,
        "DELETE /api/v1/servers/s1/registries/ghcr.io HTTP/1.1"
    );
}

#[test]
fn host_key_migrate_and_transfer() {
    let (out, line, sent) = call(
        &["server", "host-key", "reset", "s1", "--key-file", "-"],
        "ssh-ed25519 AAAA host\n",
        "200 OK",
        r#"{"message":"Host key reset.","ssh_host_key_fingerprints":["SHA256:abc"]}"#,
    );
    ok(&out);
    assert_eq!(line, "POST /api/v1/servers/s1/host-key/reset HTTP/1.1");
    assert_eq!(
        body(&sent),
        json!({"ssh_host_key": "ssh-ed25519 AAAA host"})
    );
    let (out, _, sent) = call(&["server", "host-key", "reset", "s1"], "", "200 OK", "{}");
    ok(&out);
    assert_eq!(body(&sent), json!({}));

    fails_early(
        &["server", "migrate", "s1", "--target-url", "new.example.com"],
        2,
    );
    fails_early(
        &[
            "server",
            "migrate",
            "s1",
            "--target-url",
            "http://new.example.com",
            "--yes",
        ],
        3,
    );
    let (out, line, sent) = call(
        &[
            "server",
            "migrate",
            "s1",
            "--target-url",
            "new.example.com",
            "--target-token-stdin",
            "--yes",
        ],
        "target-token\n",
        "202 Accepted",
        r#"{"message":"Transfer started."}"#,
    );
    ok(&out);
    assert_eq!(line, "POST /api/v1/servers/s1/migrate HTTP/1.1");
    assert_eq!(
        body(&sent),
        json!({"target_url": "https://new.example.com", "target_token": "target-token"})
    );

    let (out, line, _) = call(
        &["server", "transfer", "status", "s1"],
        "",
        "200 OK",
        r#"{"transfer":null,"migration":"running"}"#,
    );
    ok(&out);
    assert_eq!(line, "GET /api/v1/servers/s1/transfer HTTP/1.1");
    fails_early(&["server", "transfer", "complete", "s1"], 2);
    let (out, line, sent) = call(
        &[
            "server",
            "transfer",
            "complete",
            "s1",
            "--export-id",
            "x1",
            "--yes",
        ],
        "",
        "200 OK",
        "{}",
    );
    ok(&out);
    assert_eq!(line, "POST /api/v1/servers/s1/transfer/complete HTTP/1.1");
    assert_eq!(body(&sent), json!({"export_id": "x1"}));
}

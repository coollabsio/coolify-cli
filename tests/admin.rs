//! `private-key`, `cloud-token`, `integration-token`,
//! `s3`, and `cloud-init`.
mod common;

use common::{Fixture, response, serve_body};
use serde_json::{Value, json};
use std::process::Output;

fn call(args: &[&str], stdin: &str, status: &str, body: &str) -> (Output, String, String) {
    let (url, server) = serve_body(response(status, body.as_bytes()));
    let f = Fixture::new(&url);
    let mut args = args.to_vec();
    args.extend(["--context", "second"]);
    let out = f.run_with_stdin(&args, &[], stdin);
    let (head, sent) = server.join().unwrap();
    (out, head[0].trim_end_matches(" HTTP/1.1").to_owned(), sent)
}

fn ok(out: &Output) -> String {
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout.clone()).unwrap()
}

fn body(sent: &str) -> Value {
    serde_json::from_str(sent).unwrap()
}

fn needs_yes(args: &[&str]) {
    let f = Fixture::new("http://127.0.0.1:1");
    let mut args = args.to_vec();
    args.extend(["--context", "second"]);
    let out = f.run(&args);
    assert_eq!(out.status.code(), Some(2), "{args:?}");
    // Exit code 2 alone is any usage error: it must be the missing --yes.
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("needs --yes"), "{args:?}: {stderr}");
}

#[test]
fn private_keys() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("id_ed25519");
    std::fs::write(&file, "-----BEGIN OPENSSH PRIVATE KEY-----\nabc\n").unwrap();
    let (out, line, sent) = call(
        &["private-key", "add", "deploy", file.to_str().unwrap()],
        "",
        "201 Created",
        r#"{"uuid":"k1"}"#,
    );
    assert_eq!(ok(&out), "Added private key deploy.\nk1\n");
    assert_eq!(line, "POST /api/v1/security/keys");
    assert_eq!(
        body(&sent)["private_key"],
        "-----BEGIN OPENSSH PRIVATE KEY-----\nabc\n"
    );
    let (out, _, sent) = call(
        &["keys", "add", "deploy", "-"],
        "PEM FROM STDIN\n",
        "201 Created",
        r#"{"uuid":"k2"}"#,
    );
    ok(&out);
    assert_eq!(body(&sent)["private_key"], "PEM FROM STDIN");
    // Key text longer than a path can be is sent as it is.
    let key = format!(
        "-----BEGIN OPENSSH PRIVATE KEY-----\n{}\n-----END OPENSSH PRIVATE KEY-----\n",
        "A".repeat(2000)
    );
    let (url, server) = serve_body(response("201 Created", br#"{"uuid":"k3"}"#));
    let args = [
        "private-key",
        "add",
        "deploy",
        "--context",
        "second",
        "--",
        &key,
    ];
    let out = Fixture::new(&url).run(&args);
    let (_, sent) = server.join().unwrap();
    ok(&out);
    assert_eq!(body(&sent)["private_key"], key.as_str());
    let (out, _, _) = call(
        &["private-key", "list", "--format", "json"],
        "",
        "200 OK",
        r#"[{"uuid":"k1","private_key":"SECRET"}]"#,
    );
    assert!(!ok(&out).contains("SECRET"));
    needs_yes(&["private-key", "remove", "k1"]);
    let (out, line, _) = call(
        &["private-key", "delete", "k1", "--yes"],
        "",
        "200 OK",
        "{}",
    );
    ok(&out);
    assert_eq!(line, "DELETE /api/v1/security/keys/k1");
}

#[test]
fn cloud_and_integration_tokens() {
    let (out, line, sent) = call(
        &[
            "cloud-token",
            "create",
            "--provider",
            "hetzner",
            "--name",
            "prod",
            "--provider-token",
            "-",
        ],
        "hz-token\n",
        "201 Created",
        r#"{"uuid":"c1"}"#,
    );
    assert_eq!(ok(&out), "Saved cloud token prod.\nc1\n");
    assert_eq!(line, "POST /api/v1/cloud-tokens");
    assert_eq!(
        body(&sent),
        json!({"provider": "hetzner", "name": "prod", "token": "hz-token"})
    );
    let (out, line, _) = call(
        &["cloud-token", "validate", "c1"],
        "",
        "200 OK",
        r#"{"valid":false,"message":"Unauthorized"}"#,
    );
    assert_eq!(line, "POST /api/v1/cloud-tokens/c1/validate");
    assert_eq!(out.status.code(), Some(4));

    let (out, line, sent) = call(
        &[
            "integration-token",
            "create",
            "--provider",
            "vault",
            "--name",
            "v",
            "--provider-token-stdin",
            "--metadata",
            r#"{"url":"https://vault.example.com"}"#,
        ],
        "hvs.token\n",
        "201 Created",
        r#"{"uuid":"i1"}"#,
    );
    ok(&out);
    assert_eq!(line, "POST /api/v1/security/integration-tokens");
    assert_eq!(
        body(&sent),
        json!({"provider": "vault", "name": "v", "token": "hvs.token", "metadata": {"url": "https://vault.example.com"}})
    );
    needs_yes(&["integration-token", "delete", "i1"]);
    // An update without a value is a usage error of its own.
    let f = Fixture::new("http://127.0.0.1:1");
    let out = f.run(&["integration-token", "update", "i1", "--context", "second"]);
    assert_eq!(out.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&out.stderr).contains("needs a value to change"));
    let (out, line, _) = call(
        &["integration-token", "sync-zones", "i1"],
        "",
        "200 OK",
        "{}",
    );
    ok(&out);
    assert_eq!(
        line,
        "POST /api/v1/security/integration-tokens/i1/sync-zones"
    );
}

#[test]
fn s3_and_cloud_init() {
    let (out, line, sent) = call(
        &[
            "s3",
            "create",
            "--name",
            "backups",
            "--endpoint",
            "https://s3.example.com",
            "--key",
            "AKIA",
            "--secret",
            "-",
            "--bucket",
            "coolify",
        ],
        "s3cr3t\n",
        "201 Created",
        r#"{"uuid":"s1"}"#,
    );
    assert_eq!(ok(&out), "Added storage backups.\ns1\n");
    assert_eq!(line, "POST /api/v1/s3-storages");
    assert_eq!(
        body(&sent),
        json!({"name": "backups", "endpoint": "https://s3.example.com", "key": "AKIA", "secret": "s3cr3t", "bucket": "coolify"})
    );
    let (out, line, sent) = call(
        &["s3", "update", "s1", "--name", "archive", "--usable=false"],
        "",
        "200 OK",
        "{}",
    );
    ok(&out);
    assert_eq!(line, "PATCH /api/v1/s3-storages/s1");
    assert_eq!(body(&sent), json!({"name": "archive", "is_usable": false}));
    needs_yes(&["s3", "delete", "s1"]);

    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("init.yaml");
    std::fs::write(&file, "#cloud-config\npackages: [htop]\n").unwrap();
    let (out, line, sent) = call(
        &[
            "cloud-init",
            "create",
            "--name",
            "base",
            "--script-file",
            file.to_str().unwrap(),
        ],
        "",
        "201 Created",
        r#"{"uuid":"ci1"}"#,
    );
    ok(&out);
    assert_eq!(line, "POST /api/v1/cloud-init-scripts");
    assert_eq!(
        body(&sent),
        json!({"name": "base", "script": "#cloud-config\npackages: [htop]\n"})
    );
    // `--script -` reads stdin, as `-` does everywhere else.
    let (out, _, sent) = call(
        &["cloud-init", "update", "ci1", "--script", "-"],
        "#cloud-config\npackages: [curl]\n",
        "200 OK",
        "{}",
    );
    ok(&out);
    assert_eq!(
        body(&sent),
        json!({"script": "#cloud-config\npackages: [curl]"})
    );
    // The list leaves the long scripts out.
    let (out, _, _) = call(
        &["cloud-init", "list"],
        "",
        "200 OK",
        r##"[{"uuid":"ci1","name":"base","script":"#cloud-config\n...","created_at":"x","updated_at":"2026-11-27"}]"##,
    );
    assert_eq!(ok(&out), "UUID\tNAME\tUPDATED\nci1\tbase\t2026-11-27\n");
    needs_yes(&["cloud-init", "delete", "ci1"]);
}

/// Coolify answers 200 to a storage check that failed; the CLI must not
/// report success.
#[test]
fn a_failed_s3_check_is_an_error() {
    let (out, _, _) = call(
        &["s3", "validate", "s1"],
        "",
        "200 OK",
        r#"{"valid":false,"message":"Could not connect: InvalidAccessKeyId"}"#,
    );
    assert_eq!(out.status.code(), Some(1));
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("can't use storage s1: Could not connect: InvalidAccessKeyId"),
        "{stderr}"
    );
    let (out, _, _) = call(&["s3", "validate", "s1"], "", "200 OK", r#"{"valid":true}"#);
    assert_eq!(ok(&out), "Coolify can reach storage s1.\n");
}

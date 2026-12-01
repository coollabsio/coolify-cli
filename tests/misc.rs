//! `notification`, `settings`, `audit`, `mcp`, `vulnerabilities`, and `dns`.
mod common;

use common::{Fixture, response, serve_body};
use serde_json::{Value, json};
use std::process::Output;

fn call(args: &[&str], stdin: &str, body: &str) -> (Output, String, String) {
    let (url, server) = serve_body(response("200 OK", body.as_bytes()));
    let f = Fixture::new(&url);
    let mut args = args.to_vec();
    args.extend(["--context", "second"]);
    let out = f.run_with_stdin(&args, &[], stdin);
    let (head, sent) = server.join().unwrap();
    assert!(
        out.status.success(),
        "{args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    (out, head[0].trim_end_matches(" HTTP/1.1").to_owned(), sent)
}

#[test]
fn notifications_and_settings() {
    let (out, line, _) = call(
        &["notifications", "get", "discord"],
        "",
        r#"{"discord_enabled":true,"discord_webhook_url":"https://discord.com/api/webhooks/1/secret"}"#,
    );
    assert_eq!(line, "GET /api/v1/notifications/discord");
    let text = String::from_utf8(out.stdout).unwrap();
    assert!(text.contains("discord_webhook_url\t********"), "{text}");
    let (_, line, sent) = call(
        &["notification", "update", "slack", "--json", "-"],
        r#"{"slack_enabled":true}"#,
        "{}",
    );
    assert_eq!(line, "PATCH /api/v1/notifications/slack");
    assert_eq!(sent, r#"{"slack_enabled":true}"#);
    let (_, line, _) = call(
        &["settings", "email", "get"],
        "",
        r#"{"smtp_enabled":false}"#,
    );
    assert_eq!(line, "GET /api/v1/settings/email");
    let (_, line, _) = call(
        &[
            "settings",
            "email",
            "update",
            "--json",
            r#"{"smtp_enabled":true}"#,
        ],
        "",
        "{}",
    );
    assert_eq!(line, "PATCH /api/v1/settings/email");
}

#[test]
fn audit_mcp_and_vulnerabilities() {
    // An event as a real Coolify 4.7.9 sends it (shortened).
    let page = r#"{"current_page":1,"last_page":1,"data":[{"id":310,"created_at":"2026-12-01T08:46:46Z","event":"api.shared_environment_variable.created","action":"created","source":"api","actor_name":"Admin","resource_name":"API_URL","description":"API_URL Created"}]}"#;
    let (out, line, _) = call(
        &[
            "audit",
            "list",
            "--source",
            "api",
            "--search",
            "shop db",
            "--per-page",
            "10",
        ],
        "",
        page,
    );
    assert_eq!(
        line,
        "GET /api/v1/audit-events?per_page=10&search=shop%20db&source=api"
    );
    assert_eq!(
        String::from_utf8(out.stdout).unwrap(),
        "ID\tTIME\tEVENT\tACTOR\tRESOURCE\tDESCRIPTION\n310\t2026-12-01T08:46:46Z\tapi.shared_environment_variable.created\tAdmin\tAPI_URL\tAPI_URL Created\n"
    );
    let (_, line, _) = call(&["mcp", "enable"], "", r#"{"message":"ok"}"#);
    assert_eq!(line, "POST /api/v1/mcp/enable");
    let (_, line, _) = call(
        &["vulnerabilities", "list", "--status", "critical"],
        "",
        r#"{"resources":[]}"#,
    );
    assert_eq!(line, "GET /api/v1/vulnerabilities?status=critical");
    let (_, line, _) = call(
        &["vulnerabilities", "show", "db", "d1", "--severity", "high"],
        "",
        r#"{"findings":[]}"#,
    );
    assert_eq!(
        line,
        "GET /api/v1/databases/d1/vulnerabilities?severity=high"
    );
}

#[test]
fn dns_records() {
    let (_, line, _) = call(&["dns", "zones"], "", "[]");
    assert_eq!(line, "GET /api/v1/dns/zones");
    let (_, line, _) = call(&["dns", "get", "service", "v1"], "", r#"{"hostnames":[]}"#);
    assert_eq!(line, "GET /api/v1/services/v1/dns");
    let (_, line, sent) = call(
        &[
            "dns",
            "create",
            "app",
            "a1",
            "--hostname",
            "shop.example.com",
        ],
        "",
        r#"{"record":{}}"#,
    );
    assert_eq!(line, "POST /api/v1/applications/a1/dns");
    assert_eq!(sent, r#"{"hostname":"shop.example.com"}"#);
    let (_, line, sent) = call(
        &[
            "dns",
            "replace",
            "app",
            "a1",
            "--hostname",
            "shop.example.com",
            "--record-id",
            "r9",
            "--current",
            "1.2.3.4",
        ],
        "",
        r#"{"record":{}}"#,
    );
    assert_eq!(line, "POST /api/v1/applications/a1/dns/replace");
    assert_eq!(
        serde_json::from_str::<Value>(&sent).unwrap(),
        json!({"hostname": "shop.example.com", "record_id": "r9", "current": "1.2.3.4"})
    );
    let f = Fixture::new("http://127.0.0.1:1");
    assert_eq!(
        f.run(&[
            "dns",
            "release",
            "app",
            "a1",
            "old.example.com",
            "--context",
            "second"
        ])
        .status
        .code(),
        Some(2)
    );
    let (_, line, _) = call(
        &[
            "dns",
            "release",
            "app",
            "a1",
            "old.example.com",
            "--delete-record",
            "-y",
        ],
        "",
        "{}",
    );
    assert_eq!(
        line,
        "DELETE /api/v1/applications/a1/dns/old.example.com?delete_record=true"
    );
}

/// Keys from the server are escaped like values, so they can't hold
/// escape codes or fake a row.
#[test]
fn server_keys_are_escaped() {
    let body = json!({"evil\u{1b}]0;x\u{7}": "x", "a\tb\nfake": "y"}).to_string();
    let (out, _, _) = call(&["notification", "get", "discord"], "", &body);
    let text = String::from_utf8(out.stdout).unwrap();
    assert!(!text.contains('\u{1b}'), "{text:?}");
    assert_eq!(text.lines().count(), 3, "{text:?}");
}

/// `.` and `..` never reach an API path, where a proxy could resolve them
/// to the resource above.
#[test]
fn dot_segments_are_refused_before_the_network() {
    let f = Fixture::new("http://127.0.0.1:1");
    for args in [
        &["dns", "release", "app", "abc123", "..", "--yes"][..],
        &["project", "environments", "delete", "abc123", "..", "--yes"],
        &["project", "environments", "get", "abc123", "."],
        &["shared-env", "environment", "list", "abc123", ".."],
    ] {
        let mut args = args.to_vec();
        args.extend(["--context", "second"]);
        let out = f.run(&args);
        assert_eq!(
            out.status.code(),
            Some(3),
            "{args:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        assert!(
            String::from_utf8_lossy(&out.stderr).contains("isn't a valid name here"),
            "{args:?}"
        );
    }
}

/// Options that delete data ask first, so without a terminal they need
/// `--yes`; nothing is sent before that.
#[test]
fn destructive_options_need_yes() {
    let f = Fixture::new("http://127.0.0.1:1");
    for args in [
        &[
            "server",
            "docker-cleanup",
            "run",
            "s1",
            "--delete-unused-volumes",
        ][..],
        &[
            "database",
            "import",
            "start",
            "d1",
            "--upload-id",
            "u1",
            "--replace-existing",
        ],
    ] {
        let mut args = args.to_vec();
        args.extend(["--context", "second"]);
        let out = f.run(&args);
        assert_eq!(
            out.status.code(),
            Some(2),
            "{args:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        assert!(
            String::from_utf8_lossy(&out.stderr).contains("--yes"),
            "{args:?}"
        );
    }
}

/// A usage error names the command it is about and shows that command's
/// usage line, and only a value the CLI would ask for says "can't ask".
#[test]
fn usage_errors_name_their_command() {
    let f = Fixture::new("http://127.0.0.1:1");
    let out = f.run(&["project", "delete", "p1", "--context", "second"]);
    let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
    assert_eq!(out.status.code(), Some(2));
    assert!(
        stderr.contains("needs --yes when it can't ask for it"),
        "{stderr}"
    );
    assert!(stderr.contains("Usage: coolify project delete"), "{stderr}");

    let out = f.run(&["github", "update", "5", "--context", "second"]);
    let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
    assert_eq!(out.status.code(), Some(2));
    assert!(
        stderr.contains("`coolify github update` needs a value to change\n"),
        "{stderr}"
    );
    assert!(stderr.contains("Usage: coolify github update"), "{stderr}");
}

/// With `--format json`, a warning is `{"warning":…}` on stderr, so it
/// can't be taken for the error of a command that worked.
#[test]
fn json_warnings_are_not_errors() {
    let f = Fixture::new("http://127.0.0.1:1");
    let args = [
        "context",
        "update",
        "first",
        "--url",
        "http://203.0.113.7",
        "--insecure",
        "--format",
        "json",
    ];
    let out = f.run(&args);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let stderr = String::from_utf8_lossy(&out.stderr);
    let line: Value = serde_json::from_str(stderr.lines().next().unwrap_or_default()).unwrap();
    assert!(line["warning"]["message"].is_string(), "{stderr}");
    assert!(line.get("error").is_none(), "{stderr}");
}

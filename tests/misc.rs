//! `notification`, `settings`, `audit`, `mcp`, `vulnerabilities`, and `dns`.
mod common;

use common::{Fixture, response, serve_body};
use serde_json::{Value, json};
use std::process::Output;

fn call(args: &[&str], stdin: &str, body: &str) -> (Output, String, String) {
    let (out, line, sent) = common::exchange(args, stdin, "200 OK", body);
    assert!(
        out.status.success(),
        "{args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    (out, line.trim_end_matches(" HTTP/1.1").to_owned(), sent)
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
    // ntfy (Coolify v4.8): the password and the token are secrets.
    let (out, line, _) = call(
        &["notification", "get", "ntfy"],
        "",
        r#"{"ntfy_enabled":true,"ntfy_username":"me","ntfy_password":"pw","ntfy_token":"tk"}"#,
    );
    assert_eq!(line, "GET /api/v1/notifications/ntfy");
    let text = String::from_utf8(out.stdout).unwrap();
    assert!(text.contains("ntfy_username\tme"), "{text}");
    assert!(!text.contains("pw") && !text.contains("tk"), "{text}");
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
    let status = r#"{"default_address":"203.0.113.5","hostnames":[{"hostname":"shop.example.com",
        "providers":[{"integration_token_name":"cf","zone":"example.com"}],
        "records":[{"type":"A","address":"203.0.113.5","owned":true}]}]}"#;
    let (out, line, _) = call(&["dns", "get", "service", "v1"], "", status);
    assert_eq!(line, "GET /api/v1/services/v1/dns");
    assert_eq!(
        String::from_utf8(out.stdout).unwrap(),
        "HOSTNAME\tPROVIDER\tRECORDS\nshop.example.com\tcf (example.com)\tA 203.0.113.5\n"
    );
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
        "--token",
        "t",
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

/// Result lines and printed UUIDs hold server text; escape codes in it
/// never reach the output raw.
#[test]
fn result_lines_escape_server_text() {
    let evil = "abc\u{1b}]0;TITLE\u{7}\u{1b}[2J";
    let (out, _, _) = call(
        &["project", "create", "--name", "x"],
        "",
        &json!({ "uuid": evil }).to_string(),
    );
    let text = String::from_utf8(out.stdout).unwrap();
    assert!(
        !text.contains('\u{1b}') && !text.contains('\u{7}'),
        "{text:?}"
    );
    assert!(text.contains("abc\\u{1b}]0;TITLE"), "{text:?}");

    let tags = json!([{ "uuid": "t1", "name": format!("web{evil}") }]).to_string();
    let (url, server) = common::serve_requests(
        vec![
            (
                "GET /api/v1/applications/a1/tags",
                response("200 OK", tags.as_bytes()),
            ),
            (
                "DELETE /api/v1/applications/a1/tags/t1",
                response("200 OK", b"{}"),
            ),
        ],
        2,
    );
    let out = Fixture::new(&url).run(&["app", "tag", "remove", "a1", "t1", "--context", "second"]);
    server.join().unwrap();
    let text = String::from_utf8(out.stdout).unwrap();
    assert!(text.starts_with("Removed tag web"), "{text:?}");
    assert!(!text.contains('\u{1b}'), "{text:?}");
}

/// `coolify api` hides the values of variables too, not only keys with a
/// secret name.
#[test]
fn api_hides_variable_values() {
    let body = r#"[{"key":"A","value":"plain","real_value":"plain"},{"name":"n","value":"kept"}]"#;
    let (out, _, _) = call(&["api", "/applications/a1/envs"], "", body);
    assert_eq!(
        String::from_utf8(out.stdout).unwrap().trim(),
        r#"[{"key":"A","real_value":"********","value":"********"},{"name":"n","value":"kept"}]"#
    );
}

/// A saved http:// context for a remote host still works, but every
/// command warns that the token goes out unencrypted.
#[test]
fn saved_plain_http_contexts_warn() {
    let (url, server) = serve_body(response("200 OK", b"[]"));
    // An IPv4-mapped address reaches the local server but isn't loopback
    // for the CLI.
    let port = url.rsplit(':').next().unwrap();
    let f = Fixture::new(&format!("http://[::ffff:127.0.0.1]:{port}"));
    let out = f.run(&["server", "list", "--context", "second"]);
    let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
    if out.status.success() {
        server.join().unwrap();
    }
    assert!(
        stderr.contains("sends its token over plain HTTP"),
        "{stderr}"
    );
}

/// Defaults that Coolify would choose the destructive way are always sent.
#[test]
fn destructive_defaults_are_sent_explicitly() {
    let (_, line, _) = call(
        &["dns", "release", "app", "a1", "old.example.com", "-y"],
        "",
        "{}",
    );
    assert_eq!(
        line,
        "DELETE /api/v1/applications/a1/dns/old.example.com?delete_record=false"
    );
    let (_, _, sent) = call(&["server", "docker-cleanup", "run", "s1"], "", "{}");
    assert_eq!(
        serde_json::from_str::<Value>(&sent).unwrap(),
        json!({"delete_unused_volumes": false, "delete_unused_networks": false})
    );
    // An unknown email setting would be dropped by Coolify with a 200.
    let f = Fixture::new("http://127.0.0.1:1");
    let out = f.run(&[
        "settings",
        "email",
        "update",
        "--json",
        r#"{"smtp_hots":"x"}"#,
        "--context",
        "second",
    ]);
    assert_eq!(out.status.code(), Some(3));
    assert!(String::from_utf8_lossy(&out.stderr).contains("smtp_hots isn't an email setting."));
}

/// Small input habits that should just work: a repeated flag, a format
/// in capitals, and a `COOLIFY_URL` without a scheme or with a pasted API
/// path.
#[test]
fn forgiving_input() {
    let f = Fixture::new("http://127.0.0.1:1");
    let out = f.run(&["-vvv", "version", "--format", "JSON", "--format", "json"]);
    assert_eq!(
        String::from_utf8(out.stdout).unwrap().trim(),
        format!(r#"{{"version":"{}"}}"#, env!("CARGO_PKG_VERSION"))
    );

    // Repeated list flags still add up.
    let (_, _, sent) = call(&["api", "/x", "-F", "a=1", "-F", "b=2"], "", "{}");
    assert_eq!(
        serde_json::from_str::<Value>(&sent).unwrap(),
        json!({"a": 1, "b": 2})
    );

    let (url, server) = serve_body(response("200 OK", b"[]"));
    let address = format!("{url}/api/v1/");
    let out = f.run_with_env(
        &["server", "list"],
        &[("COOLIFY_URL", &address), ("COOLIFY_TOKEN", "t")],
    );
    let (head, _) = server.join().unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(head[0], "GET /api/v1/servers HTTP/1.1");

    // No scheme means https, as in `context add`: a network error for a
    // host that doesn't exist, not a config error.
    let out = f.run_with_env(
        &["server", "list"],
        &[("COOLIFY_URL", "nope.invalid"), ("COOLIFY_TOKEN", "t")],
    );
    assert_eq!(
        out.status.code(),
        Some(6),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
}

/// A 403 without a reason does not come from Coolify's API: the message
/// doesn't blame the token alone.
#[test]
fn a_403_without_a_reason_names_what_is_in_front() {
    let (out, _, _) = common::exchange(
        &["project", "environments", "get", "p1", "..hidden"],
        "",
        "403 Forbidden",
        "<html><body>403 Forbidden</body></html>",
    );
    assert_eq!(out.status.code(), Some(4));
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("refused the request (403) without a reason."),
        "{stderr}"
    );
    assert!(stderr.contains("web server or firewall"), "{stderr}");
    // With a reason from Coolify, the reason shows.
    let (out, _, _) = common::exchange(
        &["project", "list"],
        "",
        "403 Forbidden",
        r#"{"message":"Only the root team can do this."}"#,
    );
    assert!(
        String::from_utf8_lossy(&out.stderr)
            .contains("refused that (403): Only the root team can do this.")
    );
}

/// A command that the Coolify is too old for fails with "not found". The
/// CLI then reads the version once and says which version the command
/// needs. On a Coolify that is new enough, the error stays as it is.
#[test]
fn a_command_for_a_newer_coolify_says_which_version_it_needs() {
    let not_found = || response("404 Not Found", br#"{"message":"Not found."}"#);
    for (version, explained) in [("4.6.0", true), ("4.7.10", false)] {
        let version_answer: &'static [u8] = if explained { b"4.6.0" } else { b"4.7.10" };
        let (url, server) = common::serve_requests(
            vec![
                ("GET /api/v1/gitea-apps", not_found()),
                ("GET /api/v1/version", response("200 OK", version_answer)),
            ],
            2,
        );
        let out =
            Fixture::new(&url).run(&["gitea", "list", "--context", "second", "--format", "json"]);
        let requests = server.join().unwrap();
        assert_eq!(requests.len(), 2);
        let (kind, message) = common::json_error(&out);
        if explained {
            assert_eq!(out.status.code(), Some(1), "{version}");
            assert_eq!(kind, "api");
            assert!(
                message.starts_with("`coolify gitea list` needs Coolify v4.7.0 or newer; ")
                    && message.ends_with(" runs v4.6.0."),
                "{message}"
            );
        } else {
            assert_eq!(out.status.code(), Some(5), "{version}");
            assert_eq!(kind, "not_found");
        }
    }

    // A flag that an older Coolify refuses.
    let (url, server) = common::serve_requests(
        vec![
            (
                "PATCH /api/v1/team",
                response("422 Unprocessable Entity", br#"{"message":"Validation failed.","errors":{"scan_images_on_new_servers":["This field is not allowed."]}}"#),
            ),
            ("GET /api/v1/version", response("200 OK", b"4.5.3")),
        ],
        2,
    );
    let out = Fixture::new(&url).run(&[
        "teams",
        "update",
        "--scan-images-on-new-servers",
        "--context",
        "second",
    ]);
    server.join().unwrap();
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("--scan-images-on-new-servers needs Coolify v4.7.0 or newer"),
        "{stderr}"
    );
    assert!(stderr.contains("runs v4.5.3"), "{stderr}");

    // A command that every supported Coolify has asks for no version: a
    // second request would fail this server, which answers one.
    let (out, line, _) = common::exchange(
        &["project", "get", "p1p1p1p1p1p1p1p1p1p1p1p1"],
        "",
        "404 Not Found",
        r#"{"message":"Project not found."}"#,
    );
    assert_eq!(out.status.code(), Some(5));
    assert_eq!(
        line,
        "GET /api/v1/projects/p1p1p1p1p1p1p1p1p1p1p1p1 HTTP/1.1"
    );
}

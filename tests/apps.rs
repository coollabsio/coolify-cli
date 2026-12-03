mod common;

use common::Fixture;
use serde_json::{Value, json};
use std::process::Output;

const APP: &str = r#"{"uuid":"a1","name":"shop","status":"running:healthy","build_pack":"nixpacks",
    "fqdn":"https://shop.example.com","git_repository":"coollabsio/shop","manual_webhook_secret_github":"hook-secret"}"#;

fn call(args: &[&str], stdin: &str, status: &str, body: &str) -> (Output, String, String) {
    let (out, line, sent) = common::exchange(args, stdin, status, body);
    (out, line, sent)
}

fn text(out: &Output) -> String {
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout.clone()).unwrap()
}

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
fn list_and_get() {
    let (out, line, _) = call(
        &["app", "list", "--tag", "web & api"],
        "",
        "200 OK",
        &format!("[{APP}]"),
    );
    assert_eq!(
        line,
        "GET /api/v1/applications?tag=web%20%26%20api HTTP/1.1"
    );
    assert_eq!(
        text(&out),
        "UUID\tNAME\tSTATUS\tBUILD PACK\tDOMAINS\na1\tshop\trunning:healthy\tnixpacks\thttps://shop.example.com\n"
    );
    let (out, line, _) = call(
        &["application", "get", "a1", "--format", "json"],
        "",
        "200 OK",
        APP,
    );
    assert_eq!(line, "GET /api/v1/applications/a1 HTTP/1.1");
    let value: Value = serde_json::from_str(&text(&out)).unwrap();
    assert_eq!(value["manual_webhook_secret_github"], "********");
}

/// Coolify leaves commands out for a token without `read:sensitive`. Such
/// a field has no row; a field that is null has an empty one.
#[test]
fn get_has_no_row_for_a_field_that_was_not_sent() {
    let (out, _, _) = call(
        &["app", "get", "a1"],
        "",
        "200 OK",
        r#"{"uuid":"a1","name":"shop","build_command":null}"#,
    );
    let text = text(&out);
    assert!(
        text.starts_with("FIELD\tVALUE\nUUID\ta1\nName\tshop\n"),
        "{text}"
    );
    assert!(text.contains("\nBuild command\t\n"), "{text}");
    assert!(!text.contains("Start command"), "{text}");
}

#[test]
fn update_sends_flags_settings_and_extra_fields() {
    let (out, line, sent) = call(
        &[
            "app",
            "update",
            "a1",
            "--git-branch",
            "main",
            "--health-check-enabled",
            "--is-gzip-enabled=false",
            "--docker-images-to-keep",
            "3",
            "--compose-domain",
            "web=https://a.example.com,https://b.example.com",
            "--set",
            "limits_memory=512m",
            "--set",
            "health_check_retries=5",
            "--json",
            "-",
        ],
        r#"{"description":"from json","limits_memory":"1g"}"#,
        "200 OK",
        APP,
    );
    text(&out);
    assert_eq!(line, "PATCH /api/v1/applications/a1 HTTP/1.1");
    assert_eq!(
        serde_json::from_str::<Value>(&sent).unwrap(),
        json!({
            "git_branch": "main", "health_check_enabled": true, "is_gzip_enabled": false,
            "docker_images_to_keep": 3, "description": "from json", "limits_memory": "512m",
            "health_check_retries": 5,
            "docker_compose_domains": [{"name": "web", "domain": "https://a.example.com,https://b.example.com"}]
        })
    );
    fails_early(&["app", "update", "a1"], 2);
    // The commit, the Dockerfile path, and the kept repository
    // (coollabsio/coolify-cli#113, #97, and #108).
    let (_, _, sent) = call(
        &[
            "app",
            "update",
            "a1",
            "--git-commit-sha",
            "HEAD",
            "--dockerfile-location",
            "/api/Dockerfile",
            "--is-preserve-repository-enabled=false",
        ],
        "",
        "200 OK",
        APP,
    );
    assert_eq!(
        serde_json::from_str::<Value>(&sent).unwrap(),
        json!({"git_commit_sha": "HEAD", "dockerfile_location": "/api/Dockerfile",
            "is_preserve_repository_enabled": false})
    );
    fails_early(
        &[
            "app",
            "update",
            "a1",
            "--domains",
            "x",
            "--compose-domain",
            "web=y",
        ],
        2,
    );
    fails_early(&["app", "update", "a1", "--compose-domain", "no-equals"], 3);
}

#[test]
fn delete_asks_and_sends_the_options() {
    fails_early(&["app", "delete", "a1"], 2);
    let (out, line, _) = call(
        &[
            "app",
            "delete",
            "a1",
            "-f",
            "--keep-volumes",
            "--delete-backups",
        ],
        "",
        "200 OK",
        r#"{"message":"Application deleted."}"#,
    );
    assert_eq!(text(&out), "Deleted application a1.\n");
    assert_eq!(
        line,
        "DELETE /api/v1/applications/a1?delete_volumes=false&delete_backups=true HTTP/1.1"
    );
}

#[test]
fn deploy_stop_and_logs() {
    let deployed = r#"{"message":"Deployment request queued.","deployment_uuid":"dep1"}"#;
    let (out, line, sent) = call(&["app", "deploy", "a1", "--force"], "", "200 OK", deployed);
    assert_eq!(
        line,
        "POST /api/v1/applications/a1/start?force=true HTTP/1.1"
    );
    assert_eq!(sent, "");
    assert_eq!(text(&out), "Deploying application a1.\ndep1\n");
    let (out, line, _) = call(&["app", "restart", "a1"], "", "200 OK", deployed);
    assert_eq!(line, "POST /api/v1/applications/a1/restart HTTP/1.1");
    text(&out);
    let (out, line, _) = call(
        &["app", "stop", "a1", "--no-docker-cleanup"],
        "",
        "200 OK",
        r#"{"message":"ok"}"#,
    );
    assert_eq!(
        line,
        "POST /api/v1/applications/a1/stop?docker_cleanup=false HTTP/1.1"
    );
    text(&out);

    let logs = r#"{"logs":"line one\nline two\u001b[31m red"}"#;
    let (out, line, _) = call(
        &[
            "app",
            "logs",
            "a1",
            "-n",
            "all",
            "--show-timestamps",
            "--service",
            "web app",
        ],
        "",
        "200 OK",
        logs,
    );
    assert_eq!(
        line,
        "GET /api/v1/applications/a1/logs?lines=all&show_timestamps=true&service_name=web%20app HTTP/1.1"
    );
    // The color escape of the log is not printed, also on a pipe.
    assert_eq!(text(&out), "line one\nline two red\n");
    // JSON has the log as it is.
    let (out, _, _) = call(
        &["app", "logs", "a1", "--format", "json"],
        "",
        "200 OK",
        logs,
    );
    let json: serde_json::Value = serde_json::from_str(&text(&out)).unwrap();
    assert_eq!(json["logs"], "line one\nline two\u{1b}[31m red");
    fails_early(&["app", "logs", "a1", "-n", "lots"], 2);
}

#[test]
fn move_migrate_clone_rollback_and_destinations() {
    let (out, line, sent) = call(
        &["app", "move", "a1", "--environment-uuid", "e2"],
        "",
        "200 OK",
        "{}",
    );
    text(&out);
    assert_eq!(line, "POST /api/v1/applications/a1/move HTTP/1.1");
    assert_eq!(sent, r#"{"environment_uuid":"e2"}"#);

    fails_early(&["app", "migrate", "a1", "--destination", "d2"], 2);
    let (out, line, sent) = call(
        &[
            "app",
            "migrate",
            "a1",
            "--destination",
            "d2",
            "--migrate-volumes",
            "-y",
        ],
        "",
        "200 OK",
        "{}",
    );
    text(&out);
    assert_eq!(line, "POST /api/v1/applications/a1/migrate HTTP/1.1");
    assert_eq!(
        serde_json::from_str::<Value>(&sent).unwrap(),
        json!({"destination_uuid": "d2", "migrate_volumes": true})
    );

    let (out, line, sent) = call(
        &[
            "app",
            "clone",
            "a1",
            "--destination",
            "d2",
            "--name",
            "copy",
        ],
        "",
        "201 Created",
        r#"{"uuid":"a2"}"#,
    );
    assert_eq!(text(&out), "Copied application a1.\na2\n");
    assert_eq!(line, "POST /api/v1/applications/a1/clone HTTP/1.1");
    assert_eq!(
        serde_json::from_str::<Value>(&sent).unwrap(),
        json!({"destination_uuid": "d2", "name": "copy"})
    );

    let images = r#"{"current":"abc","images":[{"tag":"abc","created_at":"2026-11-30","is_current":true,"source":"local"}]}"#;
    let (out, line, _) = call(&["app", "rollback", "images", "a1"], "", "200 OK", images);
    assert_eq!(line, "GET /api/v1/applications/a1/rollback-images HTTP/1.1");
    assert_eq!(
        text(&out),
        "TAG\tSOURCE\tCURRENT\tCREATED\nabc\tlocal\ttrue\t2026-11-30\n"
    );
    let (out, _, sent) = call(
        &["app", "rollback", "run", "a1", "--commit", "abc"],
        "",
        "200 OK",
        r#"{"deployment_uuid":"dep2"}"#,
    );
    assert_eq!(text(&out), "Rolling application a1 back to abc.\ndep2\n");
    assert_eq!(sent, r#"{"commit":"abc"}"#);

    let (out, line, sent) = call(
        &["app", "destinations", "add", "a1", "--destination", "d3"],
        "",
        "201 Created",
        "{}",
    );
    text(&out);
    assert_eq!(line, "POST /api/v1/applications/a1/destinations HTTP/1.1");
    assert_eq!(sent, r#"{"destination_uuid":"d3"}"#);
    fails_early(&["app", "destinations", "remove", "a1", "d3"], 2);
    let (out, line, _) = call(
        &["app", "destinations", "remove", "a1", "d3", "--yes"],
        "",
        "200 OK",
        "{}",
    );
    text(&out);
    assert_eq!(
        line,
        "DELETE /api/v1/applications/a1/destinations/d3 HTTP/1.1"
    );
}

/// One destination only (Coolify v4.8).
#[test]
fn deploy_to_one_destination() {
    let (out, line, sent) = call(
        &["app", "destinations", "deploy", "a1", "d3", "--force"],
        "",
        "200 OK",
        r#"{"message":"Deployment request queued.","deployment_uuid":"dep3"}"#,
    );
    assert_eq!(
        text(&out),
        "Deploying application a1 to destination d3.\ndep3\n"
    );
    assert_eq!(
        line,
        "POST /api/v1/applications/a1/destinations/d3/deploy?force=true HTTP/1.1"
    );
    assert_eq!(sent, "");
}

/// Coolify takes the Dockerfile only base64-encoded.
#[test]
fn update_sends_the_dockerfile_base64_encoded() {
    let (out, _, sent) = call(
        &["app", "update", "a1", "--dockerfile", "FROM nginx:alpine\n"],
        "",
        "200 OK",
        "{}",
    );
    text(&out);
    let body: Value = serde_json::from_str(&sent).unwrap();
    assert_eq!(body["dockerfile"], "RlJPTSBuZ2lueDphbHBpbmUK");
}

/// `app logs` of an application that isn't running points at its build log.
#[test]
fn logs_of_a_stopped_app_point_at_the_build_log() {
    let said = r#"{"message":"Application is not running."}"#;
    let (out, _, _) = call(&["app", "logs", "a1"], "", "400 Bad Request", said);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.status.code(), Some(1), "{stderr}");
    assert!(
        stderr.contains("coolify app deployments logs a1"),
        "{stderr}"
    );
}

/// `--tail` is another name for `--lines`, as in `docker logs`.
#[test]
fn logs_take_tail() {
    let logs = r#"{"logs":"one"}"#;
    let (out, line, _) = call(&["app", "logs", "a1", "--tail", "5"], "", "200 OK", logs);
    assert!(out.status.success());
    assert_eq!(line, "GET /api/v1/applications/a1/logs?lines=5 HTTP/1.1");
}

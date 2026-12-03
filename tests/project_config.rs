//! `coolify config`: coolify.json (Coolify v4.8).
mod common;

use common::{Fixture, exchange, response, serve};
use serde_json::{Value, json};

fn stdout(out: &std::process::Output) -> String {
    String::from_utf8_lossy(&out.stdout).into_owned()
}

fn stderr(out: &std::process::Output) -> String {
    String::from_utf8_lossy(&out.stderr).into_owned()
}

#[test]
fn without_a_sub_command_it_prints_the_config_path() {
    let f = Fixture::new("http://127.0.0.1:1");
    let out = f.run(&["config"]);
    assert!(out.status.success(), "{}", stderr(&out));
    assert_eq!(stdout(&out), format!("{}\n", f.path.display()));
}

/// The export keeps the order of Coolify's keys, as a file in a repository
/// should, and writes `/` plain.
#[test]
fn export_is_the_file_of_coolify_indented() {
    let file = r#"{"version":1,"resources":{"web":{"image":"ghcr.io\/acme\/web","ports":[]}},"$schema":"x"}"#;
    let (out, line, _) = exchange(&["config", "export", "e1"], "", "200 OK", file);
    assert!(out.status.success(), "{}", stderr(&out));
    assert_eq!(line, "GET /api/v1/environments/e1/config/export HTTP/1.1");
    assert_eq!(
        stdout(&out),
        "{\n    \"version\": 1,\n    \"resources\": {\n        \"web\": {\n            \"image\": \"ghcr.io/acme/web\",\n            \"ports\": []\n        }\n    },\n    \"$schema\": \"x\"\n}\n"
    );

    // A control character that JSON keeps as it is gets a \u escape.
    let (out, _, _) = exchange(
        &["config", "export", "e1"],
        "",
        "200 OK",
        "{\"a\u{89}\":\"b\u{7f}\"}",
    );
    assert_eq!(stdout(&out), "{\n    \"a\\u0089\": \"b\\u007f\"\n}\n");

    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("coolify.json");
    let (out, _, _) = exchange(
        &["config", "export", "e1", "-o", path.to_str().unwrap()],
        "",
        "200 OK",
        file,
    );
    assert!(out.status.success(), "{}", stderr(&out));
    assert_eq!(stdout(&out), "");
    assert!(
        std::fs::read_to_string(&path)
            .unwrap()
            .contains("\"web\": {")
    );
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(&path).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
    }
}

#[test]
fn plan_shows_the_changes_and_fails_on_errors() {
    let plan = json!({
        "changes":[
            {"kind":"update","key":"web","path":"image","destructive":false,"secret":false,"from":"a","to":"b"},
            {"kind":"delete","key":"old-db","path":"","destructive":true,"secret":false,"from":null,"to":null}
        ],
        "errors":[{"path":"resources.api.ports.0","message":"Use a number."}],
        "warnings":["web has no health check."],
        "missing_required":{"web":["API_KEY","DB_URL"]},
        "destructive":true,"removes_all":false
    });
    let (out, line, body) = exchange(
        &["config", "plan", "e1", "-f", "-"],
        "{\"version\":1}\n",
        "200 OK",
        &plan.to_string(),
    );
    assert_eq!(line, "POST /api/v1/environments/e1/config/plan HTTP/1.1");
    let body: Value = serde_json::from_str(&body).unwrap();
    assert_eq!(body, json!({"file":"{\"version\":1}\n"}));
    assert_eq!(out.status.code(), Some(1), "{}", stderr(&out));
    assert_eq!(
        stdout(&out),
        "RESOURCE\tCHANGE\tSETTING\tDESTRUCTIVE\nweb\tupdate\timage\tno\nold-db\tdelete\t\tyes\n"
    );
    let text = stderr(&out);
    assert!(text.contains("Warning: web has no health check."), "{text}");
    assert!(
        text.contains("Missing required values of web: API_KEY, DB_URL"),
        "{text}"
    );
    assert!(
        text.contains("The file has 1 error:\n  resources.api.ports.0: Use a number."),
        "{text}"
    );

    // PHP sends an empty map as []; no changes and no errors is success.
    let empty = r#"{"changes":[],"errors":[],"warnings":[],"missing_required":[],"destructive":false,"removes_all":false}"#;
    let (out, _, _) = exchange(&["config", "plan", "e1", "-f", "-"], "{}", "200 OK", empty);
    assert!(out.status.success(), "{}", stderr(&out));
    assert_eq!(stdout(&out), "");
}

/// A file that Coolify can't read: the hint names each error.
#[test]
fn an_invalid_file_names_its_errors() {
    let answer = r#"{"message":"The file is not valid.","errors":[{"path":"version","message":"The version must be 1."}]}"#;
    let (out, _, _) = exchange(
        &["config", "plan", "e1", "-f", "-"],
        "{}",
        "422 Unprocessable Entity",
        answer,
    );
    assert_eq!(out.status.code(), Some(1));
    assert!(
        stderr(&out).contains("The version must be 1."),
        "{}",
        stderr(&out)
    );
}

/// Coolify answers a failed revision with 422: the CLI shows it, and
/// exits with 1 and the reason.
#[test]
fn a_failed_apply_shows_the_revision() {
    let revision = r#"{"uuid":"r1","trigger":"api","commit_sha":null,"file_hash":"h","status":"failed","error":"Server s9 is gone.","plan":null,"approved_at":null,"applied_at":null,"created_at":"2026-12-02"}"#;
    let (out, line, body) = exchange(
        &["config", "apply", "l1", "-f", "-"],
        "{}",
        "422 Unprocessable Entity",
        revision,
    );
    assert_eq!(line, "POST /api/v1/config/links/l1/apply HTTP/1.1");
    assert_eq!(body, r#"{"file":"{}"}"#);
    assert_eq!(out.status.code(), Some(1), "{}", stderr(&out));
    assert!(
        stdout(&out).starts_with("FIELD\tVALUE\nUUID\tr1\nSTATUS\tfailed\n"),
        "{}",
        stdout(&out)
    );
    let text = stderr(&out);
    assert!(text.contains("Revision r1 failed."), "{text}");
    assert!(text.contains("Server s9 is gone."), "{text}");

    // A git link takes no file: the request has no body.
    let waiting = r#"{"uuid":"r2","status":"waiting_approval","approved_at":null}"#;
    let (out, _, body) = exchange(
        &["config", "apply", "l1", "--format", "json"],
        "",
        "200 OK",
        waiting,
    );
    assert!(out.status.success(), "{}", stderr(&out));
    assert_eq!(body, "");
    let value: Value = serde_json::from_str(&stdout(&out)).unwrap();
    assert_eq!(value["status"], "waiting_approval");
}

#[test]
fn a_git_link_hides_its_webhook_secret() {
    let created = r#"{"uuid":"l1","mode":"git","project":"shop","environment":"production","environment_uuid":"e1",
        "repository":"acme/shop","branch":"main","file_path":null,"server_uuid":"s1","destination_uuid":null,
        "auto_apply":false,"suspended_at":null,"last_applied_revision_uuid":null,"created_at":"2026-12-02",
        "webhook_secret":"whsec","webhook_urls":{"github":"https://c.example/webhooks/source/github/events/manual"}}"#;
    let args = [
        "config",
        "link",
        "create",
        "--project",
        "shop",
        "--environment",
        "production",
        "--mode",
        "git",
        "--repository",
        "acme/shop",
        "--branch",
        "main",
        "--source-type",
        "github_app",
        "--source-uuid",
        "g1",
        "--server-uuid",
        "s1",
        "--auto-apply=false",
    ];
    let (out, line, body) = exchange(&args, "", "201 Created", created);
    assert!(out.status.success(), "{}", stderr(&out));
    assert_eq!(line, "POST /api/v1/config/links HTTP/1.1");
    let body: Value = serde_json::from_str(&body).unwrap();
    assert_eq!(
        body,
        json!({"project":"shop","environment":"production","mode":"git","auto_apply":false,
            "repository":"acme/shop","branch":"main","source_type":"github_app","source_uuid":"g1",
            "server_uuid":"s1"})
    );
    let text = stdout(&out);
    assert!(text.contains("WEBHOOK SECRET\t********\n"), "{text}");
    assert!(!text.contains("whsec"), "{text}");
    assert!(
        text.contains("GITHUB WEBHOOK\thttps://c.example/webhooks/source/github/events/manual\n"),
        "{text}"
    );
    // A field that Coolify didn't send has no row.
    assert!(!text.contains("GITLAB WEBHOOK"), "{text}");

    let mut shown = args.to_vec();
    shown.push("--show-sensitive");
    let (out, _, _) = exchange(&shown, "", "201 Created", created);
    assert!(stdout(&out).contains("WEBHOOK SECRET\twhsec\n"));
}

#[test]
fn approve_asks_before_it_deletes_data() {
    let f = Fixture::new("http://127.0.0.1:1");
    let out = f.run(&["config", "approve", "r1", "--delete-data", "old-db"]);
    assert_eq!(out.status.code(), Some(2), "{}", stderr(&out));
    assert!(stderr(&out).contains("--yes"), "{}", stderr(&out));

    let applied =
        r#"{"uuid":"r1","status":"applied","approved_at":"2026-12-02","applied_at":"2026-12-02"}"#;
    let (out, line, body) = exchange(
        &[
            "config",
            "approve",
            "r1",
            "--delete-data",
            "old-db,cache",
            "--force",
        ],
        "",
        "200 OK",
        applied,
    );
    assert!(out.status.success(), "{}", stderr(&out));
    assert_eq!(line, "POST /api/v1/config/revisions/r1/approve HTTP/1.1");
    let body: Value = serde_json::from_str(&body).unwrap();
    assert_eq!(body, json!({"delete_data":["old-db","cache"]}));

    // Without --delete-data nothing is deleted, and nothing is asked.
    let (out, _, body) = exchange(&["config", "approve", "r1"], "", "200 OK", applied);
    assert!(out.status.success(), "{}", stderr(&out));
    assert_eq!(body, "");
}

#[test]
fn resume_shows_the_plan_until_it_is_confirmed() {
    let (url, head) = serve(response(
        "200 OK",
        br#"{"changes":[],"errors":[],"warnings":[],"missing_required":[],"destructive":false,"removes_all":false}"#,
    ));
    let f = Fixture::new(&url);
    let out = f.run(&["config", "resume", "l1", "--context", "second"]);
    assert!(out.status.success(), "{}", stderr(&out));
    assert_eq!(
        head.join().unwrap()[0],
        "POST /api/v1/config/links/l1/resume HTTP/1.1"
    );

    let resumed = r#"{"link":{"uuid":"l1","mode":"api"},"revision":{"uuid":"r3","status":"failed","error":"No file."}}"#;
    let (out, line, _) = exchange(
        &["config", "resume", "l1", "--confirm", "--format", "json"],
        "",
        "200 OK",
        resumed,
    );
    assert_eq!(
        line,
        "POST /api/v1/config/links/l1/resume?confirm=1 HTTP/1.1"
    );
    // The answer, and exit 1 for the failed revision.
    assert_eq!(out.status.code(), Some(1), "{}", stderr(&out));
    let value: Value = serde_json::from_str(&stdout(&out)).unwrap();
    assert_eq!(value["revision"]["uuid"], "r3");
}

#[test]
fn link_update_needs_a_change() {
    let f = Fixture::new("http://127.0.0.1:1");
    for args in [
        &["config", "link", "update", "l1"][..],
        &["config", "link", "update", "l1", "--destination-uuid", "d1"],
    ] {
        let out = f.run(args);
        assert_eq!(out.status.code(), Some(2), "{args:?}");
    }
    let (out, line, body) = exchange(
        &["config", "link", "update", "l1", "--auto-apply"],
        "",
        "200 OK",
        r#"{"uuid":"l1","auto_apply":true}"#,
    );
    assert!(out.status.success(), "{}", stderr(&out));
    assert_eq!(line, "PATCH /api/v1/config/links/l1 HTTP/1.1");
    assert_eq!(body, r#"{"auto_apply":true}"#);
}

#[test]
fn export_of_one_application() {
    let (out, line, _) = exchange(
        &["config", "export", "--app", "a1"],
        "",
        "200 OK",
        r#"{"version":1}"#,
    );
    assert!(out.status.success(), "{}", stderr(&out));
    assert_eq!(line, "GET /api/v1/applications/a1/config/export HTTP/1.1");
    assert_eq!(stdout(&out), "{\n    \"version\": 1\n}\n");

    // One of the two, not both.
    let f = Fixture::new("http://127.0.0.1:1");
    for args in [
        &["config", "export"][..],
        &["config", "export", "e1", "--app", "a1"],
    ] {
        assert_eq!(f.run(args).status.code(), Some(2), "{args:?}");
    }
}

const FROM_GIT: &[&str] = &[
    "e1",
    "--repository",
    "https://github.com/acme/shop",
    "--branch",
    "main",
    "--source-type",
    "public",
    "--server-uuid",
    "s1",
];

#[test]
fn template_plan_shows_the_commit_to_create_from() {
    let plan = json!({
        "changes":[{"kind":"create","key":"web","path":"","destructive":false,"secret":false,"from":null,"to":null}],
        "errors":[],"warnings":[],"missing_required":[],"destructive":false,"removes_all":false,
        "commit":"0123456789abcdef0123456789abcdef01234567"
    });
    let mut args = vec!["config", "template", "plan"];
    args.extend(FROM_GIT);
    let (out, line, body) = exchange(&args, "", "200 OK", &plan.to_string());
    assert!(out.status.success(), "{}", stderr(&out));
    assert_eq!(
        line,
        "POST /api/v1/environments/e1/config/template/plan HTTP/1.1"
    );
    let body: Value = serde_json::from_str(&body).unwrap();
    assert_eq!(
        body,
        json!({"repository":"https://github.com/acme/shop","branch":"main",
            "source_type":"public","server_uuid":"s1"})
    );
    assert_eq!(
        stdout(&out),
        "RESOURCE\tCHANGE\tSETTING\tDESTRUCTIVE\nweb\tcreate\t\tno\n"
    );
    assert!(
        stderr(&out).contains("--commit 0123456789abcdef0123456789abcdef01234567"),
        "{}",
        stderr(&out)
    );

    // A file that Coolify can't read is 422, with its errors.
    let answer = r#"{"message":"The file is not valid.","errors":[{"path":"resources.web.image","message":"An image is required."}]}"#;
    let (out, _, _) = exchange(&args, "", "422 Unprocessable Entity", answer);
    assert_eq!(out.status.code(), Some(1));
    assert!(
        stderr(&out).contains("An image is required."),
        "{}",
        stderr(&out)
    );
}

#[test]
fn template_create_lists_the_new_resources() {
    let created = r#"{"resources":[{"uuid":"a9","type":"application","name":"web"},{"uuid":"d9","type":"database","name":"db"}]}"#;
    let mut args = vec!["config", "template", "create"];
    args.extend(FROM_GIT);
    args.extend(["--commit", "0123456789ABCDEF0123456789ABCDEF01234567"]);
    let (out, line, body) = exchange(&args, "", "201 Created", created);
    assert!(out.status.success(), "{}", stderr(&out));
    assert_eq!(
        line,
        "POST /api/v1/environments/e1/config/template HTTP/1.1"
    );
    let body: Value = serde_json::from_str(&body).unwrap();
    assert_eq!(body["commit"], "0123456789abcdef0123456789abcdef01234567");
    assert_eq!(
        stdout(&out),
        "UUID\tTYPE\tNAME\na9\tapplication\tweb\nd9\tdatabase\tdb\n"
    );

    // A short commit is an error before any request.
    let f = Fixture::new("http://127.0.0.1:1");
    let mut short = args[..args.len() - 1].to_vec();
    short.push("abc123");
    assert_eq!(f.run(&short).status.code(), Some(2));
}

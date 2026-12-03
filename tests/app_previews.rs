mod common;

use common::Fixture;
use serde_json::{Value, json};
use std::process::Output;

fn call(args: &[&str], status: &str, body: &str) -> (Output, String, String) {
    let (out, line, sent) = common::exchange(args, "", status, body);
    assert!(
        out.status.success(),
        "{args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    (out, line.trim_end_matches(" HTTP/1.1").to_owned(), sent)
}

#[test]
fn preview_list_and_create() {
    let list = r#"[{"uuid":"p1","pull_request_id":12,"status":"running","domains":"https://pr-12.example.com","git_type":"github","pull_request_html_url":"https://github.com/o/r/pull/12"}]"#;
    let (out, line, _) = call(&["app", "previews", "list", "a1"], "200 OK", list);
    assert_eq!(line, "GET /api/v1/applications/a1/previews");
    assert_eq!(
        String::from_utf8(out.stdout).unwrap(),
        "PR\tSTATUS\tDOMAINS\tGIT\tURL\tUUID\n12\trunning\thttps://pr-12.example.com\tgithub\thttps://github.com/o/r/pull/12\tp1\n"
    );
    let (_, line, _) = call(
        &["app", "preview", "get", "a1", "12"],
        "200 OK",
        &list[1..list.len() - 1],
    );
    assert_eq!(line, "GET /api/v1/applications/a1/previews/12");

    let (out, line, sent) = call(
        &[
            "app",
            "previews",
            "create",
            "a1",
            "12",
            "--git-type",
            "github",
            "--force",
            "--no-deploy",
        ],
        "201 Created",
        r#"{"message":"ok","deployment_uuid":"d1"}"#,
    );
    assert_eq!(line, "POST /api/v1/applications/a1/previews");
    assert_eq!(
        serde_json::from_str::<Value>(&sent).unwrap(),
        json!({"pull_request_id": 12, "git_type": "github", "force": true, "instant_deploy": false})
    );
    assert_eq!(
        String::from_utf8(out.stdout).unwrap(),
        "Created the preview of pull request 12.\nd1\n"
    );
}

#[test]
fn preview_changes() {
    let (_, line, sent) = call(
        &[
            "app",
            "previews",
            "update",
            "a1",
            "12",
            "--compose-domain",
            "web=https://pr.example.com",
            "--force-domain-override",
        ],
        "200 OK",
        "{}",
    );
    assert_eq!(line, "PATCH /api/v1/applications/a1/previews/12");
    assert_eq!(
        serde_json::from_str::<Value>(&sent).unwrap(),
        json!({"docker_compose_domains": [{"name": "web", "domain": "https://pr.example.com"}], "force_domain_override": true})
    );
    let (_, line, _) = call(
        &["app", "previews", "delete", "a1", "12", "--force"],
        "200 OK",
        "{}",
    );
    assert_eq!(line, "DELETE /api/v1/applications/a1/previews/12");
    let (out, line, _) = call(
        &["app", "previews", "logs", "a1", "12", "-n", "-1"],
        "200 OK",
        r#"{"logs":"ready\n"}"#,
    );
    assert_eq!(
        line,
        "GET /api/v1/applications/a1/previews/12/logs?lines=-1"
    );
    assert_eq!(String::from_utf8(out.stdout).unwrap(), "ready\n");

    let f = Fixture::new("http://127.0.0.1:1");
    for args in [
        &[
            "app",
            "previews",
            "update",
            "a1",
            "12",
            "--context",
            "second",
        ][..],
        &[
            "app",
            "previews",
            "delete",
            "a1",
            "12",
            "--context",
            "second",
        ],
        &[
            "app",
            "previews",
            "get",
            "a1",
            "twelve",
            "--context",
            "second",
        ],
    ] {
        assert_eq!(f.run(args).status.code(), Some(2), "{args:?}");
    }
}

/// A fork pull request waits for approval of the commit that was
/// reviewed (Coolify v4.8).
#[test]
fn a_reviewed_commit_is_approved() {
    let sha = "0123456789ABCDEF0123456789abcdef01234567";
    let (out, line, sent) = call(
        &["app", "previews", "approve", "a1", "12", "--commit", sha],
        "200 OK",
        r#"{"message":"Commit approved.","deployment_uuid":"d9"}"#,
    );
    assert_eq!(line, "POST /api/v1/applications/a1/previews/12/approve");
    assert_eq!(
        serde_json::from_str::<Value>(&sent).unwrap(),
        json!({"commit": sha.to_ascii_lowercase()})
    );
    assert_eq!(
        String::from_utf8(out.stdout).unwrap(),
        "Approved commit 0123456 of pull request 12.\nd9\n"
    );

    // Only a full SHA, and never without one: no guess at what was reviewed.
    let f = Fixture::new("http://127.0.0.1:1");
    for args in [
        &["app", "previews", "approve", "a1", "12"][..],
        &[
            "app", "previews", "approve", "a1", "12", "--commit", "0123456",
        ],
    ] {
        assert_eq!(f.run(args).status.code(), Some(2), "{args:?}");
    }

    // `get` shows the commit that waits.
    let preview = json!({"uuid":"p1","pull_request_id":12,"status":"queued",
        "approval_status":"waiting_for_approval","pending_approval_commit":sha,"approved_commit":null});
    let (out, _, _) = call(
        &["app", "previews", "get", "a1", "12"],
        "200 OK",
        &preview.to_string(),
    );
    let text = String::from_utf8(out.stdout).unwrap();
    assert!(text.contains(&format!("PENDING COMMIT\t{sha}\n")), "{text}");
    assert!(text.contains("APPROVAL\twaiting_for_approval\n"), "{text}");
}

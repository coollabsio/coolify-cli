//! `metrics` and `traffic` (Coolify v4.8), and the lists that v4.8 sends
//! without the object around them.
mod common;

use common::exchange;

fn stdout(out: &std::process::Output) -> String {
    String::from_utf8(out.stdout.clone()).unwrap()
}

/// Coolify v4.8 sends these lists without the object around them.
#[test]
fn lists_without_a_wrapper_are_read() {
    let events = r#"[{"id":1,"event":"project.created","source":"api","action":"created","level":"info","created_at":"2026-12-01"}]"#;
    let (out, line, _) = exchange(&["audit", "list"], "", "200 OK", events);
    assert!(out.status.success(), "{:?}", out.stderr);
    assert_eq!(line, "GET /api/v1/audit-events HTTP/1.1");
    assert!(stdout(&out).contains("project.created"), "{}", stdout(&out));

    let resources = r#"[{"uuid":"a1","name":"shop","type":"application","security":{"label":"OK","problem_count":0}}]"#;
    let (out, _, _) = exchange(&["vulnerabilities", "list"], "", "200 OK", resources);
    assert!(out.status.success(), "{:?}", out.stderr);
    assert!(
        stdout(&out).contains("\nshop\t") || stdout(&out).contains("a1\tshop"),
        "{}",
        stdout(&out)
    );

    let runs = r#"[{"uuid":"r1","filename":"/backups/db.dmp","size":10,"status":"success","created_at":"2026-12-01"}]"#;
    let (out, line, _) = exchange(
        &["database", "backup", "executions", "d1", "b1"],
        "",
        "200 OK",
        runs,
    );
    assert!(out.status.success(), "{:?}", out.stderr);
    assert_eq!(
        line,
        "GET /api/v1/databases/d1/backups/b1/executions HTTP/1.1"
    );
    assert!(stdout(&out).contains("r1"), "{}", stdout(&out));
}

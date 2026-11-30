//! `resource` and `teams`.
mod common;

use common::{Fixture, response, serve_body};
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

#[test]
fn resources_and_teams() {
    let (out, line, _) = call(
        &["resources", "list"],
        "",
        "200 OK",
        r#"[{"uuid":"a1","name":"shop","type":"application","status":"running"}]"#,
    );
    assert_eq!(line, "GET /api/v1/resources");
    assert_eq!(
        ok(&out),
        "UUID\tNAME\tTYPE\tSTATUS\na1\tshop\tapplication\trunning\n"
    );
    let (out, line, _) = call(
        &["team", "list"],
        "",
        "200 OK",
        r#"[{"id":0,"name":"Root Team","description":null,"personal_team":true}]"#,
    );
    assert_eq!(line, "GET /api/v1/teams");
    assert_eq!(
        ok(&out),
        "ID\tNAME\tDESCRIPTION\tPERSONAL\n0\tRoot Team\t\ttrue\n"
    );
    for (args, expected) in [
        (&["teams", "get", "3"][..], "GET /api/v1/teams/3"),
        (&["teams", "current"], "GET /api/v1/team"),
    ] {
        let (out, line, _) = call(args, "", "200 OK", r#"{"id":3,"name":"Ops"}"#);
        ok(&out);
        assert_eq!(line, expected);
    }
    for (args, expected) in [
        (
            &["teams", "members", "list"][..],
            "GET /api/v1/team/members",
        ),
        (
            &["teams", "member", "list", "3"],
            "GET /api/v1/teams/3/members",
        ),
    ] {
        let (out, line, _) = call(args, "", "200 OK", "[]");
        ok(&out);
        assert_eq!(line, expected);
    }
    let (out, line, sent) = call(
        &["teams", "update", "--build-server-fallback=false"],
        "",
        "200 OK",
        "{}",
    );
    ok(&out);
    assert_eq!(line, "PATCH /api/v1/team");
    assert_eq!(sent, r#"{"is_build_server_fallback_enabled":false}"#);
}

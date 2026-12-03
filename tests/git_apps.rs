//! `github`, `gitlab`, `gitea`, and `tag`.
mod common;

use common::{Fixture, response, serve_body, serve_requests};
use serde_json::{Value, json};
use std::process::Output;

const APPS: &str = r#"[{"id":5,"uuid":"g5","name":"acme","organization":"acme","app_id":123,"is_system_wide":false}]"#;

fn run(url: &str, args: &[&str], stdin: &str) -> Output {
    let f = Fixture::new(url);
    let mut args = args.to_vec();
    args.extend(["--context", "second"]);
    f.run_with_stdin(&args, &[], stdin)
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
fn github_apps() {
    let (url, server) = serve_body(response("200 OK", APPS.as_bytes()));
    assert_eq!(
        ok(&run(&url, &["gh", "list"], "")),
        "ID\tUUID\tNAME\tORGANIZATION\tAPP ID\tSYSTEM WIDE\n5\tg5\tacme\tacme\t123\tfalse\n"
    );
    server.join().unwrap();

    assert_eq!(
        run(
            "http://127.0.0.1:1",
            &["github", "create", "--name", "x"],
            ""
        )
        .status
        .code(),
        Some(2)
    );
    let (url, server) = serve_body(response("201 Created", br#"{"uuid":"g6"}"#));
    let out = run(
        &url,
        &[
            "github",
            "create",
            "--name",
            "acme",
            "--html-url",
            "https://github.com",
            "--app-id",
            "123",
            "--installation-id",
            "456",
            "--client-id",
            "Iv1",
            "--client-secret",
            "-",
            "--webhook-secret",
            "wh",
            "--private-key-uuid",
            "k1",
        ],
        "cs-secret\n",
    );
    assert_eq!(ok(&out), "Added the GitHub App.\ng6\n");
    let (head, sent) = server.join().unwrap();
    assert_eq!(head[0], "POST /api/v1/github-apps HTTP/1.1");
    assert_eq!(
        serde_json::from_str::<Value>(&sent).unwrap(),
        json!({"name": "acme", "html_url": "https://github.com", "app_id": 123, "installation_id": 456,
            "client_id": "Iv1", "client_secret": "cs-secret", "webhook_secret": "wh", "private_key_uuid": "k1"})
    );

    let list = response("200 OK", APPS.as_bytes());
    let (url, server) = serve_requests(
        vec![
            ("GET /api/v1/github-apps", list.clone()),
            ("PATCH /api/v1/github-apps/5", response("200 OK", b"{}")),
        ],
        2,
    );
    ok(&run(&url, &["github", "update", "g5", "--system-wide"], ""));
    assert_eq!(server.join().unwrap()[1].1, r#"{"is_system_wide":true}"#);

    let (url, server) = serve_requests(
        vec![
            ("GET /api/v1/github-apps", list.clone()),
            (
                "GET /api/v1/github-apps/5/repositories",
                response(
                    "200 OK",
                    br#"{"repositories":[{"id":1,"name":"shop","full_name":"acme/shop","private":true,"default_branch":"main","archive_url":"x"}]}"#,
                ),
            ),
        ],
        2,
    );
    assert_eq!(
        ok(&run(&url, &["github", "repos", "5"], "")),
        "NAME\tPRIVATE\tDEFAULT BRANCH\nacme/shop\ttrue\tmain\n"
    );
    server.join().unwrap();
    let (url, server) = serve_requests(
        vec![
            ("GET /api/v1/github-apps", list),
            (
                "GET /api/v1/github-apps/5/repositories/acme/shop/branches",
                response("200 OK", br#"{"branches":[{"name":"main"}]}"#),
            ),
        ],
        2,
    );
    assert_eq!(
        ok(&run(&url, &["github", "branches", "g5", "acme/shop"], "")),
        "NAME\nmain\n"
    );
    server.join().unwrap();
    assert_eq!(
        run("http://127.0.0.1:1", &["github", "delete", "g5"], "")
            .status
            .code(),
        Some(2)
    );
}

#[test]
fn gitlab_gitea_and_tags() {
    let (url, server) = serve_body(response("201 Created", br#"{"uuid":"l1"}"#));
    ok(&run(
        &url,
        &[
            "gitlab",
            "create",
            "--name",
            "corp",
            "--html-url",
            "https://gitlab.example.com",
            "--webhook-token",
            "-",
        ],
        "wh\n",
    ));
    assert_eq!(
        serde_json::from_str::<Value>(&server.join().unwrap().1).unwrap(),
        json!({"name": "corp", "html_url": "https://gitlab.example.com", "webhook_token": "wh"})
    );
    let gitlab = r#"[{"id":9,"uuid":"l1","name":"corp"}]"#;
    let (url, server) = serve_requests(
        vec![
            (
                "GET /api/v1/gitlab-apps",
                response("200 OK", gitlab.as_bytes()),
            ),
            ("DELETE /api/v1/gitlab-apps/9", response("200 OK", b"{}")),
        ],
        2,
    );
    ok(&run(&url, &["gl", "delete", "l1", "-f"], ""));
    server.join().unwrap();
    let (url, server) = serve_body(response("200 OK", b"[]"));
    ok(&run(&url, &["gitea", "list"], ""));
    assert_eq!(
        server.join().unwrap().0[0],
        "GET /api/v1/gitea-apps HTTP/1.1"
    );

    let (url, server) = serve_body(response("201 Created", br#"{"uuid":"t1"}"#));
    assert_eq!(
        ok(&run(&url, &["tag", "create", "--name", "web"], "")),
        "Created tag web.\nt1\n"
    );
    assert_eq!(server.join().unwrap().1, r#"{"name":"web"}"#);
    let (url, server) = serve_body(response("200 OK", b"{}"));
    ok(&run(&url, &["tags", "update", "t1", "--name", "www"], ""));
    assert_eq!(
        server.join().unwrap().0[0],
        "PATCH /api/v1/tags/t1 HTTP/1.1"
    );
    assert_eq!(
        run("http://127.0.0.1:1", &["tag", "delete", "t1"], "")
            .status
            .code(),
        Some(2)
    );
}

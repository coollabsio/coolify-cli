//! `coolify deploy FOLDER`: a static site from a folder (Coolify v4.8).
mod common;

use common::{Fixture, response, serve, serve_requests};
use serde_json::{Value, json};
use std::{fs, path::Path};

/// A folder `work` with a site in `work/site`, where the CLI runs.
fn work() -> tempfile::TempDir {
    let work = tempfile::tempdir().unwrap();
    let site = work.path().join("site");
    fs::create_dir_all(site.join("css")).unwrap();
    fs::write(site.join("index.html"), "<h1>shop</h1>").unwrap();
    fs::write(site.join("css/site.css"), "h1{}").unwrap();
    fs::write(site.join(".env"), "SECRET=1").unwrap();
    work
}

fn stdout(out: &std::process::Output) -> String {
    String::from_utf8_lossy(&out.stdout).into_owned()
}

fn stderr(out: &std::process::Output) -> String {
    String::from_utf8_lossy(&out.stderr).into_owned()
}

fn link(dir: &Path) -> Value {
    serde_json::from_slice(&fs::read(dir.join(".coolify.json")).unwrap()).unwrap()
}

const UPLOADED: &[u8] = br#"{"upload_id":"u1","size":3072,"sha":"abc123"}"#;

#[test]
fn the_first_deploy_creates_a_site_and_links_it() {
    let servers = json!([
        {"uuid":"s1","name":"web","settings":{"is_usable":true,"is_reachable":true,"server_role":"both"}},
        {"uuid":"s2","name":"builder","settings":{"is_usable":true,"is_reachable":true,"server_role":"build"}},
        {"uuid":"s3","name":"down","settings":{"is_usable":true,"is_reachable":false,"server_role":"both"}}
    ]);
    let created = br#"{"uuid":"a1","domains":"https://shop.example","link":"https://c.example/a1","deployment_uuid":"d1"}"#;
    let (url, requests) = serve_requests(
        vec![
            (
                "GET /api/v1/servers",
                response("200 OK", servers.to_string().as_bytes()),
            ),
            (
                "GET /api/v1/projects",
                response("200 OK", br#"[{"uuid":"p1","name":"shop"}]"#),
            ),
            (
                "POST /api/v1/applications/archive/uploads",
                response("200 OK", UPLOADED),
            ),
            (
                "POST /api/v1/applications/archive",
                response("201 Created", created),
            ),
        ],
        4,
    );
    let f = Fixture::new(&url);
    let work = work();
    let out = f.run_in(
        work.path(),
        &[
            "deploy",
            "site",
            "--domain",
            "https://shop.example",
            "--spa",
            "--context",
            "second",
        ],
    );
    assert!(out.status.success(), "{}", stderr(&out));
    assert_eq!(stdout(&out), "d1\n");
    let requests = requests.join().unwrap();
    let lines: Vec<&str> = requests.iter().map(|(line, _)| line.as_str()).collect();
    assert_eq!(
        lines,
        [
            "GET /api/v1/servers",
            "GET /api/v1/projects",
            "POST /api/v1/applications/archive/uploads",
            "POST /api/v1/applications/archive"
        ]
    );
    // The archive goes as a .tar.gz, for no application yet. The unit
    // tests of `pack` read what is in it.
    let upload = &requests[2].1;
    assert!(
        upload.contains("filename=\"site-") && upload.contains(".tar.gz\""),
        "{upload}"
    );
    assert!(!upload.contains("application_uuid"));
    let body: Value = serde_json::from_str(&requests[3].1).unwrap();
    assert_eq!(body["project_uuid"], "p1");
    assert_eq!(body["server_uuid"], "s1");
    assert_eq!(body["environment_name"], "production");
    assert_eq!(body["domains"], "https://shop.example");
    assert_eq!(body["is_spa"], true);
    assert_eq!(body["upload_id"], "u1");
    // The name of the folder where it runs, and a random suffix.
    let name = body["name"].as_str().unwrap();
    let folder = work.path().file_name().unwrap().to_str().unwrap();
    assert!(
        name.starts_with(&format!("{folder}-")) && name.len() == folder.len() + 7,
        "{name}"
    );
    assert_eq!(
        link(work.path()),
        json!({"context":"second","application_uuid":"a1"})
    );
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = fs::metadata(work.path().join(".coolify.json"))
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o600);
    }
}

#[test]
fn the_next_deploy_goes_to_the_linked_site() {
    let deployed = br#"{"deployment_uuid":"d2","sha":"abc123","domains":"https://shop.example","link":"https://c.example/a1"}"#;
    let (url, requests) = serve_requests(
        vec![
            (
                "POST /api/v1/applications/archive/uploads",
                response("200 OK", UPLOADED),
            ),
            (
                "POST /api/v1/applications/a1/archive",
                response("201 Created", deployed),
            ),
        ],
        2,
    );
    let f = Fixture::new(&url);
    let work = work();
    fs::write(
        work.path().join(".coolify.json"),
        r#"{"context":"second","application_uuid":"a1"}"#,
    )
    .unwrap();
    let out = f.run_in(
        work.path(),
        &[
            "deploy",
            "site",
            "--name",
            "other",
            "--format",
            "json",
            "--context",
            "second",
        ],
    );
    assert!(out.status.success(), "{}", stderr(&out));
    let result: Value = serde_json::from_str(&stdout(&out)).unwrap();
    assert_eq!(
        result,
        json!({"application_uuid":"a1","deployment_uuid":"d2","sha":"abc123",
            "domains":"https://shop.example","created":false,"link":"https://c.example/a1"})
    );
    // --name is for a new application only.
    assert!(
        stderr(&out).contains("--name only change a new application"),
        "{}",
        stderr(&out)
    );
    let requests = requests.join().unwrap();
    assert!(
        requests[0]
            .1
            .contains("name=\"application_uuid\"\r\n\r\na1\r\n")
    );
    let body: Value = serde_json::from_str(&requests[1].1).unwrap();
    assert_eq!(body, json!({"upload_id":"u1"}));
}

/// An instance that keeps uploads in S3 answers 409: the archive goes with
/// one PUT to the address that Coolify gives, without the API token.
#[test]
fn an_upload_storage_gets_the_archive_without_the_token() {
    let (storage, put) = serve(response("200 OK", b""));
    let presigned = json!({"upload_id":"s3u","url":format!("{storage}bucket/site.tar?sig=1"),
        "headers":{"x-amz-acl":"private"},"expires_at":"2026-12-02T20:00:00Z"});
    let (url, requests) = serve_requests(
        vec![
            (
                "POST /api/v1/applications/archive/uploads",
                response(
                    "409 Conflict",
                    br#"{"message":"The instance sends uploads to its S3 upload storage."}"#,
                ),
            ),
            (
                "POST /api/v1/applications/archive/uploads/s3",
                response("201 Created", presigned.to_string().as_bytes()),
            ),
            (
                "POST /api/v1/applications/a1/archive",
                response("201 Created", br#"{"deployment_uuid":"d3"}"#),
            ),
        ],
        3,
    );
    let f = Fixture::new(&url);
    let work = work();
    let out = f.run_in(
        work.path(),
        &[
            "deploy",
            "site",
            "--app",
            "a1",
            "--no-link",
            "--context",
            "second",
        ],
    );
    assert!(out.status.success(), "{}", stderr(&out));
    assert_eq!(stdout(&out), "d3\n");
    let head = put.join().unwrap();
    assert_eq!(head[0], "PUT /bucket/site.tar?sig=1 HTTP/1.1");
    let head = head.join("\n").to_lowercase();
    assert!(head.contains("x-amz-acl: private"), "{head}");
    assert!(head.contains("content-length: "), "{head}");
    assert!(
        !head.contains("authorization") && !head.contains("second-secret"),
        "{head}"
    );
    let requests = requests.join().unwrap();
    let body: Value = serde_json::from_str(&requests[1].1).unwrap();
    assert_eq!(body, json!({"application_uuid":"a1"}));
    let body: Value = serde_json::from_str(&requests[2].1).unwrap();
    assert_eq!(body, json!({"upload_id":"s3u"}));
    assert!(!work.path().join(".coolify.json").exists());
}

#[test]
fn a_choice_that_the_cli_cant_make_is_an_error() {
    let servers = json!([
        {"uuid":"s1","name":"web-1","settings":{"is_usable":true,"is_reachable":true,"server_role":"both"}},
        {"uuid":"s2","name":"web-2","settings":{"is_usable":true,"is_reachable":true,"server_role":"both"}}
    ]);
    let (url, _) = serve_requests(
        vec![(
            "GET /api/v1/servers",
            response("200 OK", servers.to_string().as_bytes()),
        )],
        1,
    );
    let f = Fixture::new(&url);
    let work = work();
    let out = f.run_in(work.path(), &["deploy", "site", "--context", "second"]);
    assert_eq!(out.status.code(), Some(3), "{}", stderr(&out));
    let text = stderr(&out);
    assert!(text.contains("more than one server"), "{text}");
    assert!(
        text.contains("s1 (web-1)") && text.contains("s2 (web-2)"),
        "{text}"
    );
    assert!(!work.path().join(".coolify.json").exists());

    // No folder and no sub-command, and a folder that isn't there.
    let out = f.run_in(work.path(), &["deploy", "--context", "second"]);
    assert_eq!(out.status.code(), Some(2), "{}", stderr(&out));
    let out = f.run_in(work.path(), &["deploy", "missing", "--context", "second"]);
    assert_eq!(out.status.code(), Some(3), "{}", stderr(&out));
    assert!(
        stderr(&out).contains("missing isn't a folder."),
        "{}",
        stderr(&out)
    );
}

/// A target from `COOLIFY_URL` is no saved context: the link names none,
/// so the other commands in the folder keep their own context.
#[test]
fn a_target_from_the_environment_links_no_context() {
    let deployed = br#"{"deployment_uuid":"d4"}"#;
    let (url, requests) = serve_requests(
        vec![
            (
                "POST /api/v1/applications/archive/uploads",
                response("200 OK", UPLOADED),
            ),
            (
                "POST /api/v1/applications/a1/archive",
                response("201 Created", deployed),
            ),
        ],
        2,
    );
    let f = Fixture::new("https://two.invalid");
    let work = work();
    let run = |args: &[&str], vars: &[(&str, &str)]| {
        std::process::Command::new(env!("CARGO_BIN_EXE_coolify"))
            .args(args)
            .current_dir(work.path())
            .env("HOME", f.home.path())
            .env("APPDATA", f.home.path())
            .env_remove("COOLIFY_URL")
            .env_remove("COOLIFY_TOKEN")
            .envs(vars.iter().copied())
            .output()
            .unwrap()
    };
    let vars = [
        ("COOLIFY_URL", url.as_str()),
        ("COOLIFY_TOKEN", "env-secret"),
    ];
    // A link of an earlier deploy with the same variables.
    fs::write(
        work.path().join(".coolify.json"),
        r#"{"application_uuid":"a1"}"#,
    )
    .unwrap();
    let out = run(&["deploy", "site"], &vars);
    assert!(out.status.success(), "{}", stderr(&out));
    assert_eq!(stdout(&out), "d4\n");
    requests.join().unwrap();
    assert_eq!(link(work.path()), json!({"application_uuid":"a1"}));

    // Without the variables, the folder has the active context.
    let out = run(&["context", "current", "--format", "json"], &[]);
    assert!(out.status.success(), "{}", stderr(&out));
    let target: Value = serde_json::from_str(&stdout(&out)).unwrap();
    assert_eq!(target["source"], "default");
    assert_eq!(target["name"], "first");
}

mod common;

use common::{Fixture, response, serve_body};
use serde_json::{Value, json};
use std::process::Output;

const PLACE: [&str; 6] = [
    "--server-uuid",
    "s1",
    "--project-uuid",
    "p1",
    "--environment-uuid",
    "e1",
];

fn call(args: &[&str], stdin: &str, status: &str, body: &str) -> (Output, String, String) {
    let (url, server) = serve_body(response(status, body.as_bytes()));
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

fn fails(args: &[&str], code: i32) {
    let f = Fixture::new("http://127.0.0.1:1");
    let mut args = args.to_vec();
    args.extend(["--context", "second"]);
    assert_eq!(
        f.run_with_stdin(&args, &[], "").status.code(),
        Some(code),
        "{args:?}"
    );
}

fn body(sent: &str) -> Value {
    serde_json::from_str(sent).unwrap()
}

#[test]
fn list_get_and_create() {
    let svc = r#"{"uuid":"v1","name":"blog","service_type":"ghost","description":null}"#;
    let (out, line, _) = call(&["svc", "list"], "", "200 OK", &format!("[{svc}]"));
    assert_eq!(line, "GET /api/v1/services");
    assert_eq!(
        String::from_utf8(out.stdout).unwrap(),
        "UUID\tNAME\tTYPE\tDESCRIPTION\nv1\tblog\tghost\t\n"
    );
    let (_, line, _) = call(&["service", "get", "v1"], "", "200 OK", svc);
    assert_eq!(line, "GET /api/v1/services/v1");

    let mut args = vec!["service", "create", "ghost"];
    args.extend(PLACE);
    args.extend([
        "--url",
        "ghost=https://blog.example.com",
        "--tag",
        "web",
        "--instant-deploy",
    ]);
    let (out, line, sent) = call(&args, "", "201 Created", r#"{"uuid":"v2"}"#);
    assert_eq!(line, "POST /api/v1/services");
    assert_eq!(
        body(&sent),
        json!({"type": "ghost", "server_uuid": "s1", "project_uuid": "p1", "environment_uuid": "e1",
            "instant_deploy": true, "tags": ["web"],
            "urls": [{"name": "ghost", "url": "https://blog.example.com"}]})
    );
    assert_eq!(
        String::from_utf8(out.stdout).unwrap(),
        "Created the service.\nv2\n"
    );

    let mut args = vec!["service", "create", "--docker-compose", "-"];
    args.extend(PLACE);
    let (_, _, sent) = call(
        &args,
        "services:\n  web: {}\n",
        "201 Created",
        r#"{"uuid":"v3"}"#,
    );
    assert_eq!(
        body(&sent)["docker_compose_raw"],
        "c2VydmljZXM6CiAgd2ViOiB7fQo="
    );
    let mut args = vec!["service", "create"];
    args.extend(PLACE);
    fails(&args, 2);
}

#[test]
fn update_delete_and_lifecycle() {
    let (_, line, sent) = call(
        &[
            "service",
            "update",
            "v1",
            "--name",
            "blog-2",
            "--include-coolify-default-variables=false",
        ],
        "",
        "200 OK",
        "{}",
    );
    assert_eq!(line, "PATCH /api/v1/services/v1");
    assert_eq!(
        body(&sent),
        json!({"name": "blog-2", "include_coolify_default_variables": false})
    );
    fails(&["service", "update", "v1"], 2);

    fails(&["service", "delete", "v1"], 2);
    let (_, line, _) = call(
        &["service", "delete", "v1", "-f", "--delete-volumes=false"],
        "",
        "200 OK",
        "{}",
    );
    assert_eq!(line, "DELETE /api/v1/services/v1?delete_volumes=false");

    for (args, expected) in [
        (
            &["service", "start", "v1"][..],
            "POST /api/v1/services/v1/start",
        ),
        (
            &["service", "stop", "v1", "--no-docker-cleanup"],
            "POST /api/v1/services/v1/stop?docker_cleanup=false",
        ),
        (
            &["service", "restart", "v1", "--latest"],
            "POST /api/v1/services/v1/restart?latest=true",
        ),
    ] {
        let (_, line, _) = call(args, "", "200 OK", "{}");
        assert_eq!(line, expected);
    }
    let (out, line, _) = call(
        &[
            "service",
            "logs",
            "v1",
            "--sub-service-name",
            "ghost db",
            "-n",
            "all",
        ],
        "",
        "200 OK",
        r#"{"logs":"up\n"}"#,
    );
    assert_eq!(
        line,
        "GET /api/v1/services/v1/logs?sub_service_name=ghost%20db&lines=all"
    );
    assert_eq!(String::from_utf8(out.stdout).unwrap(), "up\n");
    fails(&["service", "logs", "v1"], 2);

    let (_, line, sent) = call(
        &["service", "clone", "v1", "--destination", "d2"],
        "",
        "201 Created",
        r#"{"uuid":"v9"}"#,
    );
    assert_eq!(line, "POST /api/v1/services/v1/clone");
    assert_eq!(sent, r#"{"destination_uuid":"d2"}"#);
    fails(&["service", "migrate", "v1", "--destination", "d2"], 2);
}

#[test]
fn parts_and_shared_commands() {
    let (out, line, _) = call(
        &["service", "application", "list", "v1"],
        "",
        "200 OK",
        // Fields of a real Coolify 4.7.9 answer (shortened).
        r#"[{"uuid":"c1","name":"ghost","image":"ghost:5","status":"running","fqdn":null,"deleted_at":null}]"#,
    );
    assert_eq!(line, "GET /api/v1/services/v1/applications");
    assert_eq!(
        String::from_utf8(out.stdout).unwrap(),
        "UUID\tNAME\tIMAGE\tSTATUS\tDOMAINS\nc1\tghost\tghost:5\trunning\t\n"
    );
    let (_, line, sent) = call(
        &[
            "service",
            "app",
            "update",
            "v1",
            "c1",
            "--url",
            "https://blog.example.com",
            "--gzip-enabled=false",
            "--redirect",
            "non-www",
            "--force-domain-override",
        ],
        "",
        "200 OK",
        "{}",
    );
    assert_eq!(
        line,
        "PATCH /api/v1/services/v1/applications/c1?force_domain_override=true"
    );
    assert_eq!(
        body(&sent),
        json!({"url": "https://blog.example.com", "is_gzip_enabled": false, "redirect": "non-www"})
    );
    let (_, line, sent) = call(
        &[
            "service",
            "db",
            "update",
            "v1",
            "m1",
            "--public",
            "--public-port",
            "5433",
        ],
        "",
        "200 OK",
        "{}",
    );
    assert_eq!(line, "PATCH /api/v1/services/v1/databases/m1");
    assert_eq!(body(&sent), json!({"is_public": true, "public_port": 5433}));
    let (_, line, _) = call(
        &[
            "service", "database", "start", "v1", "m1", "--force", "--latest",
        ],
        "",
        "200 OK",
        "{}",
    );
    assert_eq!(
        line,
        "POST /api/v1/services/v1/databases/m1/start?force=true&latest=true"
    );
    let (_, line, _) = call(
        &["service", "application", "logs", "v1", "c1", "-n", "5"],
        "",
        "200 OK",
        r#"{"logs":"x"}"#,
    );
    assert_eq!(line, "GET /api/v1/services/v1/applications/c1/logs?lines=5");
    fails(&["service", "db", "update", "v1", "m1"], 2);
}

#[test]
fn shared_commands_use_the_service_path() {
    for (args, expected) in [
        (
            &["service", "env", "list", "v1"][..],
            "GET /api/v1/services/v1/envs",
        ),
        (
            &["service", "storage", "list", "v1"],
            "GET /api/v1/services/v1/storages",
        ),
        (
            &["service", "tag", "list", "v1"],
            "GET /api/v1/services/v1/tags",
        ),
        (
            &["service", "task", "list", "v1"],
            "GET /api/v1/services/v1/scheduled-tasks",
        ),
        (
            &["service", "secret-manager", "get", "v1"],
            "GET /api/v1/services/v1/secret-manager",
        ),
    ] {
        let reply = if args[1] == "storage" {
            r#"{"persistent_storages":[],"file_storages":[]}"#
        } else if args[1] == "secret-manager" {
            r#"{"linked":false}"#
        } else {
            "[]"
        };
        let (_, line, _) = call(args, "", "200 OK", reply);
        assert_eq!(line, expected);
    }
}

/// A compose file on stdin that is longer than the limit is an error, not
/// a file cut short.
#[test]
fn long_compose_on_stdin_is_refused() {
    let f = Fixture::new("http://127.0.0.1:1");
    let big = format!("services:\n{}", " ".repeat(1 << 20));
    let out = f.run_with_stdin(
        &[
            "service",
            "create",
            "--server-uuid",
            "s1",
            "--project-uuid",
            "p1",
            "--environment-name",
            "production",
            "--docker-compose",
            "-",
            "--context",
            "second",
        ],
        &[],
        &big,
    );
    assert_eq!(out.status.code(), Some(3));
    assert!(String::from_utf8_lossy(&out.stderr).contains("Stdin has more than 1024 KB"));
}

/// `service delete` takes the keep flags of `app delete` beside its v1
/// forms.
#[test]
fn delete_takes_the_keep_flags() {
    let (_, line, _) = call(
        &[
            "service",
            "delete",
            "v1",
            "-y",
            "--keep-volumes",
            "--no-docker-cleanup",
            "--delete-configurations=false",
        ],
        "",
        "200 OK",
        "{}",
    );
    assert_eq!(
        line,
        "DELETE /api/v1/services/v1?delete_configurations=false&delete_volumes=false&docker_cleanup=false"
    );
}

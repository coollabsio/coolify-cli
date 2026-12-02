//! `app storage`, `app tag`, and `app task`.
mod common;

use common::{Fixture, response, serve_body, serve_requests};
use serde_json::{Value, json};
use std::process::Output;

fn call(args: &[&str], stdin: &str, status: &str, body: &str) -> (Output, String, String) {
    let (out, line, sent) = common::exchange(args, stdin, status, body);
    assert!(
        out.status.success(),
        "{args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    (out, line.trim_end_matches(" HTTP/1.1").to_owned(), sent)
}

fn stdout(out: &Output) -> String {
    String::from_utf8(out.stdout.clone()).unwrap()
}

fn json_body(sent: &str) -> Value {
    serde_json::from_str(sent).unwrap()
}

fn needs_yes(args: &[&str]) {
    let f = Fixture::new("http://127.0.0.1:1");
    let mut args = args.to_vec();
    args.extend(["--context", "second"]);
    let out = f.run(&args);
    assert_eq!(out.status.code(), Some(2), "{args:?}");
    // Exit code 2 alone is any usage error: it must be the missing --yes.
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("needs --yes"), "{args:?}: {stderr}");
}

#[test]
fn storage() {
    let list = r#"{"persistent_storages":[{"uuid":"v1","name":"data","mount_path":"/data","host_path":null}],
        "file_storages":[{"uuid":"f1","mount_path":"/etc/app.conf","fs_path":"/srv/app.conf"}]}"#;
    let (out, line, _) = call(&["app", "storage", "list", "a1"], "", "200 OK", list);
    assert_eq!(line, "GET /api/v1/applications/a1/storages");
    assert_eq!(
        stdout(&out),
        "UUID\tTYPE\tNAME\tMOUNT PATH\tHOST PATH\nv1\tpersistent\tdata\t/data\t\nf1\tfile\t\t/etc/app.conf\t/srv/app.conf\n"
    );
    let (_, line, sent) = call(
        &[
            "app",
            "storage",
            "create",
            "a1",
            "--type",
            "file",
            "--mount-path",
            "/etc/app.conf",
            "--content",
            "-",
        ],
        "debug=true\n",
        "201 Created",
        "{}",
    );
    assert_eq!(line, "POST /api/v1/applications/a1/storages");
    assert_eq!(
        json_body(&sent),
        json!({"type": "file", "mount_path": "/etc/app.conf", "content": "debug=true\n"})
    );
    let (_, line, sent) = call(
        &[
            "app",
            "storages",
            "update",
            "a1",
            "--uuid",
            "v1",
            "--type",
            "persistent",
            "--is-preview-suffix-enabled=false",
        ],
        "",
        "200 OK",
        "{}",
    );
    assert_eq!(line, "PATCH /api/v1/applications/a1/storages");
    assert_eq!(
        json_body(&sent),
        json!({"uuid": "v1", "type": "persistent", "is_preview_suffix_enabled": false})
    );
    needs_yes(&["app", "storage", "delete", "a1", "v1"]);
    let (_, line, _) = call(
        &["app", "storage", "delete", "a1", "v1", "-f"],
        "",
        "200 OK",
        "{}",
    );
    assert_eq!(line, "DELETE /api/v1/applications/a1/storages/v1");

    let (_, line, sent) = call(
        &[
            "app",
            "storage",
            "set-backup",
            "a1",
            "v1",
            "--frequency",
            "daily",
            "--save-s3",
            "--s3-storage-uuid",
            "s3a",
            "--retention-max-storage-locally",
            "2.5",
        ],
        "",
        "200 OK",
        "{}",
    );
    assert_eq!(line, "PUT /api/v1/applications/a1/storages/v1/backups");
    assert_eq!(
        json_body(&sent),
        json!({"frequency": "daily", "save_s3": true, "s3_storage_uuid": "s3a", "retention_max_storage_locally": 2.5})
    );
    needs_yes(&["app", "storage", "delete-backup", "a1", "v1"]);
    let (_, line, _) = call(
        &["app", "storage", "delete-backup", "a1", "v1", "--yes"],
        "",
        "200 OK",
        "{}",
    );
    assert_eq!(line, "DELETE /api/v1/applications/a1/storages/v1/backups");
    for args in [
        &["app", "storage", "run-backup", "a1", "v1"][..],
        &["app", "run-storage-backup", "a1", "v1"],
    ] {
        let (out, line, _) = call(args, "", "200 OK", "{}");
        assert_eq!(line, "POST /api/v1/applications/a1/storages/v1/backups/run");
        assert_eq!(stdout(&out), "Started a backup of storage v1.\n");
    }
}

/// `get-backup` is new in Coolify v4.8, for all three owners.
#[test]
fn storage_get_backup() {
    for (owner, base) in [
        ("app", "applications"),
        ("database", "databases"),
        ("service", "services"),
    ] {
        let (out, line, _) = call(
            &[owner, "storage", "get-backup", "a1", "v1"],
            "",
            "200 OK",
            r#"{"uuid":"b1","frequency":"daily","enabled":true}"#,
        );
        assert_eq!(line, format!("GET /api/v1/{base}/a1/storages/v1/backups"));
        assert_eq!(
            stdout(&out),
            "FIELD\tVALUE\nenabled\ttrue\nfrequency\tdaily\nuuid\tb1\n"
        );
    }
}

#[test]
fn tags() {
    let (out, line, _) = call(
        &["app", "tag", "list", "a1"],
        "",
        "200 OK",
        r#"[{"uuid":"t1","name":"web"}]"#,
    );
    assert_eq!(line, "GET /api/v1/applications/a1/tags");
    assert_eq!(stdout(&out), "UUID\tNAME\nt1\tweb\n");
    let (_, _, sent) = call(
        &["app", "tags", "add", "a1", "web"],
        "",
        "201 Created",
        "[]",
    );
    assert_eq!(json_body(&sent), json!({"tag_name": "web"}));
    let (out, line, sent) = call(
        &["app", "tag", "add", "a1", "web", "eu"],
        "",
        "201 Created",
        "[]",
    );
    assert_eq!(line, "POST /api/v1/applications/a1/tags");
    assert_eq!(json_body(&sent), json!({"tag_names": ["web", "eu"]}));
    assert_eq!(stdout(&out), "Added web, eu.\n");
    // Remove finds the tag by name or UUID, then deletes it by UUID.
    let tags = br#"[{"uuid":"t1","name":"web"},{"uuid":"t2","name":"eu"}]"#;
    for wanted in ["web", "t1"] {
        let (url, server) = serve_requests(
            vec![
                ("GET /api/v1/applications/a1/tags", response("200 OK", tags)),
                (
                    "DELETE /api/v1/applications/a1/tags/t1",
                    response("200 OK", b"{}"),
                ),
            ],
            2,
        );
        let out =
            Fixture::new(&url).run(&["app", "tag", "remove", "a1", wanted, "--context", "second"]);
        server.join().unwrap();
        assert_eq!(stdout(&out), "Removed tag web.\n", "{wanted}");
    }
    let (url, server) = serve_body(response("200 OK", b"[]"));
    let out =
        Fixture::new(&url).run(&["app", "tag", "remove", "a1", "nope", "--context", "second"]);
    server.join().unwrap();
    assert_eq!(out.status.code(), Some(5));
}

#[test]
fn tasks() {
    let list = r#"[{"uuid":"k1","name":"cleanup","frequency":"daily","enabled":true,"container":"web","command":"php artisan x"}]"#;
    let (out, line, _) = call(&["app", "task", "list", "a1"], "", "200 OK", list);
    assert_eq!(line, "GET /api/v1/applications/a1/scheduled-tasks");
    assert_eq!(
        stdout(&out),
        "UUID\tNAME\tFREQUENCY\tENABLED\tCONTAINER\tCOMMAND\nk1\tcleanup\tdaily\ttrue\tweb\tphp artisan x\n"
    );
    let (_, line, sent) = call(
        &[
            "app",
            "tasks",
            "create",
            "a1",
            "--name",
            "cleanup",
            "--command",
            "php artisan x",
            "--frequency",
            "0 * * * *",
            "--timeout",
            "60",
        ],
        "",
        "201 Created",
        "{}",
    );
    assert_eq!(line, "POST /api/v1/applications/a1/scheduled-tasks");
    assert_eq!(
        json_body(&sent),
        json!({"name": "cleanup", "command": "php artisan x", "frequency": "0 * * * *", "timeout": 60})
    );
    let (_, line, sent) = call(
        &["app", "task", "update", "a1", "k1", "--enabled=false"],
        "",
        "200 OK",
        "{}",
    );
    assert_eq!(line, "PATCH /api/v1/applications/a1/scheduled-tasks/k1");
    assert_eq!(json_body(&sent), json!({"enabled": false}));
    // An update without a value is a usage error of its own.
    let f = Fixture::new("http://127.0.0.1:1");
    let out = f.run(&["app", "task", "update", "a1", "k1", "--context", "second"]);
    assert_eq!(out.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&out.stderr).contains("needs a value to change"));
    needs_yes(&["app", "task", "delete", "a1", "k1"]);
    let (_, line, _) = call(
        &["app", "task", "delete", "a1", "k1", "--yes"],
        "",
        "200 OK",
        "{}",
    );
    assert_eq!(line, "DELETE /api/v1/applications/a1/scheduled-tasks/k1");
    let (_, line, _) = call(
        &["app", "task", "executions", "a1", "k1"],
        "",
        "200 OK",
        "[]",
    );
    assert_eq!(
        line,
        "GET /api/v1/applications/a1/scheduled-tasks/k1/executions"
    );
    for verb in ["execute", "execute-task"] {
        let (_, line, _) = call(&["app", "task", verb, "a1", "k1"], "", "200 OK", "{}");
        assert_eq!(
            line,
            "POST /api/v1/applications/a1/scheduled-tasks/k1/execute"
        );
    }
}

#[test]
fn storage_update_takes_the_storage_as_an_argument() {
    // The storage is also an argument, as in the other storage commands.
    let (_, _, sent) = call(
        &[
            "app",
            "storage",
            "update",
            "a1",
            "v1",
            "--type",
            "persistent",
            "--name",
            "data",
        ],
        "",
        "200 OK",
        "{}",
    );
    assert_eq!(
        json_body(&sent),
        json!({"uuid": "v1", "type": "persistent", "name": "data"})
    );
}

/// Only a service has parts, so only its storages take `--resource-uuid`.
#[test]
fn resource_uuid_is_for_service_storages() {
    let f = Fixture::new("http://127.0.0.1:1");
    for command in ["app", "database"] {
        let args = [
            command,
            "storage",
            "create",
            "x1",
            "--type",
            "persistent",
            "--mount-path",
            "/data",
            "--resource-uuid",
            "p1",
            "--context",
            "second",
        ];
        let out = f.run(&args);
        assert_eq!(out.status.code(), Some(2), "{command}");
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(
            stderr.contains("--resource-uuid is for the storages of a service"),
            "{stderr}"
        );
    }
    // For a service, the field goes out.
    let (out, _, sent) = call(
        &[
            "service",
            "storage",
            "create",
            "v1",
            "--type",
            "persistent",
            "--mount-path",
            "/data",
            "--resource-uuid",
            "p1",
        ],
        "",
        "201 Created",
        "{}",
    );
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(json_body(&sent)["resource_uuid"], "p1");
}

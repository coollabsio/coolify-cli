mod common;

use common::Fixture;
use serde_json::{Value, json};
use std::process::Output;

const PLACE: [&str; 6] = [
    "--server-uuid",
    "s1",
    "--project-uuid",
    "p1",
    "--environment-name",
    "production",
];

fn call(args: &[&str], stdin: &str, status: &str, body: &str) -> (Output, String, String) {
    let (out, line, sent) = common::exchange(args, stdin, status, body);
    assert!(
        out.status.success(),
        "{args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    (out, line.trim_end_matches(" HTTP/1.1").to_owned(), sent)
}

fn fails(args: &[&str], code: i32) -> String {
    let f = Fixture::new("http://127.0.0.1:1");
    let mut args = args.to_vec();
    args.extend(["--context", "second", "--format", "json"]);
    let out = f.run_with_stdin(&args, &[], "");
    assert_eq!(out.status.code(), Some(code), "{args:?}");
    String::from_utf8(out.stderr).unwrap()
}

#[test]
fn list_and_get_hide_connection_urls() {
    let db = r#"{"uuid":"d1","name":"shop-db","database_type":"standalone-postgresql","status":"running:healthy",
        "is_public":false,"image":"postgres:17-alpine","external_db_url":"postgres://u:secret@h/db","postgres_password":"secret"}"#;
    let (out, line, _) = call(&["db", "list"], "", "200 OK", &format!("[{db}]"));
    assert_eq!(line, "GET /api/v1/databases");
    assert_eq!(
        String::from_utf8(out.stdout).unwrap(),
        "UUID\tNAME\tTYPE\tSTATUS\tPUBLIC\tIMAGE\nd1\tshop-db\tstandalone-postgresql\trunning:healthy\tfalse\tpostgres:17-alpine\n"
    );
    let (out, _, _) = call(
        &["database", "get", "d1", "--format", "json"],
        "",
        "200 OK",
        db,
    );
    let value: Value = serde_json::from_str(&String::from_utf8(out.stdout).unwrap()).unwrap();
    assert_eq!(value["external_db_url"], "********");
    assert_eq!(value["postgres_password"], "********");
}

#[test]
fn create_checks_engine_flags_and_encodes_conf() {
    let mut args = vec!["database", "create", "postgresql"];
    args.extend(PLACE);
    args.extend([
        "--postgres-db",
        "shop",
        "--postgres-conf",
        "-",
        "--is-public",
        "--public-port",
        "5433",
        "--tag",
        "eu",
    ]);
    let (out, line, sent) = call(
        &args,
        "max_connections = 50\n",
        "201 Created",
        r#"{"uuid":"d9"}"#,
    );
    assert_eq!(line, "POST /api/v1/databases/postgresql");
    assert_eq!(
        serde_json::from_str::<Value>(&sent).unwrap(),
        json!({"server_uuid": "s1", "project_uuid": "p1", "environment_name": "production", "tags": ["eu"],
            "postgres_db": "shop", "postgres_conf": "bWF4X2Nvbm5lY3Rpb25zID0gNTAK", "is_public": true, "public_port": 5433})
    );
    assert_eq!(
        String::from_utf8(out.stdout).unwrap(),
        "Created the postgresql database.\nd9\n"
    );

    let mut wrong = vec!["database", "create", "postgresql"];
    wrong.extend(PLACE);
    wrong.extend(["--mysql-user", "x"]);
    assert!(fails(&wrong, 3).contains("--mysql-user is for mysql databases, not postgresql."));
    let mut sqlite = vec!["database", "create", "sqlite"];
    sqlite.extend(PLACE);
    sqlite.push("--is-public");
    assert!(fails(&sqlite, 3).contains("A SQLite database can't be public."));
    fails(&["database", "create", "oracle"], 2);
}

/// The `influxdb` engine is new in Coolify v4.8.
#[test]
fn create_influxdb() {
    let mut args = vec!["database", "create", "influxdb"];
    args.extend(PLACE);
    args.extend(["--influxdb-org", "acme", "--influxdb-bucket", "metrics"]);
    let (_, line, sent) = call(&args, "", "201 Created", r#"{"uuid":"d9"}"#);
    assert_eq!(line, "POST /api/v1/databases/influxdb");
    assert_eq!(
        serde_json::from_str::<Value>(&sent).unwrap(),
        json!({"server_uuid": "s1", "project_uuid": "p1", "environment_name": "production",
            "influxdb_org": "acme", "influxdb_bucket": "metrics"})
    );
    let mut wrong = vec!["database", "create", "redis"];
    wrong.extend(PLACE);
    wrong.extend(["--influxdb-org", "acme"]);
    assert!(fails(&wrong, 3).contains("--influxdb-org is for influxdb databases, not redis."));
}

#[test]
fn update_delete_and_lifecycle() {
    let (_, line, sent) = call(
        &[
            "database",
            "update",
            "d1",
            "--health-check-interval",
            "30",
            "--mongo-root-password",
            "pw",
            "--is-public=false",
        ],
        "",
        "200 OK",
        "{}",
    );
    assert_eq!(line, "PATCH /api/v1/databases/d1");
    assert_eq!(
        serde_json::from_str::<Value>(&sent).unwrap(),
        json!({"health_check_interval": 30, "mongo_initdb_root_password": "pw", "is_public": false})
    );
    fails(&["database", "update", "d1"], 2);
    fails(&["database", "delete", "d1"], 2);
    let (_, line, _) = call(
        &[
            "database",
            "delete",
            "d1",
            "-f",
            "--delete-volumes=false",
            "--delete-backups",
        ],
        "",
        "200 OK",
        "{}",
    );
    assert_eq!(
        line,
        "DELETE /api/v1/databases/d1?delete_volumes=false&delete_backups=true"
    );
    for (args, expected) in [
        (
            &["database", "start", "d1"][..],
            "POST /api/v1/databases/d1/start",
        ),
        (
            &["database", "stop", "d1", "--no-docker-cleanup"],
            "POST /api/v1/databases/d1/stop?docker_cleanup=false",
        ),
        (
            &["database", "restart", "d1"],
            "POST /api/v1/databases/d1/restart",
        ),
    ] {
        let (_, line, _) = call(args, "", "200 OK", "{}");
        assert_eq!(line, expected);
    }
    let (_, line, _) = call(
        &["database", "logs", "d1", "-n", "20", "--show-timestamps"],
        "",
        "200 OK",
        r#"{"logs":"ok"}"#,
    );
    assert_eq!(
        line,
        "GET /api/v1/databases/d1/logs?lines=20&show_timestamps=true"
    );
    let (_, line, _) = call(&["database", "env", "list", "d1"], "", "200 OK", "[]");
    assert_eq!(line, "GET /api/v1/databases/d1/envs");
    let (_, line, _) = call(
        &["database", "tag", "add", "d1", "prod"],
        "",
        "201 Created",
        "[]",
    );
    assert_eq!(line, "POST /api/v1/databases/d1/tags");
}

#[test]
fn scheduled_backups() {
    let (out, _, _) = call(&["database", "backup", "list", "d1"], "", "200 OK", "[]");
    assert!(out.status.success());
    assert!(
        String::from_utf8_lossy(&out.stderr).contains("No scheduled backups for this database.")
    );

    let (out, line, _) = call(
        &["database", "backup", "list", "d1"],
        "",
        "200 OK",
        // Fields of a real Coolify 4.7.9 answer (shortened).
        r#"[{"uuid":"b1","frequency":"0 3 * * *","enabled":false,"save_s3":false,"databases_to_backup":"postgres","last_execution_at":null,"database_backup_retention_amount_locally":2}]"#,
    );
    assert_eq!(line, "GET /api/v1/databases/d1/backups");
    assert_eq!(
        String::from_utf8(out.stdout).unwrap(),
        "UUID\tFREQUENCY\tENABLED\tS3\tDATABASES\tLAST RUN\nb1\t0 3 * * *\tfalse\tfalse\tpostgres\t\n"
    );
    let (out, line, sent) = call(
        &[
            "database",
            "backups",
            "create",
            "d1",
            "--frequency",
            "daily",
            "--save-s3",
            "--s3-storage-uuid",
            "s3a",
            "--retention-amount-s3",
            "14",
            "--backup-now",
        ],
        "",
        "201 Created",
        r#"{"uuid":"b2","message":"ok"}"#,
    );
    assert_eq!(line, "POST /api/v1/databases/d1/backups");
    assert_eq!(
        serde_json::from_str::<Value>(&sent).unwrap(),
        json!({"frequency": "daily", "save_s3": true, "s3_storage_uuid": "s3a", "backup_now": true,
            "database_backup_retention_amount_s3": 14})
    );
    assert_eq!(
        String::from_utf8(out.stdout).unwrap(),
        "Added the scheduled backup.\nb2\n"
    );
}

#[test]
fn scheduled_backup_changes() {
    let (_, line, sent) = call(
        &[
            "database",
            "backup",
            "update",
            "d1",
            "b1",
            "--enabled=false",
        ],
        "",
        "200 OK",
        "{}",
    );
    assert_eq!(line, "PATCH /api/v1/databases/d1/backups/b1");
    assert_eq!(sent, r#"{"enabled":false}"#);
    fails(&["database", "backup", "update", "d1", "b1"], 2);
    let (_, line, sent) = call(
        &["database", "backup", "trigger", "d1", "b1"],
        "",
        "200 OK",
        "{}",
    );
    assert_eq!(line, "PATCH /api/v1/databases/d1/backups/b1");
    assert_eq!(sent, r#"{"backup_now":true}"#);
    let (_, line, _) = call(
        &["database", "backup", "executions", "d1", "b1"],
        "",
        "200 OK",
        r#"{"executions":[{"uuid":"x1","status":"success","filename":"/b/x.dmp","size":42,"created_at":"2026-11-30"}]}"#,
    );
    assert_eq!(line, "GET /api/v1/databases/d1/backups/b1/executions");
    fails(&["database", "backup", "delete", "d1", "b1"], 2);
    let (_, line, _) = call(
        &[
            "database",
            "backup",
            "delete",
            "d1",
            "b1",
            "--delete-s3",
            "-f",
        ],
        "",
        "200 OK",
        "{}",
    );
    assert_eq!(
        line,
        "DELETE /api/v1/databases/d1/backups/b1?delete_s3=true"
    );
    let (_, line, _) = call(
        &[
            "database",
            "backup",
            "delete-execution",
            "d1",
            "b1",
            "x1",
            "--yes",
        ],
        "",
        "200 OK",
        "{}",
    );
    assert_eq!(line, "DELETE /api/v1/databases/d1/backups/b1/executions/x1");
}

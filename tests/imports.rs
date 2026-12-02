//! `database import` and `service database import`.
mod common;

use common::{Fixture, response, serve_requests};
use std::{fs, process::Output};

fn run(url: &str, args: &[&str]) -> Output {
    let f = Fixture::new(url);
    let mut args = args.to_vec();
    args.extend(["--context", "second"]);
    f.run(&args)
}

fn text(out: &Output) -> String {
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout.clone()).unwrap()
}

#[test]
fn upload_sends_chunks_and_prints_the_upload_id() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("dump.sql.gz");
    // One byte more than a chunk: two requests.
    fs::write(&file, vec![7u8; 10_000_001]).unwrap();
    let done = r#"{"upload_id":"u1","filename":"dump.sql.gz","size":10000001}"#;
    let (url, server) = serve_requests(
        vec![(
            "POST /api/v1/databases/d1/imports/uploads",
            response("200 OK", done.as_bytes()),
        )],
        2,
    );
    let out = run(
        &url,
        &["database", "import", "upload", "d1", file.to_str().unwrap()],
    );
    assert_eq!(text(&out), "u1\n");
    let requests = server.join().unwrap();
    let first = &requests[0].1;
    let id_line = first
        .lines()
        .skip_while(|l| !l.contains("name=\"upload_id\""))
        .nth(2)
        .unwrap()
        .to_owned();
    for (index, (_, body)) in requests.iter().enumerate() {
        assert!(
            body.contains(&format!("name=\"dzchunkindex\"\r\n\r\n{index}\r\n")),
            "chunk {index}"
        );
        assert!(body.contains("name=\"dztotalchunkcount\"\r\n\r\n2\r\n"));
        assert!(
            body.contains(&format!("\r\n\r\n{id_line}\r\n")),
            "one upload id for every chunk"
        );
        assert!(body.contains("filename=\"dump.sql.gz\""));
    }
    assert!(
        requests[1]
            .1
            .contains("name=\"dzchunkbyteoffset\"\r\n\r\n10000000\r\n")
    );
}

#[test]
fn start_waits_for_the_result() {
    let (url, server) = serve_requests(
        vec![
            (
                "POST /api/v1/databases/d1/imports",
                response("202 Accepted", br#"{"id":7,"status":"queued"}"#),
            ),
            (
                "GET /api/v1/databases/d1/imports/7",
                response(
                    "200 OK",
                    br#"{"id":7,"status":"finished","output":"restored 3 tables\n"}"#,
                ),
            ),
        ],
        2,
    );
    let out = run(
        &url,
        &[
            "database",
            "import",
            "start",
            "d1",
            "--upload-id",
            "u1",
            "--keep-owners",
            "--wait",
        ],
    );
    assert_eq!(text(&out), "restored 3 tables\n");
    let requests = server.join().unwrap();
    assert_eq!(
        requests[0].1,
        r#"{"keep_owners":true,"source":"upload","upload_id":"u1"}"#
    );

    let (url, server) = serve_requests(
        vec![(
            "GET /api/v1/services/v1/databases/m1/imports/8",
            response(
                "200 OK",
                br#"{"id":8,"status":"error","output":"bad archive\n"}"#,
            ),
        )],
        1,
    );
    let out = run(
        &url,
        &[
            "service", "database", "import", "status", "v1", "m1", "8", "--wait",
        ],
    );
    assert_eq!(out.status.code(), Some(1));
    assert_eq!(String::from_utf8(out.stdout).unwrap(), "bad archive\n");
    assert!(
        String::from_utf8(out.stderr)
            .unwrap()
            .contains("Import 8 ended as error.")
    );
    server.join().unwrap();
}

#[test]
fn start_sources() {
    let (url, server) = serve_requests(
        vec![(
            "POST /api/v1/databases/d1/imports",
            response("202 Accepted", br#"{"id":9}"#),
        )],
        1,
    );
    let out = run(
        &url,
        &[
            "database",
            "import",
            "start",
            "d1",
            "--s3-storage-uuid",
            "s3a",
            "--s3-path",
            "/b/x.gz",
        ],
    );
    assert_eq!(text(&out), "Started the import.\n9\n");
    assert!(
        String::from_utf8_lossy(&out.stderr).contains("coolify database import status d1 9 --wait")
    );
    assert_eq!(
        server.join().unwrap()[0].1,
        r#"{"path":"/b/x.gz","s3_storage_uuid":"s3a","source":"s3"}"#
    );

    for args in [
        &["database", "import", "start", "d1"][..],
        &[
            "database",
            "import",
            "start",
            "d1",
            "--s3-storage-uuid",
            "s3a",
        ],
        &[
            "database",
            "import",
            "start",
            "d1",
            "--upload-id",
            "u1",
            "--server-path",
            "/x",
        ],
    ] {
        assert_eq!(
            run("http://127.0.0.1:1", args).status.code(),
            Some(2),
            "{args:?}"
        );
    }
}

#[test]
fn failed_import_without_output_and_untrackable_start() {
    for (route, args, reply, expected) in [
        (
            "GET /api/v1/databases/d1/imports/8",
            vec!["database", "import", "status", "d1", "8", "--wait"],
            br#"{"status":"error","output":""}"#.as_slice(),
            "no diagnostic output",
        ),
        (
            "POST /api/v1/databases/d1/imports",
            vec![
                "database",
                "import",
                "start",
                "d1",
                "--upload-id",
                "u1",
                "--wait",
            ],
            b"{}",
            "no activity ID",
        ),
    ] {
        let (url, server) = serve_requests(vec![(route, response("200 OK", reply))], 1);
        let out = run(&url, &args);
        assert_eq!(out.status.code(), Some(1));
        assert!(String::from_utf8_lossy(&out.stderr).contains(expected));
        server.join().unwrap();
    }
}

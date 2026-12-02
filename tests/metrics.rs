//! `metrics` and `traffic` (Coolify v4.8), and the lists that v4.8 sends
//! without the object around them.
mod common;

use common::{Fixture, exchange};
use serde_json::Value;

fn stdout(out: &std::process::Output) -> String {
    String::from_utf8(out.stdout.clone()).unwrap()
}

const SERVER_METRICS: &str = r#"{"cpu":[[1,10.0],[2,30.0]],"memory":[[1,50.5]],
    "disk":{"/var":[[1,70.0]],"/":[[1,40.0],[2,42.0]]},"network":{"rx":[[1,1000]],"tx":null},
    "load":{"load1":[[1,0.5]],"load5":[[1,0.25]],"load15":[]}}"#;

#[test]
fn server_metrics_sums_up_each_series() {
    let (out, line, _) = exchange(
        &[
            "server",
            "metrics",
            "s1",
            "--minutes",
            "60",
            "--types",
            "cpu,memory,disk,network,load,cpu",
        ],
        "",
        "200 OK",
        SERVER_METRICS,
    );
    assert!(out.status.success(), "{:?}", out.stderr);
    assert_eq!(
        line,
        "GET /api/v1/servers/s1/metrics?minutes=60&types=cpu,memory,disk,network,load HTTP/1.1"
    );
    assert_eq!(
        stdout(&out),
        "SERIES\tUNIT\tPOINTS\tLATEST\tAVERAGE\tMAX\n\
         cpu\t%\t2\t30.00\t20.00\t30.00\n\
         memory\t%\t1\t50.50\t50.50\t50.50\n\
         disk /\t%\t2\t42.00\t41.00\t42.00\n\
         disk /var\t%\t1\t70.00\t70.00\t70.00\n\
         network rx\tB/s\t1\t1000.00\t1000.00\t1000.00\n\
         network tx\tB/s\t0\t\t\t\n\
         load1\t\t1\t0.50\t0.50\t0.50\n\
         load5\t\t1\t0.25\t0.25\t0.25\n\
         load15\t\t0\t\t\t\n"
    );
}

#[test]
fn metrics_json_is_the_answer_of_coolify() {
    let (out, line, _) = exchange(
        &["server", "metrics", "s1", "--format", "json"],
        "",
        "200 OK",
        SERVER_METRICS,
    );
    assert!(out.status.success(), "{:?}", out.stderr);
    // Without --types, Coolify sends its default: cpu and memory.
    assert_eq!(line, "GET /api/v1/servers/s1/metrics HTTP/1.1");
    let value: Value = serde_json::from_str(&stdout(&out)).unwrap();
    assert_eq!(value["memory"][0][1], 50.5);
}

#[test]
fn container_metrics_take_a_time_window() {
    let answer = r#"{"cpu":[[1,1.5]],"memory":[[1,256.0]]}"#;
    let (out, line, _) = exchange(
        &[
            "app",
            "metrics",
            "a1",
            "--from",
            "2026-11-20T08:00:00+01:00",
            "--to",
            "2026-11-20T09:00:00Z",
        ],
        "",
        "200 OK",
        answer,
    );
    assert!(out.status.success(), "{:?}", out.stderr);
    assert_eq!(
        line,
        "GET /api/v1/applications/a1/metrics?from=2026-11-20T08%3A00%3A00%2B01%3A00&to=2026-11-20T09%3A00%3A00Z HTTP/1.1"
    );
    assert!(stdout(&out).ends_with("memory\tMB\t1\t256.00\t256.00\t256.00\n"));

    let (out, line, _) = exchange(&["database", "metrics", "d1"], "", "200 OK", answer);
    assert!(out.status.success(), "{:?}", out.stderr);
    assert_eq!(line, "GET /api/v1/databases/d1/metrics HTTP/1.1");
}

#[test]
fn a_window_that_coolify_refuses_is_refused_first() {
    let f = Fixture::new("http://127.0.0.1:1");
    for args in [
        &[
            "server",
            "metrics",
            "s1",
            "--minutes",
            "5",
            "--from",
            "2026-11-20T08:00:00Z",
        ][..],
        &["app", "metrics", "a1", "--to", "2026-11-20T08:00:00Z"],
        &["app", "metrics", "a1", "--minutes", "0"],
        &["server", "metrics", "s1", "--types", "gpu"],
        &["app", "traffic", "a1", "--range", "1y"],
    ] {
        let out = f.run(args);
        assert_eq!(out.status.code(), Some(2), "{args:?}");
    }
}

#[test]
fn traffic_lists_paths_and_breakdowns() {
    let answer = r#"{"enabled":true,"range":"7d","overview":{"requests":120,"unique_visitors":30,
        "bytes_in":2048,"bytes_out":14365,"error_rate":2.5,"latency":{"p50":10,"p95":80.5,"p99":120},
        "status":{"s2xx":100,"s3xx":10,"s4xx":7,"s5xx":3}},
        "top_paths":[{"path":"/","domain":"shop.example","requests":90,"bytes_out":10240,"s4xx":1,"s5xx":0,"p95":50}],
        "breakdowns":{"country":[{"value":"DE","requests":60,"bytes_out":5000}],"browser":[{"value":"Firefox\u001b[31m","requests":40,"bytes_out":3000}]},
        "attribution":"IP geolocation by DB-IP"}"#;
    let (out, line, _) = exchange(
        &["app", "traffic", "a1", "--range", "7d"],
        "",
        "200 OK",
        answer,
    );
    assert!(out.status.success(), "{:?}", out.stderr);
    assert_eq!(
        line,
        "GET /api/v1/applications/a1/traffic?range=7d HTTP/1.1"
    );
    let text = stdout(&out);
    assert!(
        text.starts_with(
            "GROUP\tVALUE\tREQUESTS\tBYTES OUT\n\
             path\tshop.example/\t90\t10.0 KiB\n\
             browser\tFirefox"
        ),
        "{text}"
    );
    assert!(!text.contains('\u{1b}'), "{text}");
    assert!(text.ends_with("country\tDE\t60\t4.9 KiB\n"), "{text}");

    let off = r#"{"enabled":false,"range":"24h","overview":null}"#;
    let (out, line, _) = exchange(&["service", "traffic", "v1"], "", "200 OK", off);
    assert!(out.status.success(), "{:?}", out.stderr);
    assert_eq!(line, "GET /api/v1/services/v1/traffic?range=24h HTTP/1.1");
    assert_eq!(stdout(&out), "");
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

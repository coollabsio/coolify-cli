//! `server hetzner`, `digitalocean`, `vultr`, and `hostinger`.
mod common;

use common::{Fixture, response, serve_body};
use serde_json::{Value, json};
use std::process::Output;

fn call(args: &[&str], status: &str, body: &str) -> (Output, String, String) {
    let (url, server) = serve_body(response(status, body.as_bytes()));
    let f = Fixture::new(&url);
    let mut args = args.to_vec();
    args.extend(["--context", "second"]);
    let out = f.run(&args);
    let (head, sent) = server.join().unwrap();
    (out, head[0].clone(), sent)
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
fn lists_take_the_cloud_token() {
    let locations = r#"[{"id":1,"name":"fsn1","description":"Falkenstein DC Park 1","country":"DE","city":"Falkenstein","latitude":50.4,"longitude":12.3}]"#;
    let (out, line, _) = call(
        &["server", "hetzner", "locations", "t1"],
        "200 OK",
        locations,
    );
    assert_eq!(
        line,
        "GET /api/v1/hetzner/locations?cloud_provider_token_uuid=t1 HTTP/1.1"
    );
    assert_eq!(
        text(&out),
        "NAME\tCITY\tCOUNTRY\tDESCRIPTION\nfsn1\tFalkenstein\tDE\tFalkenstein DC Park 1\n"
    );
    let (out, line, _) = call(
        &[
            "server",
            "hetzner",
            "server-types",
            "t1",
            "--location",
            "fsn1",
        ],
        "200 OK",
        "[]",
    );
    text(&out);
    assert_eq!(
        line,
        "GET /api/v1/hetzner/server-types?cloud_provider_token_uuid=t1&location=fsn1 HTTP/1.1"
    );
    // DigitalOcean lists aren't described by the API: columns come from the data.
    let regions =
        r#"[{"slug":"fra1","name":"Frankfurt 1","available":true,"sizes":["s-1vcpu-1gb"]}]"#;
    let (out, line, _) = call(&["server", "do", "regions", "t1"], "200 OK", regions);
    assert_eq!(
        line,
        "GET /api/v1/digitalocean/regions?cloud_provider_token_uuid=t1 HTTP/1.1"
    );
    assert_eq!(
        text(&out),
        "SLUG\tNAME\tAVAILABLE\nfra1\tFrankfurt 1\ttrue\n"
    );
}

#[test]
fn create_sends_the_provider_fields() {
    let (out, line, sent) = call(
        &[
            "server",
            "hetzner",
            "create",
            "--cloud-token",
            "t1",
            "--location",
            "fsn1",
            "--server-type",
            "cx22",
            "--image",
            "114690387",
            "--private-key",
            "k1",
            "--enable-ipv6=false",
            "--firewall-ids",
            "7,8",
        ],
        "201 Created",
        r#"{"uuid":"s9","hetzner_server_id":42,"ip":"203.0.113.9"}"#,
    );
    assert_eq!(line, "POST /api/v1/servers/hetzner HTTP/1.1");
    assert_eq!(text(&out), "Created a server at Hetzner.\ns9\n");
    assert_eq!(
        serde_json::from_str::<Value>(&sent).unwrap(),
        json!({"cloud_provider_token_uuid": "t1", "private_key_uuid": "k1", "instant_validate": false,
            "location": "fsn1", "server_type": "cx22", "image": 114_690_387, "enable_ipv6": false,
            "hetzner_firewall_ids": [7, 8]})
    );
    let (out, line, sent) = call(
        &[
            "server",
            "vultr",
            "create",
            "--cloud-token",
            "t1",
            "--region",
            "fra",
            "--plan",
            "vc2-1c-1gb",
            "--os-id",
            "2284",
            "--private-key",
            "k1",
            "--ssh-key-ids",
            "a-1,b-2",
            "--validate",
        ],
        "201 Created",
        r#"{"uuid":"s8","vultr_instance_id":"v1","ip":"203.0.113.8"}"#,
    );
    text(&out);
    assert_eq!(line, "POST /api/v1/servers/vultr HTTP/1.1");
    let sent: Value = serde_json::from_str(&sent).unwrap();
    assert_eq!(sent["vultr_ssh_key_ids"], json!(["a-1", "b-2"]));
    assert_eq!(sent["instant_validate"], true);
    assert_eq!(sent["os_id"], 2284);
}

#[test]
fn hostinger_asks_and_reports_a_pending_payment() {
    let create = [
        "server",
        "hostinger",
        "create",
        "--cloud-token",
        "t1",
        "--item-id",
        "kvm1-usd-1m",
        "--data-center-id",
        "9",
        "--template-id",
        "1002",
        "--private-key",
        "k1",
    ];
    // A purchase needs --yes without a terminal; no request is sent.
    let f = Fixture::new("http://127.0.0.1:1");
    let mut args = create.to_vec();
    args.extend(["--context", "second"]);
    assert_eq!(f.run(&args).status.code(), Some(2));

    let mut args = create.to_vec();
    args.push("--yes");
    let (out, line, sent) = call(
        &args,
        "202 Accepted",
        r#"{"message":"Payment is processing."}"#,
    );
    assert_eq!(line, "POST /api/v1/servers/hostinger HTTP/1.1");
    assert_eq!(
        serde_json::from_str::<Value>(&sent).unwrap()["item_id"],
        "kvm1-usd-1m"
    );
    assert_eq!(out.status.code(), Some(1));
    let stderr = String::from_utf8(out.stderr).unwrap();
    assert!(
        stderr.starts_with("Hostinger didn't create a server yet: Payment is processing."),
        "{stderr}"
    );
    assert!(
        stderr.contains("hint: Check the order in your Hostinger account"),
        "{stderr}"
    );
    assert_eq!(String::from_utf8_lossy(&out.stdout), "");

    let catalog = r#"[{"id":"vps-kvm1","name":"KVM 1","metadata":{"cpus":"1","memory":"4096","disk_space":"51200"},
        "prices":[{"id":"kvm1-usd-1m","currency":"USD","price":1399,"first_period_price":499,"period":1,"period_unit":"month"}]}]"#;
    let (out, line, _) = call(&["server", "hostinger", "catalog", "t1"], "200 OK", catalog);
    assert_eq!(
        line,
        "GET /api/v1/hostinger/catalog?cloud_provider_token_uuid=t1 HTTP/1.1"
    );
    assert_eq!(
        text(&out),
        "ITEM ID\tPLAN\tCPUS\tMEMORY\tDISK\tPRICE\tFIRST PERIOD\tPERIOD\nkvm1-usd-1m\tKVM 1\t1\t4096\t51200\tUSD 13.99\tUSD 4.99\t1 month\n"
    );
}

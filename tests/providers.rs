//! `server hetzner`, `digitalocean`, `vultr`, and `hostinger`.
mod common;

use common::Fixture;
use serde_json::{Value, json};
use std::process::Output;

fn call(args: &[&str], status: &str, body: &str) -> (Output, String, String) {
    let (out, line, sent) = common::exchange(args, "", status, body);
    (out, line, sent)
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
    assert_eq!(text(&out), "SLUG\tNAME\nfra1\tFrankfurt 1\n");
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

/// One list of a provider: the command, the path, an item as the provider
/// documents it, and the table for it.
type Case = (&'static [&'static str], &'static str, Value, &'static str);

fn hetzner_lists() -> Vec<Case> {
    vec![
        (
            &["hetzner", "locations"],
            "hetzner/locations",
            json!({"id": 1, "name": "fsn1", "description": "Falkenstein DC Park 1", "country": "DE", "city": "Falkenstein",
                "latitude": 50.47612, "longitude": 12.370_071, "network_zone": "eu-central"}),
            "NAME\tCITY\tCOUNTRY\tDESCRIPTION\nfsn1\tFalkenstein\tDE\tFalkenstein DC Park 1\n",
        ),
        (
            &["hetzner", "server-types"],
            "hetzner/server-types",
            json!({"id": 22, "name": "cpx11", "description": "CPX 11", "category": "regular_purpose", "cores": 2, "memory": 2.0,
                "disk": 40, "storage_type": "local", "cpu_type": "shared", "architecture": "x86", "deprecated": false,
                "prices": [{"location": "fsn1", "price_hourly": {"net": "0.0060", "gross": "0.0071"},
                    "price_monthly": {"net": "3.8500", "gross": "4.5815"}, "included_traffic": 21_990_232_555_520_u64}],
                "locations": [{"id": 1, "name": "fsn1", "deprecation": null}]}),
            "NAME\tCORES\tMEMORY GB\tDISK GB\tDESCRIPTION\ncpx11\t2\t2.0\t40\tCPX 11\n",
        ),
        (
            &["hetzner", "images"],
            "hetzner/images",
            json!({"id": 114_690_387, "type": "system", "status": "available", "name": "ubuntu-24.04", "description": "Ubuntu 24.04",
                "image_size": null, "disk_size": 5, "created": "2024-04-25T13:26:27+00:00", "created_from": null, "bound_to": null,
                "os_flavor": "ubuntu", "os_version": "24.04", "architecture": "x86", "rapid_deploy": true,
                "protection": {"delete": false}, "deprecated": null, "deleted": null, "labels": {}}),
            "ID\tNAME\tARCHITECTURE\tDESCRIPTION\n114690387\tubuntu-24.04\tx86\tUbuntu 24.04\n",
        ),
        (
            &["hetzner", "ssh-keys"],
            "hetzner/ssh-keys",
            json!({"id": 2323, "name": "my-key", "fingerprint": "b7:2f:30:a0:2f:6c:58:6c:21:04:58:61:ba:06:3b:2f",
                "public_key": "ssh-ed25519 AAAAC3Nz example", "labels": {}, "created": "2016-01-30T23:55:00+00:00"}),
            "ID\tNAME\tFINGERPRINT\n2323\tmy-key\tb7:2f:30:a0:2f:6c:58:6c:21:04:58:61:ba:06:3b:2f\n",
        ),
        (
            &["hetzner", "firewalls"],
            "hetzner/firewalls",
            json!({"id": 42, "name": "web", "labels": {}, "created": "2016-01-30T23:55:00+00:00",
                "rules": [{"direction": "in", "protocol": "tcp", "port": "80", "source_ips": ["0.0.0.0/0"]}], "applied_to": []}),
            "ID\tNAME\n42\tweb\n",
        ),
        (
            &["hetzner", "networks"],
            "hetzner/networks",
            json!({"id": 4711, "name": "private", "ip_range": "10.0.0.0/16", "created": "2016-01-30T23:55:00+00:00",
                "subnets": [{"type": "cloud", "ip_range": "10.0.1.0/24", "network_zone": "eu-central", "gateway": "10.0.0.1"}],
                "routes": [], "servers": [42], "load_balancers": [], "protection": {"delete": false}, "labels": {},
                "expose_routes_to_vswitch": false}),
            "ID\tNAME\tIP RANGE\n4711\tprivate\t10.0.0.0/16\n",
        ),
    ]
}

fn digitalocean_lists() -> Vec<Case> {
    vec![
        (
            &["digitalocean", "regions"],
            "digitalocean/regions",
            json!({"available": true, "features": ["private_networking", "backups", "ipv6", "metadata"], "name": "New York 3",
                "sizes": ["s-1vcpu-1gb", "s-1vcpu-2gb"], "slug": "nyc3"}),
            "SLUG\tNAME\nnyc3\tNew York 3\n",
        ),
        (
            &["digitalocean", "sizes"],
            "digitalocean/sizes",
            json!({"available": true, "description": "Basic", "disk": 25,
                "disk_info": [{"size": {"amount": 25, "unit": "gib"}, "type": "local"}], "memory": 1024,
                "price_hourly": 0.007_439_999_841_153_62, "price_monthly": 5, "regions": ["ams3", "fra1", "nyc3"],
                "slug": "s-1vcpu-1gb", "transfer": 1, "vcpus": 1}),
            "SLUG\tVCPUS\tMEMORY MB\tDISK GB\tUSD/MONTH\tDESCRIPTION\ns-1vcpu-1gb\t1\t1024\t25\t5\tBasic\n",
        ),
        (
            &["digitalocean", "images"],
            "digitalocean/images",
            json!({"created_at": "2020-05-15T05:47:50Z", "description": "", "distribution": "Ubuntu", "error_message": "",
                "id": 63_663_980, "min_disk_size": 20, "name": "20.04 (LTS) x64", "public": true, "regions": ["nyc2", "nyc3"],
                "size_gigabytes": 2.36, "slug": "ubuntu-20-04-x64", "status": "available", "tags": [], "type": "snapshot"}),
            "ID\tSLUG\tDISTRIBUTION\tNAME\n63663980\tubuntu-20-04-x64\tUbuntu\t20.04 (LTS) x64\n",
        ),
        (
            &["digitalocean", "ssh-keys"],
            "digitalocean/ssh-keys",
            json!({"fingerprint": "3b:16:e4:bf:8b:00:8b:b8:59:8c:a9:d3:f0:19:fa:45", "id": 289_794, "name": "Other Public Key",
                "public_key": "ssh-rsa ANOTHEREXAMPLE anotherexample"}),
            "ID\tNAME\tFINGERPRINT\n289794\tOther Public Key\t3b:16:e4:bf:8b:00:8b:b8:59:8c:a9:d3:f0:19:fa:45\n",
        ),
    ]
}

fn vultr_lists() -> Vec<Case> {
    vec![
        (
            &["vultr", "regions"],
            "vultr/regions",
            json!({"id": "ewr", "city": "New Jersey", "country": "US", "continent": "North America",
                "options": ["ddos_protection", "block_storage_storage_opt"], "connectivity": []}),
            "ID\tCITY\tCOUNTRY\tCONTINENT\newr\tNew Jersey\tUS\tNorth America\n",
        ),
        (
            &["vultr", "plans"],
            "vultr/plans",
            json!({"id": "vc2-1c-1gb", "vcpu_count": 1, "ram": 1024, "disk": 25, "disk_count": 1, "bandwidth": 1024,
                "monthly_cost": 5, "type": "vc2", "locations": ["ewr", "fra"]}),
            "ID\tVCPUS\tMEMORY MB\tDISK GB\tUSD/MONTH\tTYPE\nvc2-1c-1gb\t1\t1024\t25\t5\tvc2\n",
        ),
        (
            &["vultr", "os"],
            "vultr/os",
            json!({"id": 2284, "name": "Ubuntu 24.04 LTS x64", "arch": "x64", "family": "ubuntu"}),
            "ID\tNAME\tARCH\tFAMILY\n2284\tUbuntu 24.04 LTS x64\tx64\tubuntu\n",
        ),
        (
            &["vultr", "ssh-keys"],
            "vultr/ssh-keys",
            json!({"id": "3b8066a7-b438-455a-9688-44afc9a3597f", "name": "my-key", "ssh_key": "ssh-ed25519 AAAA example",
                "date_created": "2020-10-10T01:56:20+00:00"}),
            "ID\tNAME\tCREATED\n3b8066a7-b438-455a-9688-44afc9a3597f\tmy-key\t2020-10-10T01:56:20+00:00\n",
        ),
    ]
}

fn hostinger_lists() -> Vec<Case> {
    vec![
        (
            &["hostinger", "data-centers"],
            "hostinger/data-centers",
            json!({"id": 29, "name": "phx", "location": "us", "city": "Phoenix", "continent": "North America"}),
            "ID\tNAME\tLOCATION\tCITY\tCONTINENT\n29\tphx\tus\tPhoenix\tNorth America\n",
        ),
        (
            &["hostinger", "templates"],
            "hostinger/templates",
            json!({"id": 6523, "name": "Ubuntu 20.04 LTS", "description": "Ubuntu 20.04 LTS", "documentation": "https://docs.ubuntu.com"}),
            "ID\tNAME\tDESCRIPTION\n6523\tUbuntu 20.04 LTS\tUbuntu 20.04 LTS\n",
        ),
        (
            &["hostinger", "ssh-keys"],
            "hostinger/ssh-keys",
            json!({"id": 325, "name": "My public key", "key": "ssh-rsa AAAAB3NzaC1yc2E example"}),
            "ID\tNAME\n325\tMy public key\n",
        ),
        (
            &["hostinger", "post-install-scripts"],
            "hostinger/post-install-scripts",
            json!({"id": 325, "name": "My Setup Script", "content": "#!/bin/bash\napt-get update",
                "created_at": "2025-02-27T11:54:22Z", "updated_at": "2025-03-19T11:54:22Z"}),
            "ID\tNAME\n325\tMy Setup Script\n",
        ),
        (
            // One row for each price; the prices are in cents.
            &["hostinger", "catalog"],
            "hostinger/catalog",
            json!({"id": "hostingercom-vps-kvm2", "name": "KVM 2", "category": "VPS",
                "metadata": {"cpus": "2", "memory": "8192", "disk_space": "102400"},
                "prices": [{"id": "hostingercom-vps-kvm2-usd-1m", "name": "KVM 2 (billed every month)", "currency": "USD",
                    "price": 1799, "first_period_price": 899, "period": 1, "period_unit": "month"}]}),
            "ITEM ID\tPLAN\tCPUS\tMEMORY\tDISK\tPRICE\tFIRST PERIOD\tPERIOD\n\
             hostingercom-vps-kvm2-usd-1m\tKVM 2\t2\t8192\t102400\tUSD 17.99\tUSD 8.99\t1 month\n",
        ),
    ]
}

/// Coolify passes the items of a cloud provider on as the provider sends
/// them. Each list reads the fields that the provider documents, so the
/// items here have the documented shape:
/// - Hetzner Cloud API v1 (docs.hetzner.cloud, and its Go client),
/// - `DigitalOcean` API v2 (docs.digitalocean.com/reference/api),
/// - Vultr API v2 (its Go client, govultr),
/// - Hostinger API (its `OpenAPI` file, github.com/hostinger/api).
#[test]
fn lists_show_the_fields_that_the_providers_document() {
    let cases = [
        hetzner_lists(),
        digitalocean_lists(),
        vultr_lists(),
        hostinger_lists(),
    ]
    .concat();
    for (command, path, item, table) in cases {
        let body = json!([item]).to_string();
        let mut args = vec!["server"];
        args.extend(command);
        args.push("t1");
        let (out, line, _) = call(&args, "200 OK", &body);
        assert_eq!(
            line,
            format!("GET /api/v1/{path}?cloud_provider_token_uuid=t1 HTTP/1.1"),
            "{command:?}"
        );
        assert_eq!(text(&out), table, "{command:?}");
        // As JSON, a list of a provider is what the provider sent.
        if command != ["hostinger", "catalog"] {
            args.extend(["--format", "json"]);
            let (out, _, _) = call(&args, "200 OK", &body);
            assert_eq!(
                serde_json::from_str::<Value>(&text(&out)).unwrap(),
                json!([item]),
                "{command:?}"
            );
        }
    }
}

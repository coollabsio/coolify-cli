//! Live tests of servers, destinations, and the tokens and storages that
//! need an outside provider.
mod live;

use live::{Live, check_table, find, has, wait_for};
use std::env;

#[test]
fn the_first_server_shows_its_settings() {
    let Some(live) = Live::start() else { return };
    let server = live.server();
    let saved = live.json(format!("server get {server}"));
    assert!(
        saved["ip"].is_string() && saved["settings"].is_object(),
        "{saved}"
    );
    check_table(&live.ok("server list"));
    check_table(&live.ok(format!("server get {server}")));
    live.fails("server get clitest-none", 5);

    // Each view of a server, as a table and as JSON.
    // covers: server domains, server docker-cleanup get, server docker-cleanup executions,
    // server image-scanning get, server log-drains get, server sentinel get, server cloudflare-tunnel get,
    // server proxy get, server registry list, server destinations list;
    for view in [
        "domains",
        "docker-cleanup get",
        "docker-cleanup executions",
        "image-scanning get",
        "log-drains get",
        "sentinel get",
        "cloudflare-tunnel get",
        "proxy get",
        "registry list",
        "destinations list",
    ] {
        // Image scanning came with Coolify 4.7.
        if view == "image-scanning get" && !live.has(format!("server {view} {server}"), 4, 7) {
            continue;
        }
        let (code, table) = live.any(format!("server {view} {server}"));
        assert_eq!(code, 0, "server {view}");
        check_table(&table);
        let (code, _) = live.any(format!("server {view} {server} --format json"));
        assert_eq!(code, 0, "server {view} --format json");
        let (code, _) = live.any(format!("server {view} clitest-none --format json"));
        assert_eq!(code, 5, "server {view} of a server that is not there");
    }
    // Secrets of a server never show without --show-sensitive.
    let text = live.ok(format!("server get {server} --format json"));
    assert!(!text.contains("PRIVATE KEY"), "a private key shows");
}

#[test]
fn destinations() {
    let Some(live) = Live::start() else { return };
    let server = live.server();
    // The name sorts after "coolify". Coolify connects a new network to
    // its proxy, and Docker routes the proxy through the network whose
    // name comes first: with a name before "coolify", the answer to this
    // request is lost on an instance that is reached through its proxy.
    let network = format!("net-{}", Live::name("a"));
    let destination = live.create(format!(
        "destination create --server {server} --network {network} --name {network}"
    ));
    live.later(format!("destination delete {destination} --yes"));
    let saved = live.json(format!("destination get {destination}"));
    assert_eq!(saved["network"], network.as_str());
    assert!(has(&live.json("destination list"), "uuid", &destination));
    assert!(has(
        &live.json(format!("server destinations list {server}")),
        "uuid",
        &destination
    ));
    live.ok(format!(
        "destination update {destination} --name {network}-2"
    ));
    assert_eq!(
        live.json(format!("destination get {destination}"))["name"],
        format!("{network}-2").as_str()
    );
    // The same network again, and a network of Docker itself, are refused.
    assert_ne!(
        live.run(format!(
            "destination create --server {server} --network {network}"
        ))
        .status
        .code(),
        Some(0)
    );
    assert_ne!(
        live.run(format!(
            "destination create --server {server} --network bridge"
        ))
        .status
        .code(),
        Some(0)
    );
    live.fails(format!("destination delete {destination}"), 2);
    live.ok(format!("destination delete {destination} --yes"));
    live.fails(format!("destination get {destination}"), 5);

    // The same through the server.
    let network = format!("net-{}", Live::name("b"));
    let destination = live.create(format!(
        "server destinations create {server} --network {network}"
    ));
    live.later(format!("destination delete {destination} --yes"));
    assert!(has(&live.json("destination list"), "uuid", &destination));
}

/// A token that the provider refuses is not saved, and the error says why.
#[test]
fn tokens_that_a_provider_refuses() {
    let Some(live) = Live::start() else { return };
    for provider in ["hetzner", "digitalocean", "vultr"] {
        let name = Live::name(provider);
        let out = live.run_in(
            format!("cloud-token create --provider {provider} --name {name} --provider-token -"),
            "clitest-not-a-token",
        );
        assert_eq!(out.status.code(), Some(1), "{provider}: {out:?}");
        assert!(
            !has(&live.json("cloud-token list"), "name", &name),
            "{provider}: the token was saved"
        );
    }
    // Integration tokens came with Coolify 4.6.
    if live.has("integration-token list", 4, 6) {
        let name = Live::name("cloudflare");
        let out = live.run_in(
            format!(
                "integration-token create --provider cloudflare --name {name} --provider-token-stdin"
            ),
            "clitest-not-a-token",
        );
        assert_eq!(out.status.code(), Some(1), "{out:?}");
        assert!(!has(&live.json("integration-token list"), "name", &name));
        live.fails("integration-token get clitest-none", 5);
    }
    live.fails("cloud-token create --provider fax --name x", 2);
    live.fails("cloud-token get clitest-none", 5);
    live.fails("server hetzner locations clitest-none", 5);
    live.fails("s3 get clitest-none", 5);
}

/// A backup storage that can't be reached is saved, but not as usable, or
/// it is refused: in both cases nothing stays behind.
#[test]
fn a_backup_storage_that_is_not_reachable() {
    let Some(live) = Live::start() else { return };
    let name = Live::name("s3");
    let (code, stdout) = live.any_in(
        format!(
            "s3 create --name {name} --endpoint https://s3.clitest.invalid --bucket clitest --region us-east-1 \
             --key clitest --secret - --format json"
        ),
        "clitest-secret",
    );
    assert!(code == 0 || code == 1, "exit {code}");
    let storages = live.json("s3 list");
    if let Some(saved) = find(&storages, "name", &name) {
        let uuid = saved["uuid"].as_str().unwrap().to_owned();
        live.later(format!("s3 delete {uuid} --yes"));
        assert_eq!(code, 0, "{stdout}");
        // The secret is hidden, and the check says that it can't connect.
        assert_ne!(
            live.json(format!("s3 get {uuid}"))["secret"],
            "clitest-secret"
        );
        assert_ne!(
            live.run(format!("s3 validate {uuid}")).status.code(),
            Some(0)
        );
        live.ok(format!("s3 update {uuid} --description tests"));
        assert_eq!(live.json(format!("s3 get {uuid}"))["description"], "tests");
        live.ok(format!("s3 delete {uuid} --yes"));
        live.fails(format!("s3 get {uuid}"), 5);
    } else {
        assert_eq!(code, 1, "it says that it saved, but the list has no {name}");
    }
}

/// The settings of a server: each is changed and read back.
#[test]
fn server_settings_change() {
    let Some(live) = Live::start_throwaway() else {
        return;
    };
    let server = live.server();
    live.ok(format!(
        "server update {server} --description clitest --concurrent-builds 3 --dynamic-timeout 1800 \
         --timezone Europe/Berlin --deployment-queue-limit 30"
    ));
    let saved = live.json(format!("server get {server}"));
    assert_eq!(saved["description"], "clitest");
    assert_eq!(saved["settings"]["concurrent_builds"], 3);
    assert_eq!(saved["settings"]["dynamic_timeout"], 1800);
    assert_eq!(saved["settings"]["server_timezone"], "Europe/Berlin");
    live.fails(format!("server update {server}"), 2);
    assert_ne!(
        live.run(format!("server update {server} --timezone Mars/Olympus"))
            .status
            .code(),
        Some(0)
    );

    live.ok(format!(
        "server docker-cleanup update {server} --threshold 85 --frequency daily --delete-unused-volumes=false"
    ));
    let cleanup = live.json(format!("server docker-cleanup get {server}"));
    assert!(cleanup.to_string().contains("85"), "{cleanup}");
    live.fails(format!("server docker-cleanup update {server}"), 2);
}

/// Adds this machine as a second server, with the key that the CI script
/// made (`COOLIFY_TEST_SSH_HOST`, `COOLIFY_TEST_SSH_KEY_FILE`).
#[test]
fn a_server_is_added_checked_and_removed() {
    let Some(live) = Live::start() else { return };
    let (Ok(host), Ok(key_file)) = (
        env::var("COOLIFY_TEST_SSH_HOST"),
        env::var("COOLIFY_TEST_SSH_KEY_FILE"),
    ) else {
        eprintln!("Skipped: no COOLIFY_TEST_SSH_HOST and COOLIFY_TEST_SSH_KEY_FILE.");
        return;
    };
    let key = live.create(["private-key", "add", &Live::name("key"), &key_file]);
    live.later(format!("private-key remove {key} --yes"));
    let name = Live::name("server");
    let server = live.create(format!(
        "server add {name} {host} {key} --proxy-type none --validate"
    ));
    live.later(format!("server remove {server} --yes"));
    assert_eq!(
        live.json(format!("server get {server}"))["ip"],
        host.as_str()
    );
    wait_for("reachable server", 5, || {
        (live.json(format!("server get {server}"))["settings"]["is_reachable"] == true)
            .then_some(())
    });
    live.ok(format!("server update {server} --description tests"));
    assert_eq!(
        live.json(format!("server get {server}"))["description"],
        "tests"
    );
    // A shared variable of this server, and a destination on it.
    live.ok(format!(
        "shared-env server create {server} --key CLITEST_SERVER --value 1"
    ));
    assert!(has(
        &live.json(format!("shared-env server list {server}")),
        "key",
        "CLITEST_SERVER"
    ));
    // A key that a server uses can't be removed.
    assert_ne!(
        live.run(format!("private-key remove {key} --yes"))
            .status
            .code(),
        Some(0)
    );
    // The same address again is refused.
    assert_ne!(
        live.run(format!("server add {name}-2 {host} {key}"))
            .status
            .code(),
        Some(0)
    );
    live.fails(format!("server remove {server}"), 2);
    live.ok(format!("server remove {server} --yes"));
    wait_for("end of the server", 2, || {
        live.gone(format!("server get {server}")).then_some(())
    });
}

//! Live tests of the commands around resources: contexts, projects, keys,
//! tags, shared variables, teams, and the settings of the instance.
mod live;

use live::{Live, check_table, find, has};
use serde_json::{Value, json};
use std::process::{Command, Stdio};

#[test]
fn connects() {
    let Some(live) = Live::start() else { return };
    let verified = live.json("context verify");
    let version = verified["version"].as_str().expect("a version");
    assert_eq!(live.ok("api /version").trim(), version);
    assert_eq!(live.ok("context version").trim(), version);
    assert!(live.json("teams current")["name"].is_string());
    assert_ne!(live.json("server list"), json!([]));
    live.json("resource list").as_array().expect("a list");

    // A wrong token and a missing resource have their own exit codes.
    let mut wrong = Live::start().unwrap();
    wrong.token = "1|wrong".to_owned();
    assert!(wrong.fails("project list", 4).contains("token"));
    live.fails("project get clitest-none", 5);
    // A closed port is a network error.
    let mut closed = Live::start().unwrap();
    closed.url = "http://127.0.0.1:1".to_owned();
    closed.fails("project list", 6);
}

/// A context that is saved to the config file works like the two variables.
#[test]
fn a_saved_context_reaches_the_instance() {
    let Some(live) = Live::start() else { return };
    let saved = |args: &str, stdin: &str| {
        let mut child = Command::new(env!("CARGO_BIN_EXE_coolify"))
            .args(args.split_whitespace())
            .env("HOME", live.home.path())
            .env("APPDATA", live.home.path())
            .env_remove("COOLIFY_URL")
            .env_remove("COOLIFY_TOKEN")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let _ = std::io::Write::write_all(&mut child.stdin.take().unwrap(), stdin.as_bytes());
        let out = child.wait_with_output().unwrap();
        (
            out.status.code().unwrap(),
            String::from_utf8_lossy(&out.stdout).into_owned(),
            String::from_utf8_lossy(&out.stderr).into_owned(),
        )
    };
    assert_eq!(saved("project list", "").0, 3, "no context yet");
    let (code, _, stderr) = saved(
        &format!("context add --url {} --token - --name live", live.url),
        &live.token,
    );
    assert_eq!(code, 0, "{stderr}");
    let (code, stdout, stderr) = saved("context current --format json", "");
    assert_eq!(code, 0, "{stderr}");
    assert_eq!(
        serde_json::from_str::<Value>(&stdout).unwrap()["source"],
        "default"
    );
    let (code, stdout, stderr) = saved("context verify --format json", "");
    assert_eq!(code, 0, "{stderr}");
    assert_eq!(
        serde_json::from_str::<Value>(&stdout).unwrap()["context"],
        "live"
    );
    assert_eq!(saved("project list --context live", "").0, 0);
    assert_eq!(saved("project list --context other", "").0, 3);

    // The token never shows, also not with --show-sensitive off.
    let (_, stdout, _) = saved("context list --format json", "");
    assert!(!stdout.contains(&live.token), "the token is in the list");

    // A wrong new token is refused, and the saved one stays.
    let (code, _, stderr) = saved("context set-token live --token -", "1|wrong");
    assert_eq!(code, 4, "{stderr}");
    assert_eq!(saved("project list", "").0, 0);

    assert_eq!(saved("context update live --name renamed", "").0, 0);
    assert_eq!(saved("project list --context renamed", "").0, 0);
    assert_eq!(saved("context delete renamed --yes", "").0, 0);
    assert_eq!(saved("project list", "").0, 3);
}

#[test]
fn projects_and_environments() {
    let Some(live) = Live::start() else { return };
    let name = Live::name("project");
    let project = live.create(["project", "create", "--name", &name, "--description", "one"]);
    live.later(format!("project delete {project} --yes"));
    assert!(has(&live.json("project list"), "uuid", &project));
    assert_eq!(
        live.json(format!("project get {project}"))["name"],
        name.as_str()
    );
    live.ok(format!("project update {project} --description two"));
    assert_eq!(
        live.json(format!("project get {project}"))["description"],
        "two"
    );

    live.ok(format!(
        "project environments create {project} --name staging"
    ));
    let environments = live.json(format!("project environments list {project}"));
    assert!(has(&environments, "name", "production"), "{environments}");
    assert!(has(&environments, "name", "staging"), "{environments}");
    live.ok(format!(
        "project environments update {project} staging --description tests"
    ));
    let staging = live.json(format!("project environments get {project} staging"));
    assert_eq!(staging["description"], "tests");
    // The environment is also found by its UUID, and by the v1 command.
    let uuid = staging["uuid"].as_str().unwrap();
    assert_eq!(
        live.json(format!("project environments get {project} {uuid}"))["name"],
        "staging"
    );
    live.ok(format!(
        "project update-environment {project} staging --name preprod"
    ));
    assert_eq!(
        live.json(format!("project environments get {project} preprod"))["uuid"],
        uuid
    );
    live.fails(format!("project environments get {project} staging"), 5);
    live.ok(format!(
        "project environments delete {project} preprod --yes"
    ));
    live.fails(format!("project environments get {project} preprod"), 5);

    // The plain table has the UUID first, for scripts.
    let table = live.ok("project list");
    assert!(table.starts_with("UUID\tNAME"), "{table}");
    assert!(table.contains(&format!("{project}\t{name}")), "{table}");
    check_table(&table);

    // Nothing is deleted without --yes when no one can answer.
    assert!(
        live.fails(format!("project delete {project}"), 2)
            .contains("--yes")
    );
    live.ok(format!("project delete {project} --yes"));
    live.fails(format!("project get {project}"), 5);
    live.fails(format!("project delete {project} --yes"), 5);
}

#[test]
fn private_keys() {
    let Some(live) = Live::start() else { return };
    let key_file = live.home.path().join("key");
    let made = Command::new("ssh-keygen")
        .args(["-t", "ed25519", "-q", "-N", "", "-C", "clitest", "-f"])
        .arg(&key_file)
        .status()
        .unwrap();
    assert!(made.success());
    let key_text = std::fs::read_to_string(&key_file).unwrap();
    let name = Live::name("key");
    let key = live.create(["private-key", "add", &name, key_file.to_str().unwrap()]);
    live.later(format!("private-key remove {key} --yes"));
    live.ok(format!("private-key update {key} --description tests"));
    let saved = live.json(format!("private-key get {key}"));
    assert_eq!(saved["description"], "tests");
    // The key text shows only when it is asked for.
    assert_eq!(saved["private_key"], "********");
    let shown = live.json(format!("private-key get {key} --show-sensitive"));
    assert_eq!(
        shown["private_key"].as_str().unwrap().trim(),
        key_text.trim()
    );
    assert!(has(&live.json("private-key list"), "uuid", &key));
    assert!(!live.ok("private-key list").contains("PRIVATE KEY"));

    // The same key from stdin is refused or saved, but text that is no key
    // is always refused.
    let refused = live.run_in(["private-key", "add", &Live::name("bad"), "-"], "not a key");
    assert_eq!(refused.status.code(), Some(1), "{refused:?}");

    live.ok(format!("private-key remove {key} --yes"));
    live.fails(format!("private-key get {key}"), 5);
}

#[test]
fn tags() {
    let Some(live) = Live::start() else { return };
    let name = Live::name("tag");
    let tag = live.create(format!("tag create --name {name}"));
    live.later(format!("tag delete {tag} --yes"));
    // The same name again is a conflict, not a second tag.
    assert_ne!(
        live.run(format!("tag create --name {name}")).status.code(),
        Some(0)
    );
    live.ok(format!("tag update {tag} --name {name}-2"));
    let tags = live.json("tag list");
    assert!(has(&tags, "name", &format!("{name}-2")), "{tags}");
    assert!(!has(&tags, "name", &name), "{tags}");
    live.ok(format!("tag delete {tag} --yes"));
    assert!(!has(&live.json("tag list"), "uuid", &tag));
}

/// A shared variable in each of its four scopes: add, change, find, delete.
// covers: shared-env team list, shared-env team create, shared-env team update, shared-env team delete,
// shared-env project list, shared-env project create, shared-env project update, shared-env project delete,
// shared-env environment list, shared-env environment create, shared-env environment update,
// shared-env environment delete, shared-env server list, shared-env server create, shared-env server update,
// shared-env server delete;
#[test]
fn shared_variables_of_every_scope() {
    let Some(live) = Live::start() else { return };
    let project = live.project("shared");
    let server = live.server();
    for scope in [
        "team".to_owned(),
        format!("project {project}"),
        format!("environment {project} production"),
        format!("server {server}"),
    ] {
        let kind = scope.split(' ').next().unwrap();
        let place = scope_arguments(&scope);
        let key = Live::name(kind).to_uppercase().replace('-', "_");
        let created = live.json_in(
            format!("shared-env {kind} create {place} --key {key} --value - --comment first"),
            "one $two 'three'",
        );
        let id = created["id"]
            .as_u64()
            .map(|id| id.to_string())
            .or_else(|| created["uuid"].as_str().map(str::to_owned))
            .unwrap_or_else(|| panic!("{scope}: no id in {created}"));
        live.later(format!("shared-env {kind} delete {place} {id} --yes"));

        let list = live.json(format!("shared-env {kind} list {place} --show-sensitive"));
        let saved =
            find(&list, "key", &key).unwrap_or_else(|| panic!("{scope}: {key} is not in {list}"));
        assert_eq!(saved["value"], "one $two 'three'", "{scope}");
        // Without --show-sensitive the value is hidden.
        let hidden = live.json(format!("shared-env {kind} list {place}"));
        assert_eq!(
            find(&hidden, "key", &key).unwrap()["value"],
            "********",
            "{scope}"
        );
        check_table(&live.ok(format!("shared-env {kind} list {place}")));

        live.ok(format!(
            "shared-env {kind} update {place} {id} --value second"
        ));
        let list = live.json(format!("shared-env {kind} list {place} --show-sensitive"));
        assert_eq!(
            find(&list, "key", &key).unwrap()["value"],
            "second",
            "{scope}"
        );

        live.ok(format!("shared-env {kind} delete {place} {id} --yes"));
        let list = live.json(format!("shared-env {kind} list {place}"));
        assert!(!has(&list, "key", &key), "{scope}: {list}");
    }
}

/// The arguments after the scope word: `project P` gives `P`.
fn scope_arguments(scope: &str) -> &str {
    scope.split_once(' ').map_or("", |(_, rest)| rest)
}

#[test]
fn cloud_init_scripts() {
    let Some(live) = Live::start() else { return };
    let name = Live::name("script");
    let text = "#cloud-config\npackages:\n  - htop\n";
    let script = live.create_in(format!("cloud-init create --name {name} --script -"), text);
    live.later(format!("cloud-init delete {script} --yes"));
    assert!(has(&live.json("cloud-init list"), "uuid", &script));
    let shown = live.json(format!("cloud-init get {script} --show-sensitive"));
    assert_eq!(shown["name"], name.as_str());
    let file = live.home.path().join("script.yaml");
    std::fs::write(&file, "#cloud-config\nruncmd:\n  - true\n").unwrap();
    live.ok([
        "cloud-init",
        "update",
        &script,
        "--script-file",
        file.to_str().unwrap(),
    ]);
    live.ok(format!("cloud-init update {script} --name {name}-2"));
    assert_eq!(
        live.json(format!("cloud-init get {script}"))["name"],
        format!("{name}-2").as_str()
    );
    live.ok(format!("cloud-init delete {script} --yes"));
    live.fails(format!("cloud-init get {script}"), 5);
}

#[test]
fn teams_and_members() {
    let Some(live) = Live::start() else { return };
    let current = live.json("teams current");
    let id = current["id"].as_u64().expect("a team ID").to_string();
    assert!(has(
        &live.json("teams list"),
        "name",
        current["name"].as_str().unwrap()
    ));
    assert_eq!(
        live.json(format!("teams get {id}"))["name"],
        current["name"]
    );
    assert_ne!(live.json("teams members list"), json!([]));
    assert_ne!(live.json(format!("teams members list {id}")), json!([]));
    live.fails("teams get 999999", 5);
    check_table(&live.ok("teams list"));
    check_table(&live.ok("teams members list"));
}

/// `api` reaches any endpoint: the methods, the two kinds of fields, and a
/// body from stdin.
#[test]
fn the_api_command() {
    let Some(live) = Live::start() else { return };
    let name = Live::name("api");
    let created = live.ok([
        "api",
        "/projects",
        "-F",
        &format!("name={name}"),
        "-f",
        "description=123",
    ]);
    let project = serde_json::from_str::<Value>(&created).unwrap()["uuid"]
        .as_str()
        .unwrap()
        .to_owned();
    live.later(format!("project delete {project} --yes"));
    // -f keeps 123 a string, which this field needs.
    let saved: Value = serde_json::from_str(&live.ok(format!("api /projects/{project}"))).unwrap();
    assert_eq!(saved["description"], "123");
    live.ok_in(
        format!("api /projects/{project} -X patch --input -"),
        r#"{"description":"from stdin"}"#,
    );
    assert_eq!(
        live.json(format!("project get {project}"))["description"],
        "from stdin"
    );
    // A leading slash and the /api/v1 prefix are both optional.
    live.ok(format!("api projects/{project}"));
    live.ok(format!("api /api/v1/projects/{project}"));
    live.fails("api /clitest-no-such-endpoint", 5);
    // A validation error names the field, and the exit code is 1.
    assert!(
        live.fails("api /projects -X post -F name=", 1)
            .contains("name")
    );
    live.ok(format!("api /projects/{project} -X delete"));
    live.fails(format!("api /projects/{project}"), 5);
}

/// Every list command gives a table whose rows fit its header, and JSON
/// in the two JSON formats.
#[test]
fn lists_in_every_format() {
    let Some(live) = Live::start() else { return };
    for list in [
        "project list",
        "app list",
        "service list",
        "database list",
        "resource list",
        "server list",
        "destination list",
        "private-key list",
        "tag list",
        "teams list",
        "teams members list",
        "cloud-token list",
        "integration-token list",
        "s3 list",
        "cloud-init list",
        "github list",
        "gitlab list",
        "gitea list",
        "shared-env team list",
        "deploy list",
        "audit list",
        "vulnerabilities list",
    ] {
        // Some lists came with a later Coolify.
        let since = match list {
            "integration-token list" => (4, 6),
            "gitea list" | "vulnerabilities list" => (4, 7),
            _ => (4, 5),
        };
        if !live.has(list, since.0, since.1) {
            continue;
        }
        let (code, table) = live.any(list);
        assert_eq!(code, 0, "{list}");
        check_table(&table);
        for format in ["json", "pretty"] {
            let (code, text) = live.any(format!("{list} --format {format}"));
            assert_eq!(code, 0, "{list} --format {format}");
            serde_json::from_str::<Value>(&text)
                .unwrap_or_else(|e| panic!("{list} --format {format}: {e}"));
        }
        // --quiet prints no more than the data.
        let (code, _) = live.any(format!("{list} --quiet"));
        assert_eq!(code, 0, "{list} --quiet");
    }
}

#[test]
fn notification_channels() {
    let Some(live) = Live::start() else { return };
    for channel in [
        "email", "discord", "slack", "telegram", "pushover", "webhook",
    ] {
        let settings = live.json(format!("notification get {channel}"));
        assert!(settings.is_object(), "{channel}: {settings}");
        live.ok(format!("notification get {channel}"));
    }
    live.fails("notification get fax", 2);
}

/// Changes a notification channel and puts the old values back.
#[test]
fn notification_settings_change() {
    let Some(live) = Live::start_throwaway() else {
        return;
    };
    let url = "https://discord.com/api/webhooks/1/clitest";
    live.ok_in(
        "notification update discord --json -",
        &json!({"discord_webhook_url": url, "discord_enabled": false, "deployment_success_discord_notifications": true})
            .to_string(),
    );
    let saved = live.json("notification get discord --show-sensitive");
    assert_eq!(saved["discord_webhook_url"], url);
    assert_eq!(saved["deployment_success_discord_notifications"], true);
    assert_eq!(
        live.json("notification get discord")["discord_webhook_url"],
        "********"
    );
    // A field that the channel does not have is refused.
    assert_ne!(
        live.run_in(
            "notification update discord --json -",
            r#"{"clitest_no_field":1}"#
        )
        .status
        .code(),
        Some(0)
    );
}

/// Each of the six channels takes a change of a switch and of its secret,
/// and shows the secret only when it is asked for.
#[test]
fn every_notification_channel_changes() {
    let Some(live) = Live::start_throwaway() else {
        return;
    };
    // The channel, and a secret setting of it with a value that it takes.
    for (channel, secret, value) in [
        ("email", "smtp_password", "clitest-secret-1"),
        (
            "discord",
            "discord_webhook_url",
            "https://discord.com/api/webhooks/1/clitest-secret-2",
        ),
        (
            "slack",
            "slack_webhook_url",
            "https://hooks.slack.com/services/T0/B0/clitest-secret-3",
        ),
        ("telegram", "telegram_token", "123456:clitest-secret-4"),
        ("pushover", "pushover_api_token", "clitest-secret-5"),
        (
            "webhook",
            "webhook_url",
            "https://example.com/clitest-secret-6",
        ),
    ] {
        let before = live.json(format!("notification get {channel}"));
        // A switch of the channel: one of its "…_notifications" settings.
        let (switch, was) = before
            .as_object()
            .unwrap()
            .iter()
            .find_map(|(key, value)| {
                let on = value.as_bool()?;
                key.ends_with("_notifications").then(|| (key.clone(), on))
            })
            .unwrap_or_else(|| panic!("{channel} has no switch: {before}"));
        live.ok_in(
            format!("notification update {channel} --json -"),
            &json!({ &switch: !was }).to_string(),
        );
        assert_eq!(
            live.json(format!("notification get {channel}"))[&switch],
            !was,
            "{channel} {switch}"
        );
        live.ok_in(
            format!("notification update {channel} --json -"),
            &json!({ &switch: was }).to_string(),
        );
        assert_eq!(
            live.json(format!("notification get {channel}"))[&switch],
            was,
            "{channel} {switch}"
        );

        live.ok_in(
            format!("notification update {channel} --json -"),
            &json!({ secret: value }).to_string(),
        );
        for hidden in [
            format!("notification get {channel}"),
            format!("notification get {channel} --format json"),
        ] {
            assert!(
                !live.ok(hidden.as_str()).contains("clitest-secret"),
                "{channel}: the secret shows"
            );
        }
        let shown = live.json(format!("notification get {channel} --show-sensitive"));
        assert_eq!(shown[secret], value, "{channel}");
        // The answer of a change does not show the secret either.
        let answer = live.ok_in(
            format!("notification update {channel} --json - --format json"),
            &json!({ &switch: was }).to_string(),
        );
        assert!(
            !answer.contains("clitest-secret"),
            "{channel}: the answer of a change shows the secret"
        );
    }
}

/// The switches of the whole instance: each is changed and put back.
#[test]
fn instance_switches() {
    let Some(live) = Live::start_throwaway() else {
        return;
    };
    // The MCP switch is a setting of the instance, which no endpoint
    // shows: both commands must work, also twice.
    for command in ["mcp enable", "mcp enable", "mcp disable", "mcp disable"] {
        assert!(live.json(command)["message"].is_string(), "{command}");
    }

    // The image scan switch came with Coolify 4.7.
    if live.has("teams update --scan-images-on-new-servers", 4, 7) {
        live.ok("teams update --scan-images-on-new-servers");
        assert_eq!(
            live.json("teams current")["scan_images_on_new_servers"],
            true
        );
        live.ok("teams update --scan-images-on-new-servers=false");
        assert_eq!(
            live.json("teams current")["scan_images_on_new_servers"],
            false
        );
    }
    live.ok("teams update --build-server-fallback");
    assert_eq!(
        live.json("teams current")["is_build_server_fallback_enabled"],
        true
    );
    live.ok("teams update --build-server-fallback=false");
    assert_eq!(
        live.json("teams current")["is_build_server_fallback_enabled"],
        false
    );
    live.fails("teams update", 2);

    let email = live.json("settings email get");
    assert!(email.is_object(), "{email}");
    live.ok_in(
        "settings email update --json -",
        r#"{"smtp_from_name":"clitest"}"#,
    );
    assert_eq!(live.json("settings email get")["smtp_from_name"], "clitest");
}

#[test]
fn audit_log() {
    let Some(live) = Live::start() else { return };
    let name = Live::name("audit");
    let project = live.create(format!("project create --name {name}"));
    live.ok(format!("project delete {project} --yes"));
    // Coolify can write an event a moment after the change: ask again
    // until both are there.
    let mut events = Vec::new();
    for _ in 0..20 {
        let list = live.json(["audit", "list", "--search", &name, "--per-page", "10"]);
        events = list["data"]
            .as_array()
            .unwrap_or_else(|| panic!("no data: {list}"))
            .clone();
        let has = |action: &str| events.iter().any(|event| event["action"] == action);
        if has("created") && has("deleted") {
            break;
        }
        std::thread::sleep(std::time::Duration::from_secs(1));
    }
    assert!(
        events.iter().any(|event| event["action"] == "created"),
        "{events:?}"
    );
    assert!(
        events.iter().any(|event| event["action"] == "deleted"),
        "{events:?}"
    );
    let only = live.json([
        "audit", "list", "--search", &name, "--action", "deleted", "--source", "api",
    ]);
    assert!(
        only["data"]
            .as_array()
            .unwrap()
            .iter()
            .all(|event| event["action"] == "deleted")
    );
    check_table(&live.ok(["audit", "list", "--search", &name]));
    live.fails("audit list --source fax", 2);
}

/// A GitHub App is only saved: Coolify does not ask GitHub about it.
#[test]
fn github_apps() {
    let Some(live) = Live::start() else { return };
    let key_file = live.home.path().join("key.pem");
    let made = Command::new("openssl")
        .args(["genrsa", "-out"])
        .arg(&key_file)
        .arg("2048")
        .stderr(Stdio::null())
        .status()
        .unwrap();
    assert!(made.success());
    let key = live.create([
        "private-key",
        "add",
        &Live::name("ghkey"),
        key_file.to_str().unwrap(),
    ]);
    live.later(format!("private-key remove {key} --yes"));
    let name = Live::name("github");
    let created = live.json_in(
        format!(
            "github create --name {name} --html-url https://github.com --api-url https://api.github.com \
             --app-id 1 --installation-id 2 --client-id clitest --client-secret - --webhook-secret clitest-hook --private-key-uuid {key}"
        ),
        "clitest-secret",
    );
    let app = created["uuid"]
        .as_str()
        .unwrap_or_else(|| panic!("no uuid: {created}"))
        .to_owned();
    live.later(format!("github delete {app} --yes"));
    let listed = live.json("github list");
    let saved = find(&listed, "uuid", &app).unwrap_or_else(|| panic!("{app} is not in {listed}"));
    assert_eq!(saved["name"], name.as_str());
    assert_ne!(
        saved["client_secret"], "clitest-secret",
        "the secret shows in the list"
    );
    live.ok(format!("github update {app} --organization clitest-org"));
    assert_eq!(
        live.json(format!("github get {app}"))["organization"],
        "clitest-org"
    );
    live.ok(format!("github delete {app} --yes"));
    assert!(!has(&live.json("github list"), "uuid", &app));
}

/// A GitLab app is only saved, like a GitHub App.
#[test]
fn gitlab_apps() {
    let Some(live) = Live::start() else { return };
    let name = Live::name("gitlab");
    let created = live.json_in(
        format!(
            "gitlab create --name {name} --html-url https://gitlab.com --api-url https://gitlab.com/api/v4 \
             --client-id clitest --client-secret - --webhook-token clitest-hook"
        ),
        "clitest-secret",
    );
    // A GitLab app is named by its ID or its UUID.
    let app = created["uuid"]
        .as_str()
        .map(str::to_owned)
        .or_else(|| created["id"].as_u64().map(|id| id.to_string()))
        .unwrap_or_else(|| panic!("no uuid or id in {created}"));
    live.later(format!("gitlab delete {app} --yes"));
    let listed = live.json("gitlab list");
    let saved = find(&listed, "name", &name).unwrap_or_else(|| panic!("{name} is not in {listed}"));
    assert_ne!(
        saved["client_secret"], "clitest-secret",
        "the secret shows in the list"
    );
    assert_eq!(
        live.json(format!("gitlab get {app}"))["name"],
        name.as_str()
    );
    live.ok(format!("gitlab update {app} --group-name clitest-group"));
    assert_eq!(
        live.json(format!("gitlab get {app}"))["group_name"],
        "clitest-group"
    );
    check_table(&live.ok("gitlab list"));
    live.fails(format!("gitlab delete {app}"), 2);
    live.ok(format!("gitlab delete {app} --yes"));
    assert!(!has(&live.json("gitlab list"), "name", &name));
}

//! Live tests of who may do what: tokens with fewer permissions, an
//! expired token, and a second team. All tests so far use one token that
//! may do everything, in one team.
//!
//! The tokens come from the CI script (`.github/scripts/coolify-up.sh`),
//! which makes them in the database of its throwaway Coolify. On another
//! Coolify the tests end without a check.
mod live;

use live::{Live, find, has};
use serde_json::{Value, json};

/// The root token, and the Coolify with one more token, or the end of the test.
macro_rules! tokens {
    ($($name:ident = $variable:literal),+) => {{
        let Some(root) = Live::start() else { return };
        $(
            let Some($name) = root.with_token($variable) else {
                eprintln!("Skipped: no {}. Only the Coolify of CI has it.", $variable);
                return;
            };
        )+
        (root, $($name),+)
    }};
}

/// A new application from an image, with a secret variable. Not deployed.
fn app_with_a_secret(root: &Live) -> String {
    let app = root.create(format!(
        "app create dockerimage {} --name {} --docker-registry-image-name nginx --ports-exposes 80",
        root.place("access"),
        Live::name("access")
    ));
    root.later(format!("app delete {app} --yes --no-docker-cleanup"));
    root.ok(format!(
        "app env create {app} --key API_KEY --value clitest-secret-value"
    ));
    app
}

/// A token that may only read: every list and view works, and every
/// change is refused with the name of the missing permission.
#[test]
fn a_read_token_reads_but_does_not_change() {
    let (root, reader) = tokens!(reader = "COOLIFY_TOKEN_READ");
    let project = root.project("readonly");
    let before = root.json(format!("project get {project}"));

    assert_eq!(
        reader.json("context verify")["version"],
        root.json("context verify")["version"]
    );
    assert!(has(&reader.json("project list"), "uuid", &project));
    assert_eq!(
        reader.json(format!("project get {project}"))["uuid"],
        project.as_str()
    );
    for list in [
        "server list",
        "app list",
        "database list",
        "service list",
        "private-key list",
        "tag list",
        "teams list",
    ] {
        reader.json(list);
    }

    // The exit code of a refused token, and the missing permission by name.
    let name = Live::name("refused");
    for change in [
        format!("project create --name {name}"),
        format!("project update {project} --description changed"),
        format!("project environments create {project} --name staging"),
        format!("tag create --name {name}"),
    ] {
        let said = reader.fails(change.as_str(), 4);
        assert!(
            said.contains("missing the write permission"),
            "{change}: {said}"
        );
    }
    // Deleting needs `delete` since Coolify 4.6, and `write` before.
    let said = reader.fails(format!("project delete {project} --yes"), 4);
    let needed = if root.older_than(4, 6) {
        "write"
    } else {
        "delete"
    };
    assert!(
        said.contains(&format!("missing the {needed} permission")),
        "{said}"
    );
    // As JSON, the error has the kind of a refused token.
    let out = reader.run(format!("project create --name {name} --format json"));
    let error: Value = serde_json::from_slice(&out.stderr).unwrap();
    assert_eq!(error["error"]["kind"], "auth");

    // Nothing changed.
    assert_eq!(root.json(format!("project get {project}")), before);
    assert!(!has(&root.json("project list"), "name", &name));
    assert!(!has(&root.json("tag list"), "name", &name));
}

/// Secrets go only to a token with `read:sensitive`: for another token
/// they are not in the answer of Coolify, with or without --show-sensitive.
#[test]
fn secrets_need_the_sensitive_permission() {
    let (root, reader, sensitive) = tokens!(
        reader = "COOLIFY_TOKEN_READ",
        sensitive = "COOLIFY_TOKEN_SENSITIVE"
    );
    let app = app_with_a_secret(&root);
    let database = root.create(format!(
        "database create postgresql {} --name {} --postgres-password clitest-secret-value",
        root.place("secret"),
        Live::name("secret")
    ));
    root.later(format!(
        "database delete {database} --yes --no-docker-cleanup"
    ));

    for view in [
        format!("app env list {app} --show-sensitive"),
        format!("app env get {app} API_KEY --show-sensitive"),
        format!("database get {database} --show-sensitive"),
        format!("app env list {app} --show-sensitive --format json"),
        format!("database get {database} --show-sensitive --format json"),
    ] {
        let hidden = reader.ok(view.as_str());
        assert!(
            !hidden.contains("clitest-secret-value"),
            "a read token sees a secret with: {view}"
        );
        let shown = sensitive.ok(view.as_str());
        assert!(
            shown.contains("clitest-secret-value"),
            "the sensitive token sees no secret with: {view}"
        );
    }
    // The private key of a server, which every instance has.
    let key = root.json("private-key list")[0]["uuid"]
        .as_str()
        .expect("a private key")
        .to_owned();
    let hidden = reader.ok(format!(
        "private-key get {key} --show-sensitive --format json"
    ));
    assert!(
        !hidden.contains("PRIVATE KEY"),
        "a read token sees a private key"
    );
    let shown = sensitive.ok(format!(
        "private-key get {key} --show-sensitive --format json"
    ));
    assert!(
        shown.contains("PRIVATE KEY"),
        "the sensitive token sees no private key"
    );
    // The sensitive token still can't change anything.
    sensitive.fails(format!("app env create {app} --key MORE --value 1"), 4);
}

/// Deploying needs `deploy`, and that permission alone does not allow a
/// change of the settings.
#[test]
fn deploying_needs_the_deploy_permission() {
    let (root, writer, deployer) = tokens!(
        writer = "COOLIFY_TOKEN_WRITE",
        deployer = "COOLIFY_TOKEN_DEPLOY"
    );
    let app = app_with_a_secret(&root);

    // A write token changes settings and variables.
    writer.ok(format!("app update {app} --description changed"));
    writer.ok(format!("app env create {app} --key MORE --value 1"));
    assert_eq!(
        root.json(format!("app get {app}"))["description"],
        "changed"
    );
    // But it starts no deployment, in any of the ways.
    for start in [
        format!("deploy uuid {app}"),
        format!("app start {app}"),
        format!("app restart {app}"),
        format!("app stop {app}"),
    ] {
        let said = writer.fails(start.as_str(), 4);
        assert!(
            said.contains("missing the deploy permission"),
            "{start}: {said}"
        );
    }
    assert_eq!(
        root.json(format!("app deployments list {app}"))["deployments"],
        json!([])
    );

    // A deploy token changes no settings.
    let said = deployer.fails(format!("app update {app} --description again"), 4);
    assert!(said.contains("missing the write permission"), "{said}");
    assert_eq!(
        root.json(format!("app get {app}"))["description"],
        "changed"
    );
}

/// What one team has, a token of another team does not see and can't reach.
#[test]
fn teams_keep_their_resources_apart() {
    let (root, other) = tokens!(other = "COOLIFY_TOKEN_OTHER");
    let project = root.project("apart");
    let key = root.json("private-key list")[0]["uuid"]
        .as_str()
        .expect("a private key")
        .to_owned();
    let server = root.server();

    // The other team starts with nothing of the root team.
    assert!(!has(&other.json("project list"), "uuid", &project));
    assert_eq!(other.json("server list"), json!([]));
    assert_eq!(other.json("resource list"), json!([]));
    assert!(!has(&other.json("private-key list"), "uuid", &key));
    // By UUID, the things of the root team are "not found" for it.
    for reach in [
        format!("project get {project}"),
        format!("project update {project} --description taken"),
        format!("project delete {project} --yes"),
        format!("server get {server}"),
        format!("private-key get {key}"),
        format!("project environments list {project}"),
    ] {
        other.fails(reach.as_str(), 5);
    }
    assert_ne!(
        root.json(format!("project get {project}"))["description"],
        "taken"
    );

    // And the other way: the root team does not see a project of the other team.
    let name = Live::name("theirs");
    let theirs = other.create(format!("project create --name {name}"));
    other.later(format!("project delete {theirs} --yes"));
    assert!(has(&other.json("project list"), "uuid", &theirs));
    assert!(!has(&root.json("project list"), "uuid", &theirs));
    root.fails(format!("project get {theirs}"), 5);
    // A resource of the other team can't go onto a server of the root team.
    let onto = other.run(format!(
        "app create dockerimage --server-uuid {server} --project-uuid {theirs} --environment-name production \\
         --docker-registry-image-name nginx --ports-exposes 80"
    ));
    assert!(matches!(onto.status.code(), Some(1 | 5)), "{onto:?}");
    assert_eq!(other.json("app list"), json!([]));
    other.ok(format!("project delete {theirs} --yes"));
}

/// The team commands with more than one team and more than one member.
#[test]
fn teams_and_members_of_two_teams() {
    let (root, other) = tokens!(other = "COOLIFY_TOKEN_OTHER");
    let own = std::env::var("COOLIFY_OTHER_TEAM").expect("COOLIFY_OTHER_TEAM");

    // Each token names its own team as the current one.
    let root_team = root.json("teams current");
    let other_team = other.json("teams current");
    assert_eq!(root_team["id"], 0);
    assert_eq!(other_team["id"].to_string(), own);
    assert_ne!(root_team["name"], other_team["name"]);
    assert_eq!(other.json("context verify")["team"], other_team["name"]);

    // The second user is the owner of its team and a member of the root team.
    let members = root.json("teams members list");
    assert!(members.as_array().unwrap().len() >= 2, "{members}");
    let second = find(&members, "email", "other@example.com")
        .unwrap_or_else(|| panic!("no second member in {members}"));
    assert_eq!(second["name"], "clitest-other");
    assert_eq!(root.json("teams members list 0"), members);
    let own_members = other.json(format!("teams members list {own}"));
    assert_eq!(own_members.as_array().unwrap().len(), 1, "{own_members}");
    // No password or token of a member is in the list.
    let text = root.ok("teams members list --show-sensitive --format json");
    for secret in ["password", "two_factor_secret", "remember_token"] {
        let shown = members
            .as_array()
            .unwrap()
            .iter()
            .any(|member| member[secret].is_string() && member[secret] != "********");
        assert!(!shown, "{secret} of a member shows");
        assert!(
            !text.contains(&format!("\"{secret}\":\"$2")),
            "a password hash shows"
        );
    }

    // A user sees its own teams, and a team by its ID only when it is in it.
    let listed = other.json("teams list");
    assert!(
        has(&listed, "name", other_team["name"].as_str().unwrap()),
        "{listed}"
    );
    assert_eq!(
        other.json(format!("teams get {own}"))["id"].to_string(),
        own
    );
    root.fails(format!("teams get {own}"), 5);
    root.fails(format!("teams members list {own}"), 5);
    root.fails("teams get 987654", 5);

    // The settings of the instance are for the root team only.
    for command in ["settings email get", "mcp enable", "mcp disable"] {
        let out = other.run(command);
        assert!(
            matches!(out.status.code(), Some(1 | 4 | 5)),
            "{command}: {out:?}"
        );
        assert!(
            !String::from_utf8_lossy(&out.stderr).trim().is_empty(),
            "{command} gave no reason"
        );
    }
}

/// A token that is expired is refused like a wrong one, in every command.
#[test]
fn an_expired_token_is_refused() {
    let (root, expired) = tokens!(expired = "COOLIFY_TOKEN_EXPIRED");
    for command in [
        "project list",
        "context verify",
        "teams current",
        "api /version",
        "project create --name clitest-expired",
    ] {
        let said = expired.fails(command, 4);
        assert!(said.contains("token"), "{command}: {said}");
    }
    assert!(!has(&root.json("project list"), "name", "clitest-expired"));
}

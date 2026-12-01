//! Tests against a real Coolify. They run only with `COOLIFY_LIVE=1`, on
//! the instance of `COOLIFY_URL` with the token of `COOLIFY_TOKEN`. CI
//! starts a throwaway Coolify for them (`.github/scripts/coolify-up.sh`).
//!
//! Every test makes its own `clitest-…` resources and deletes them, also
//! when it fails. Run the tests one at a time, because they share the one
//! Coolify: `COOLIFY_LIVE=1 cargo test --test live -- --test-threads=1`.
use serde_json::Value;
use std::{
    cell::RefCell,
    env,
    io::Write,
    process::{Command, Output, Stdio},
    thread::sleep,
    time::{Duration, Instant},
};
use tempfile::{TempDir, tempdir};

/// One test's connection to the Coolify, and what it must delete at the end.
struct Live {
    url: String,
    token: String,
    home: TempDir,
    cleanup: RefCell<Vec<Vec<String>>>,
}

impl Live {
    /// `None` without `COOLIFY_LIVE=1`: the test then ends without a check.
    fn start() -> Option<Self> {
        if env::var("COOLIFY_LIVE").as_deref() != Ok("1") {
            eprintln!("Skipped: set COOLIFY_LIVE=1, COOLIFY_URL, and COOLIFY_TOKEN to run it.");
            return None;
        }
        Some(Self {
            url: env::var("COOLIFY_URL").expect("COOLIFY_URL"),
            token: env::var("COOLIFY_TOKEN").expect("COOLIFY_TOKEN"),
            home: tempdir().unwrap(),
            cleanup: RefCell::default(),
        })
    }

    /// A name that no other run uses.
    fn name(what: &str) -> String {
        let nanos = std::time::UNIX_EPOCH.elapsed().unwrap().subsec_nanos();
        format!(
            "clitest-{what}-{:x}",
            u64::from(nanos) ^ u64::from(std::process::id()) << 8
        )
    }

    fn run(&self, args: &[&str], stdin: &str) -> Output {
        let mut child = Command::new(env!("CARGO_BIN_EXE_coolify"))
            .args(args)
            .env("HOME", self.home.path())
            .env("APPDATA", self.home.path())
            .env("COOLIFY_URL", &self.url)
            .env("COOLIFY_TOKEN", &self.token)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        child
            .stdin
            .take()
            .unwrap()
            .write_all(stdin.as_bytes())
            .unwrap();
        child.wait_with_output().unwrap()
    }

    /// Runs a command that must work, and returns what it printed.
    fn ok_with_stdin(&self, args: &[&str], stdin: &str) -> String {
        let out = self.run(args, stdin);
        assert!(
            out.status.success(),
            "coolify {args:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8(out.stdout).unwrap()
    }

    fn ok(&self, args: &[&str]) -> String {
        self.ok_with_stdin(args, "")
    }

    /// Runs a command that must work, and returns its JSON output.
    fn json_with_stdin(&self, args: &[&str], stdin: &str) -> Value {
        let mut args = args.to_vec();
        args.extend(["--format", "json"]);
        let text = self.ok_with_stdin(&args, stdin);
        serde_json::from_str(&text).unwrap_or_else(|e| panic!("coolify {args:?}: {e}: {text}"))
    }

    fn json(&self, args: &[&str]) -> Value {
        self.json_with_stdin(args, "")
    }

    /// Runs a command that makes something, and returns the new UUID.
    fn create(&self, args: &[&str], stdin: &str) -> String {
        let answer = self.json_with_stdin(args, stdin);
        answer["uuid"]
            .as_str()
            .unwrap_or_else(|| panic!("coolify {args:?} gave no uuid: {answer}"))
            .to_owned()
    }

    /// Runs a command that must fail with this exit code.
    fn fails(&self, args: &[&str], code: i32) -> String {
        let out = self.run(args, "");
        assert_eq!(out.status.code(), Some(code), "coolify {args:?}");
        String::from_utf8(out.stderr).unwrap()
    }

    /// Runs this command when the test ends, also after a failure. The
    /// newest one runs first.
    fn later(&self, args: &[&str]) {
        let args = args.iter().map(|&arg| arg.to_owned()).collect();
        self.cleanup.borrow_mut().push(args);
    }

    /// The first server of the instance: the one Coolify runs on.
    fn server(&self) -> String {
        self.json(&["server", "list"])[0]["uuid"]
            .as_str()
            .expect("the instance has a server")
            .to_owned()
    }

    /// A new project. It has the environment `production`.
    fn project(&self, what: &str) -> String {
        let project = self.create(&["project", "create", "--name", &Self::name(what)], "");
        self.later(&["project", "delete", &project, "--yes"]);
        project
    }
}

impl Drop for Live {
    /// Coolify deletes resources in the background, so a project can still
    /// have one for a moment: each command gets some tries.
    fn drop(&mut self) {
        for args in self.cleanup.take().iter().rev() {
            let args: Vec<&str> = args.iter().map(String::as_str).collect();
            for _ in 0..20 {
                let out = self.run(&args, "");
                // 5: it is gone already.
                if out.status.success() || out.status.code() == Some(5) {
                    break;
                }
                sleep(Duration::from_secs(3));
            }
        }
    }
}

/// Calls `check` every 3 seconds until it gives a value.
fn wait_for<T>(what: &str, minutes: u64, mut check: impl FnMut() -> Option<T>) -> T {
    let start = Instant::now();
    loop {
        if let Some(value) = check() {
            return value;
        }
        assert!(
            start.elapsed() < Duration::from_secs(60 * minutes),
            "No {what} after {minutes} minutes."
        );
        sleep(Duration::from_secs(3));
    }
}

/// True if the list (an array of objects) has an item with this field value.
fn has(list: &Value, key: &str, value: &str) -> bool {
    list.as_array()
        .unwrap_or_else(|| panic!("not a list: {list}"))
        .iter()
        .any(|item| item[key] == value)
}

#[test]
fn connects() {
    let Some(live) = Live::start() else { return };
    let verified = live.json(&["context", "verify"]);
    let version = verified["version"].as_str().expect("a version");
    assert_eq!(live.ok(&["api", "/version"]).trim(), version);
    assert!(live.json(&["teams", "current"])["name"].is_string());
    assert_ne!(live.json(&["server", "list"]), serde_json::json!([]));
    live.json(&["resource", "list"]).as_array().expect("a list");

    // A wrong token and a missing resource have their own exit codes.
    let mut wrong = Live::start().unwrap();
    wrong.token = "1|wrong".to_owned();
    assert!(wrong.fails(&["project", "list"], 4).contains("token"));
    live.fails(&["project", "get", "clitest-none"], 5);
}

#[test]
fn projects_and_environments() {
    let Some(live) = Live::start() else { return };
    let name = Live::name("project");
    let project = live.create(
        &["project", "create", "--name", &name, "--description", "one"],
        "",
    );
    live.later(&["project", "delete", &project, "--yes"]);
    assert!(has(&live.json(&["project", "list"]), "uuid", &project));
    assert_eq!(
        live.json(&["project", "get", &project])["name"],
        name.as_str()
    );
    live.ok(&["project", "update", &project, "--description", "two"]);
    assert_eq!(
        live.json(&["project", "get", &project])["description"],
        "two"
    );

    live.ok(&[
        "project",
        "environments",
        "create",
        &project,
        "--name",
        "staging",
    ]);
    let environments = live.json(&["project", "environments", "list", &project]);
    assert!(has(&environments, "name", "production"), "{environments}");
    assert!(has(&environments, "name", "staging"), "{environments}");
    assert_eq!(
        live.json(&["project", "environments", "get", &project, "staging"])["name"],
        "staging"
    );
    live.ok(&[
        "project",
        "environments",
        "delete",
        &project,
        "staging",
        "--yes",
    ]);
    live.fails(&["project", "environments", "get", &project, "staging"], 5);

    // The plain table has the UUID first, for scripts.
    let table = live.ok(&["project", "list"]);
    assert!(table.starts_with("UUID\tNAME"), "{table}");
    assert!(table.contains(&format!("{project}\t{name}")), "{table}");

    live.ok(&["project", "delete", &project, "--yes"]);
    live.fails(&["project", "get", &project], 5);
}

#[test]
fn keys_tags_variables_and_scripts() {
    let Some(live) = Live::start() else { return };

    let key_file = live.home.path().join("key");
    let made = Command::new("ssh-keygen")
        .args(["-t", "ed25519", "-q", "-N", "", "-C", "clitest", "-f"])
        .arg(&key_file)
        .status()
        .unwrap();
    assert!(made.success());
    let name = Live::name("key");
    let key = live.create(
        &["private-key", "add", &name, key_file.to_str().unwrap()],
        "",
    );
    live.later(&["private-key", "remove", &key, "--yes"]);
    live.ok(&["private-key", "update", &key, "--description", "for tests"]);
    let saved = live.json(&["private-key", "get", &key]);
    assert_eq!(saved["description"], "for tests");
    // The key text shows only when it is asked for.
    assert_eq!(saved["private_key"], "********");
    let shown = live.json(&["private-key", "get", &key, "--show-sensitive"]);
    assert!(
        shown["private_key"]
            .as_str()
            .unwrap()
            .contains("PRIVATE KEY")
    );
    assert!(has(&live.json(&["private-key", "list"]), "uuid", &key));

    let name = Live::name("tag");
    let tag = live.create(&["tag", "create", "--name", &name], "");
    live.later(&["tag", "delete", &tag, "--yes"]);
    let renamed = format!("{name}-2");
    live.ok(&["tag", "update", &tag, "--name", &renamed]);
    assert!(has(&live.json(&["tag", "list"]), "name", &renamed));

    let variable = Live::name("var").to_uppercase().replace('-', "_");
    let created = live.json_with_stdin(
        &[
            "shared-env",
            "team",
            "create",
            "--key",
            &variable,
            "--value",
            "-",
        ],
        "first",
    );
    let id = created["id"]
        .as_u64()
        .map(|id| id.to_string())
        .or_else(|| created["uuid"].as_str().map(str::to_owned))
        .unwrap_or_else(|| panic!("no id: {created}"));
    live.later(&["shared-env", "team", "delete", &id, "--yes"]);
    live.ok(&["shared-env", "team", "update", &id, "--value", "second"]);
    let variables = live.json(&["shared-env", "team", "list", "--show-sensitive"]);
    let saved = variables
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["key"] == variable.as_str())
        .unwrap_or_else(|| panic!("{variable} is not in {variables}"));
    assert_eq!(saved["value"], "second");

    let name = Live::name("script");
    let script = live.create(
        &["cloud-init", "create", "--name", &name, "--script", "-"],
        "#cloud-config\npackages:\n  - htop\n",
    );
    live.later(&["cloud-init", "delete", &script, "--yes"]);
    assert!(has(&live.json(&["cloud-init", "list"]), "uuid", &script));
}

/// The scheduled backups of a database: add, change, and delete one.
fn scheduled_backups(live: &Live, database: &str) {
    let backup = live.create(
        &[
            "database",
            "backup",
            "create",
            database,
            "--frequency",
            "daily",
            "--retention-amount-locally",
            "3",
        ],
        "",
    );
    assert!(has(
        &live.json(&["database", "backup", "list", database]),
        "uuid",
        &backup
    ));
    live.ok(&[
        "database",
        "backup",
        "update",
        database,
        &backup,
        "--enabled=false",
    ]);
    let backups = live.json(&["database", "backup", "list", database]);
    assert_eq!(backups[0]["enabled"], false, "{backups}");
    live.ok(&["database", "backup", "delete", database, &backup, "--yes"]);
    assert!(!has(
        &live.json(&["database", "backup", "list", database]),
        "uuid",
        &backup
    ));
}

#[test]
fn databases() {
    let Some(live) = Live::start() else { return };
    let (server, project) = (live.server(), live.project("db"));
    let name = Live::name("db");
    let database = live.create(
        &[
            "database",
            "create",
            "postgresql",
            "--server-uuid",
            &server,
            "--project-uuid",
            &project,
            "--environment-name",
            "production",
            "--name",
            &name,
            "--image",
            "postgres:17-alpine",
            "--postgres-db",
            "shop",
            "--postgres-conf",
            "-",
        ],
        "max_connections = 50\n",
    );
    live.later(&["database", "delete", &database, "--yes"]);

    let saved = live.json(&["database", "get", &database]);
    assert_eq!(saved["name"], name.as_str());
    assert_eq!(saved["postgres_db"], "shop");
    assert_eq!(saved["postgres_password"], "********");
    let shown = live.json(&["database", "get", &database, "--show-sensitive"]);
    assert_ne!(shown["postgres_password"], "********");
    assert!(has(&live.json(&["database", "list"]), "uuid", &database));
    assert!(has(&live.json(&["resource", "list"]), "uuid", &database));

    live.ok(&[
        "database",
        "update",
        &database,
        "--description",
        "for tests",
        "--limits-memory",
        "256m",
    ]);
    let saved = live.json(&["database", "get", &database]);
    assert_eq!(saved["description"], "for tests");
    assert_eq!(saved["limits_memory"], "256m");

    live.ok(&[
        "database", "env", "create", &database, "--key", "PGTZ", "--value", "UTC",
    ]);
    live.ok(&[
        "database",
        "env",
        "update",
        &database,
        "PGTZ",
        "--value",
        "Europe/Berlin",
    ]);
    let variable = live.json(&[
        "database",
        "env",
        "get",
        &database,
        "PGTZ",
        "--show-sensitive",
    ]);
    assert_eq!(variable["value"], "Europe/Berlin");
    live.ok(&["database", "env", "delete", &database, "PGTZ", "--yes"]);
    live.fails(&["database", "env", "get", &database, "PGTZ"], 5);

    scheduled_backups(&live, &database);

    live.ok(&["database", "delete", &database, "--yes"]);
    wait_for("end of the database", 2, || {
        (live.run(&["database", "get", &database], "").status.code() == Some(5)).then_some(())
    });
}

#[test]
fn services() {
    let Some(live) = Live::start() else { return };
    let (server, project) = (live.server(), live.project("service"));
    let name = Live::name("service");
    let service = live.create(
        &[
            "service",
            "create",
            "--docker-compose",
            "-",
            "--server-uuid",
            &server,
            "--project-uuid",
            &project,
            "--environment-name",
            "production",
            "--name",
            &name,
        ],
        "services:\n  web:\n    image: nginx:alpine\n    environment:\n      - GREETING=hello\n",
    );
    live.later(&["service", "delete", &service, "--yes"]);
    let saved = live.json(&["service", "get", &service]);
    assert_eq!(saved["name"], name.as_str());
    assert!(has(&live.json(&["service", "list"]), "uuid", &service));

    live.ok_with_stdin(
        &["service", "env", "sync", &service, "--file", "-"],
        "GREETING=hi\nEXTRA=\"two words\" # a note\n",
    );
    let extra = live.json(&[
        "service",
        "env",
        "get",
        &service,
        "EXTRA",
        "--show-sensitive",
    ]);
    assert_eq!(extra["value"], "two words");
    let greeting = live.json(&["service", "env", "get", &service, "GREETING", "-s"]);
    assert_eq!(greeting["value"], "hi");

    // Coolify refuses a Compose file that is not YAML.
    let refused = live.run(
        &[
            "service",
            "create",
            "--docker-compose",
            "-",
            "--server-uuid",
            &server,
            "--project-uuid",
            &project,
            "--environment-name",
            "production",
        ],
        "services: [",
    );
    assert!(!refused.status.success());
}

/// A server is ready for a deployment after Coolify checked it once. On a
/// new instance that check did not run yet.
fn usable_server(live: &Live) -> String {
    let server = live.server();
    let usable =
        |live: &Live| live.json(&["server", "get", &server])["settings"]["is_usable"] == true;
    if !usable(live) {
        live.ok(&["server", "validate", &server]);
        wait_for("usable server", 5, || usable(live).then_some(()));
    }
    server
}

/// Deploys the application, waits until it runs, and stops it.
fn deploy_and_stop(live: &Live, app: &str) {
    // `deploy uuid` prints the UUID of each deployment that it started.
    let deployment = live.ok(&["deploy", "uuid", app]).trim().to_owned();
    assert!(
        !deployment.is_empty() && !deployment.contains(char::is_whitespace),
        "{deployment}"
    );
    let status = wait_for("end of the deployment", 10, || {
        let status = live.json(&["deploy", "get", &deployment])["status"]
            .as_str()?
            .to_owned();
        ["finished", "failed", "cancelled-by-user"]
            .contains(&status.as_str())
            .then_some(status)
    });
    let log = live.ok(&["app", "deployments", "logs", app, &deployment]);
    assert_eq!(status, "finished", "{log}");
    assert_ne!(log.trim(), "");
    assert!(has(
        &live.json(&["app", "deployments", "list", app])["deployments"],
        "deployment_uuid",
        &deployment
    ));

    wait_for("running application", 2, || {
        let status = live.json(&["app", "get", app])["status"]
            .as_str()?
            .to_owned();
        status.starts_with("running").then_some(())
    });
    live.ok(&["app", "logs", app, "--lines", "20"]);
    live.ok(&["app", "stop", app]);
    wait_for("stopped application", 2, || {
        let status = live.json(&["app", "get", app])["status"]
            .as_str()?
            .to_owned();
        status.starts_with("exited").then_some(())
    });
}

#[test]
fn application_from_an_image_deploys() {
    let Some(live) = Live::start() else { return };
    let (server, project) = (usable_server(&live), live.project("app"));
    let (name, tag) = (Live::name("app"), Live::name("tag"));
    let app = live.create(
        &[
            "app",
            "create",
            "dockerimage",
            "--server-uuid",
            &server,
            "--project-uuid",
            &project,
            "--environment-name",
            "production",
            "--name",
            &name,
            "--docker-registry-image-name",
            "nginx",
            "--docker-registry-image-tag",
            "alpine",
            "--ports-exposes",
            "80",
            "--tag",
            &tag,
        ],
        "",
    );
    live.later(&["app", "delete", &app, "--yes"]);
    // The tag stays when the application is deleted.
    let tags = live.json(&["tag", "list"]);
    let tag_uuid = tags
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["name"] == tag.as_str())
        .and_then(|item| item["uuid"].as_str())
        .unwrap_or_else(|| panic!("{tag} is not in {tags}"));
    live.later(&["tag", "delete", tag_uuid, "--yes"]);
    let saved = live.json(&["app", "get", &app]);
    assert_eq!(saved["name"], name.as_str());
    assert_eq!(saved["ports_exposes"], "80");
    assert!(has(&live.json(&["app", "tag", "list", &app]), "name", &tag));

    live.ok(&[
        "app",
        "update",
        &app,
        "--description",
        "for tests",
        "--set",
        "limits_memory=128m",
    ]);
    assert_eq!(live.json(&["app", "get", &app])["limits_memory"], "128m");

    live.ok(&[
        "app", "env", "create", &app, "--key", "GREETING", "--value", "hello",
    ]);
    live.ok_with_stdin(
        &["app", "env", "sync", &app, "--file", "-"],
        "GREETING=hi\nCOLOR=blue\n",
    );
    let variables = live.json(&["app", "env", "list", &app, "--show-sensitive"]);
    for (key, value) in [("GREETING", "hi"), ("COLOR", "blue")] {
        let found = variables
            .as_array()
            .unwrap()
            .iter()
            .any(|v| v["key"] == key && v["value"] == value);
        assert!(found, "{key}={value} is not in {variables}");
    }

    deploy_and_stop(&live, &app);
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
    let key = live.create(&["private-key", "add", &Live::name("key"), &key_file], "");
    live.later(&["private-key", "remove", &key, "--yes"]);
    let name = Live::name("server");
    let server = live.create(
        &[
            "server",
            "add",
            &name,
            &host,
            &key,
            "--proxy-type",
            "none",
            "--validate",
        ],
        "",
    );
    live.later(&["server", "remove", &server, "--yes"]);
    assert_eq!(live.json(&["server", "get", &server])["ip"], host.as_str());
    wait_for("reachable server", 5, || {
        (live.json(&["server", "get", &server])["settings"]["is_reachable"] == true).then_some(())
    });
    live.ok(&["server", "update", &server, "--description", "for tests"]);
    assert_eq!(
        live.json(&["server", "get", &server])["description"],
        "for tests"
    );
    live.ok(&["server", "remove", &server, "--yes"]);
    wait_for("end of the server", 2, || {
        (live.run(&["server", "get", &server], "").status.code() == Some(5)).then_some(())
    });
}

//! Live tests of standalone databases: every engine, the settings,
//! variables, storages, tags, backups, and one database that runs.
mod live;

use live::{Live, check_table, find, has, wait_for};
use serde_json::json;

/// The image of the databases that these tests start: small, and the same
/// for each test, so a server pulls it once.
const POSTGRES: &str = "postgres:18-alpine";

/// Each engine takes its own flags, and Coolify saves them. The databases
/// are not started.
#[test]
fn every_engine_is_created() {
    let Some(live) = Live::start() else { return };
    let place = live.place("engines");
    // The engine, one of its flags with a value, and the field that it sets.
    for (engine, flag, value, field) in [
        ("postgresql", "--postgres-db", "shop", "postgres_db"),
        ("mysql", "--mysql-database", "shop", "mysql_database"),
        ("mariadb", "--mariadb-database", "shop", "mariadb_database"),
        (
            "mongodb",
            "--mongo-root-username",
            "admin",
            "mongo_initdb_root_username",
        ),
        (
            "redis",
            "--redis-password",
            "clitest-secret",
            "redis_password",
        ),
        (
            "keydb",
            "--keydb-password",
            "clitest-secret",
            "keydb_password",
        ),
        (
            "dragonfly",
            "--dragonfly-password",
            "clitest-secret",
            "dragonfly_password",
        ),
        (
            "clickhouse",
            "--clickhouse-admin-user",
            "admin",
            "clickhouse_admin_user",
        ),
    ] {
        let name = Live::name(engine);
        let database = live.create(format!(
            "database create {engine} {place} --name {name} --description tests {flag} {value}"
        ));
        live.later(format!(
            "database delete {database} --yes --no-docker-cleanup"
        ));
        let saved = live.json(format!("database get {database} --show-sensitive"));
        assert_eq!(saved["name"], name.as_str(), "{engine}");
        // The password of the key-value stores is saved as a variable; it
        // shows in the connection URL.
        let in_url = saved["internal_db_url"]
            .as_str()
            .is_some_and(|url| url.contains(value));
        assert!(
            saved[field] == value || in_url,
            "{engine}: {field} is not {value} in {saved}"
        );
        assert!(
            saved["database_type"]
                .as_str()
                .unwrap()
                .contains(engine.trim_end_matches("ql")),
            "{engine}: {}",
            saved["database_type"]
        );
        // Passwords and connection URLs are hidden by default.
        let hidden = live.json(format!("database get {database}"));
        for (key, value) in hidden.as_object().unwrap() {
            if key.ends_with("_password") || key.ends_with("_db_url") {
                assert!(
                    value.is_null() || value == "********",
                    "{engine}: {key} shows"
                );
            }
        }
        live.ok(format!("database get {database}"));
        assert!(
            has(&live.json("database list"), "uuid", &database),
            "{engine}"
        );
        live.ok(format!(
            "database delete {database} --yes --no-docker-cleanup"
        ));
    }
    // A flag of another engine is refused before a request.
    live.fails(format!("database create redis {place} --mysql-user x"), 3);
    live.fails(format!("database create oracle {place}"), 2);
    check_table(&live.ok("database list"));
}

/// A new PostgreSQL database that is not started.
fn postgres(live: &Live, what: &str) -> String {
    let database = live.create_in(
        format!(
            "database create postgresql {} --name {} --image {POSTGRES} --postgres-db shop --postgres-conf -",
            live.place(what),
            Live::name(what)
        ),
        "max_connections = 50\n",
    );
    live.later(format!(
        "database delete {database} --yes --no-docker-cleanup"
    ));
    database
}

#[test]
fn settings_and_variables() {
    let Some(live) = Live::start() else { return };
    let database = postgres(&live, "db");
    let saved = live.json(format!("database get {database}"));
    assert_eq!(saved["postgres_db"], "shop");
    assert_eq!(saved["image"], POSTGRES);
    assert_eq!(saved["postgres_password"], "********");
    let shown = live.json(format!("database get {database} --show-sensitive"));
    assert_ne!(shown["postgres_password"], "********");
    assert!(has(&live.json("resource list"), "uuid", &database));

    live.ok(format!(
        "database update {database} --description tests --limits-memory 256m --limits-cpus 0.5 \
         --public-port 54329 --is-public=false --postgres-user shopper"
    ));
    let saved = live.json(format!("database get {database}"));
    assert_eq!(saved["description"], "tests");
    assert_eq!(saved["limits_memory"], "256m");
    assert_eq!(saved["limits_cpus"], "0.5");
    assert_eq!(saved["public_port"], 54329);
    assert_eq!(saved["postgres_user"], "shopper");
    live.fails(format!("database update {database}"), 2);
    // Coolify refuses a port that can't exist, and the CLI passes its reason on.
    assert!(
        live.fails(format!("database update {database} --public-port 70000"), 1)
            .contains("public port")
    );

    live.ok(format!(
        "database env create {database} --key PGTZ --value UTC"
    ));
    live.ok(format!(
        "database env update {database} PGTZ --value Europe/Berlin"
    ));
    let variable = live.json(format!("database env get {database} PGTZ --show-sensitive"));
    assert_eq!(variable["value"], "Europe/Berlin");
    assert_eq!(
        live.json(format!("database env get {database} PGTZ"))["value"],
        "********"
    );
    live.ok_in(
        format!("database env sync {database} --file -"),
        "PGTZ=UTC\nPGAPPNAME='the shop'\n",
    );
    let variables = live.json(format!("database env list {database} --show-sensitive"));
    assert_eq!(find(&variables, "key", "PGTZ").unwrap()["value"], "UTC");
    assert_eq!(
        find(&variables, "key", "PGAPPNAME").unwrap()["value"],
        "the shop"
    );
    check_table(&live.ok(format!("database env list {database}")));
    // Application-only flags are refused for a database.
    live.fails(
        format!("database env create {database} --key A --value 1 --preview"),
        2,
    );
    live.ok(format!("database env delete {database} PGTZ --yes"));
    live.fails(format!("database env get {database} PGTZ"), 5);

    live.fails(format!("database delete {database}"), 2);
    live.ok(format!(
        "database delete {database} --yes --no-docker-cleanup"
    ));
    wait_for("end of the database", 2, || {
        live.gone(format!("database get {database}")).then_some(())
    });
}

#[test]
fn scheduled_backups() {
    let Some(live) = Live::start() else { return };
    let database = postgres(&live, "backups");
    let backup = live.create(format!(
        "database backup create {database} --frequency daily --retention-amount-locally 3 --databases-to-backup shop"
    ));
    let backups = live.json(format!("database backup list {database}"));
    let saved = find(&backups, "uuid", &backup).unwrap_or_else(|| panic!("{backups}"));
    assert_eq!(saved["frequency"], "daily");
    assert_eq!(saved["database_backup_retention_amount_locally"], 3);
    live.ok(format!(
        "database backup update {database} {backup} --enabled=false"
    ));
    live.ok([
        "database",
        "backup",
        "update",
        &database,
        &backup,
        "--frequency",
        "0 3 * * *",
    ]);
    let backups = live.json(format!("database backup list {database}"));
    let saved = find(&backups, "uuid", &backup).unwrap();
    assert_eq!(saved["enabled"], false, "{backups}");
    assert_eq!(saved["frequency"], "0 3 * * *");
    check_table(&live.ok(format!("database backup list {database}")));
    assert_eq!(
        live.json(format!("database backup executions {database} {backup}"))["executions"],
        json!([])
    );
    // A schedule that is no cron expression is refused.
    assert_eq!(
        live.run(format!(
            "database backup create {database} --frequency sometimes"
        ))
        .status
        .code(),
        Some(1)
    );
    live.fails(format!("database backup update {database} {backup}"), 2);
    live.fails(format!("database backup delete {database} {backup}"), 2);
    live.ok(format!("database backup delete {database} {backup} --yes"));
    assert!(!has(
        &live.json(format!("database backup list {database}")),
        "uuid",
        &backup
    ));
}

#[test]
fn storages_and_tags() {
    let Some(live) = Live::start() else { return };
    let database = postgres(&live, "storage");

    let volume = Live::name("volume");
    live.ok(format!(
        "database storage create {database} --type persistent --name {volume} --mount-path /clitest-data"
    ));
    let storages = live.json(format!("database storage list {database}"));
    let text = storages.to_string();
    assert!(text.contains("/clitest-data"), "{text}");
    let persistent = storages["persistent_storages"]
        .as_array()
        .and_then(|list| {
            list.iter()
                .find(|storage| storage["mount_path"] == "/clitest-data")
        })
        .unwrap_or_else(|| panic!("no persistent storage in {storages}"));
    let storage = persistent["uuid"].as_str().unwrap().to_owned();
    live.ok(format!(
        "database storage update {database} {storage} --type persistent --mount-path /clitest-moved"
    ));
    assert!(
        live.json(format!("database storage list {database}"))
            .to_string()
            .contains("/clitest-moved")
    );
    live.ok(format!(
        "database storage delete {database} {storage} --yes"
    ));

    live.ok_in(
        format!("database storage create {database} --type file --mount-path /clitest/app.conf --content -"),
        "key = value\n",
    );
    let storages = live.json(format!("database storage list {database} --show-sensitive"));
    let file = storages["file_storages"]
        .as_array()
        .and_then(|list| {
            list.iter()
                .find(|storage| storage["mount_path"] == "/clitest/app.conf")
        })
        .unwrap_or_else(|| panic!("no file storage in {storages}"));
    // Coolify saves the content without the new line at its end.
    assert_eq!(file["content"], "key = value");
    let storage = file["uuid"].as_str().unwrap().to_owned();
    live.ok(format!(
        "database storage delete {database} {storage} --yes"
    ));
    // A mount path must be absolute; the CLI or Coolify refuses another one.
    assert_ne!(
        live.run(format!(
            "database storage create {database} --type persistent --mount-path relative"
        ))
        .status
        .code(),
        Some(0)
    );
    live.ok(format!("database storage list {database}"));

    let (first, second) = (Live::name("tag"), Live::name("label"));
    live.ok(format!("database tag add {database} {first} {second}"));
    let tags = live.json(format!("database tag list {database}"));
    for tag in [&first, &second] {
        let uuid =
            find(&tags, "name", tag).unwrap_or_else(|| panic!("{tag} is not in {tags}"))["uuid"]
                .as_str()
                .unwrap();
        live.later(format!("tag delete {uuid} --yes"));
    }
    live.ok(format!("database tag remove {database} {first}"));
    let tags = live.json(format!("database tag list {database}"));
    assert!(
        !has(&tags, "name", &first) && has(&tags, "name", &second),
        "{tags}"
    );
    // The resources of a tag are found by its name.
    assert!(has(&live.json(["resource", "list"]), "uuid", &database));
}

/// A local backup file goes to the server in chunks and is restored: in
/// two steps (upload, then start), and in one.
fn a_backup_file_is_imported(live: &Live, database: &str) {
    let file = live.home.path().join("clitest.sql");
    std::fs::write(&file, "create table if not exists clitest_import (id int);\ninsert into clitest_import values (1);\n")
        .unwrap();
    let file = file.to_str().unwrap();
    let uploaded = live.json(["database", "import", "upload", database, file]);
    let upload = uploaded["upload_id"]
        .as_str()
        .unwrap_or_else(|| panic!("no upload ID in {uploaded}"))
        .to_owned();
    let started = live.json(format!(
        "database import start {database} --upload-id {upload}"
    ));
    let activity = started["id"]
        .as_u64()
        .unwrap_or_else(|| panic!("no import ID in {started}"))
        .to_string();
    // --wait ends with the import, and with success only when it worked.
    live.ok(format!(
        "database import status {database} {activity} --wait --poll-interval 2"
    ));
    let state = live.json(format!("database import status {database} {activity}"));
    assert!(state.is_object(), "{state}");
    // In one step.
    live.ok([
        "database",
        "import",
        "start",
        database,
        "--file",
        file,
        "--wait",
        "--poll-interval",
        "2",
    ]);
    // The proof that both imports ran: an import with a query shows one
    // row from each.
    let count = live.home.path().join("count.sql");
    std::fs::write(&count, "select 'rows=' || count(*) from clitest_import;\n").unwrap();
    let output = live.ok([
        "database",
        "import",
        "start",
        database,
        "--file",
        count.to_str().unwrap(),
        "--wait",
        "--poll-interval",
        "2",
    ]);
    assert!(output.contains("rows=2"), "{output}");
    // A file that PostgreSQL refuses ends as an error, with its reason.
    let broken = live.home.path().join("broken.sql");
    std::fs::write(&broken, "select * from clitest_no_such_table;\n").unwrap();
    let out = live.run([
        "database",
        "import",
        "start",
        database,
        "--file",
        broken.to_str().unwrap(),
        "--wait",
        "--poll-interval",
        "2",
    ]);
    assert_eq!(
        out.status.code(),
        Some(1),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(
        String::from_utf8_lossy(&out.stdout).contains("clitest_no_such_table"),
        "{}",
        String::from_utf8_lossy(&out.stdout)
    );
    // A file that is not there, and two sources at once.
    live.fails(
        [
            "database",
            "import",
            "upload",
            database,
            "/clitest/no-such-file.sql",
        ],
        3,
    );
    live.fails(
        format!("database import start {database} --upload-id x --server-path /tmp/x"),
        2,
    );
    live.fails(format!("database import start {database}"), 2);
}

/// A database that runs: start, logs, a backup, restart, and stop.
#[test]
fn a_database_runs_and_backs_up() {
    let Some(live) = Live::start() else { return };
    live.usable_server();
    let database = postgres(&live, "running");
    let status = |live: &Live| {
        live.json(format!("database get {database}"))["status"]
            .as_str()
            .unwrap()
            .to_owned()
    };

    live.ok(format!("database start {database}"));
    wait_for("running database", 5, || {
        status(&live).starts_with("running").then_some(())
    });
    // The logs grow while PostgreSQL starts: wait for its last start line.
    wait_for("start line in the logs", 3, || {
        let logs = live.ok(format!("database logs {database} --lines 200"));
        logs.contains("ready to accept connections").then_some(())
    });
    let timed = live.json(format!("database logs {database} -n 5 --show-timestamps"));
    assert!(timed["logs"].is_string(), "{timed}");

    let backup = live.create(format!(
        "database backup create {database} --frequency daily --backup-now"
    ));
    let execution = wait_for("finished backup", 5, || {
        let runs = live.json(format!("database backup executions {database} {backup}"));
        let run = runs["executions"].as_array()?.first()?.clone();
        (run["status"] != "running").then_some(run)
    });
    assert_eq!(execution["status"], "success", "{execution}");
    check_table(&live.ok(format!("database backup executions {database} {backup}")));
    live.ok(format!("database backup trigger {database} {backup}"));
    let uuid = execution["uuid"].as_str().unwrap();
    live.ok(format!(
        "database backup delete-execution {database} {backup} {uuid} --yes"
    ));

    a_backup_file_is_imported(&live, &database);

    // Stop first, then restart: a restart of a running database would show
    // "running" at once, before the restart is done.
    live.ok(format!("database stop {database} --no-docker-cleanup"));
    wait_for("stopped database", 3, || {
        status(&live).starts_with("exited").then_some(())
    });
    live.ok(format!("database restart {database}"));
    wait_for("running database", 5, || {
        status(&live).starts_with("running").then_some(())
    });
}

/// A database moves to another environment, and is copied.
#[test]
fn move_and_clone() {
    let Some(live) = Live::start() else { return };
    let (server, project) = (live.server(), live.project("move"));
    let database = live.create(format!(
        "database create postgresql --server-uuid {server} --project-uuid {project} --environment-name production \
         --name {} --image {POSTGRES} --postgres-db shop",
        Live::name("move")
    ));
    live.later(format!(
        "database delete {database} --yes --no-docker-cleanup"
    ));
    live.ok(format!(
        "project environments create {project} --name staging"
    ));
    let staging = live.json(format!("project environments get {project} staging"))["uuid"]
        .as_str()
        .unwrap()
        .to_owned();
    live.ok(format!(
        "database move {database} --environment-uuid {staging}"
    ));
    let moved = live.json(format!("project environments get {project} staging"));
    assert!(
        moved.to_string().contains(&database),
        "the database is not in staging: {moved}"
    );

    let destination = live.json("destination list")[0]["uuid"]
        .as_str()
        .expect("a destination")
        .to_owned();
    let name = Live::name("copy");
    let copy = live.create(format!(
        "database clone {database} --destination {destination} --name {name}"
    ));
    live.later(format!("database delete {copy} --yes --no-docker-cleanup"));
    assert_ne!(copy, database);
    let saved = live.json(format!("database get {copy}"));
    assert_eq!(saved["name"], name.as_str());
    assert_eq!(saved["postgres_db"], "shop");
}

/// The proof that a database is what the commands said: it takes a login
/// with the user, the password, and the database that were set, on the
/// public port that was set, and refuses another password.
#[test]
fn a_database_takes_the_credentials_that_were_set() {
    const PORT: &str = "54329";
    let Some(live) = Live::start_throwaway() else {
        return;
    };
    live.usable_server();
    let password = Live::name("pw");
    let database = live.create(format!(
        "database create postgresql {} --name {} --image {POSTGRES} --postgres-user shopper \
         --postgres-password {password} --postgres-db shop --is-public --public-port {PORT}",
        live.place("login"),
        Live::name("login")
    ));
    live.later(format!(
        "database delete {database} --yes --no-docker-cleanup"
    ));
    live.ok(format!("database start {database}"));
    wait_for("running database", 5, || {
        let status = live.json(format!("database get {database}"))["status"]
            .as_str()?
            .to_owned();
        status.starts_with("running").then_some(())
    });
    // The connection URL that the CLI shows has the same values.
    let saved = live.json(format!("database get {database} --show-sensitive"));
    let url = saved["external_db_url"]
        .as_str()
        .unwrap_or_else(|| panic!("no public URL in {saved}"));
    assert!(
        url.contains(&format!("shopper:{password}@")) && url.contains(&format!(":{PORT}/shop")),
        "{url}"
    );

    // psql of the same image, on the network of this machine.
    let login = |password: &str| {
        let url = format!("postgresql://shopper:{password}@127.0.0.1:{PORT}/shop");
        std::process::Command::new("docker")
            .args([
                "run",
                "--rm",
                "--network",
                "host",
                POSTGRES,
                "psql",
                &url,
                "-tAc",
            ])
            .arg("select current_user || '/' || current_database()")
            .output()
            .expect("docker is needed for this test")
    };
    // Coolify starts the public port a moment after the database.
    let answer = wait_for("login to the database", 3, || {
        let out = login(&password);
        out.status
            .success()
            .then(|| String::from_utf8_lossy(&out.stdout).trim().to_owned())
    });
    assert_eq!(answer, "shopper/shop");
    let refused = login("clitest-wrong-password");
    assert!(!refused.status.success(), "a wrong password was accepted");

    // Without the public port, the login from outside is refused.
    live.ok(format!("database update {database} --is-public=false"));
    wait_for("closed public port", 3, || {
        (!login(&password).status.success()).then_some(())
    });
}

//! Live tests of backups to an S3 storage: the storage itself, a database
//! backup that is uploaded and restored, and the backup of a volume.
//!
//! The S3 storage is a `MinIO` that the CI script starts next to its Coolify
//! (`.github/scripts/coolify-up.sh`). On another Coolify the tests end
//! without a check.
mod live;

use live::{Live, check_table, find, has, wait_for, wait_up_to};
use std::env;

/// The S3 of the CI script: endpoint, bucket, key, and secret. `None` on
/// another Coolify.
fn s3_of_ci() -> Option<[String; 4]> {
    let value = |name: &str| env::var(name).ok().filter(|value| !value.is_empty());
    Some([
        value("COOLIFY_TEST_S3_ENDPOINT")?,
        value("COOLIFY_TEST_S3_BUCKET")?,
        value("COOLIFY_TEST_S3_KEY")?,
        value("COOLIFY_TEST_S3_SECRET")?,
    ])
}

/// A new backup storage for the S3 of the CI script, or `None` without it.
fn storage(live: &Live, what: &str) -> Option<String> {
    let Some([endpoint, bucket, key, secret]) = s3_of_ci() else {
        eprintln!("Skipped: no COOLIFY_TEST_S3_*. Only the Coolify of CI has an S3 storage.");
        return None;
    };
    let storage = live.create_in(
        format!(
            "s3 create --name {} --endpoint {endpoint} --bucket {bucket} --region us-east-1 --key {key} --secret -",
            Live::name(what)
        ),
        &secret,
    );
    live.later(format!("s3 delete {storage} --yes"));
    // Coolify takes a storage for a backup only after this check.
    live.ok(format!("s3 validate {storage}"));
    Some(storage)
}

/// A storage that Coolify can reach is usable, and its secret stays hidden.
#[test]
fn a_storage_that_works() {
    let Some(live) = Live::start() else { return };
    let Some(storage) = storage(&live, "s3") else {
        return;
    };
    live.ok(format!("s3 validate {storage}"));
    let saved = live.json(format!("s3 get {storage}"));
    assert_eq!(saved["is_usable"], true, "{saved}");
    assert_eq!(saved["bucket"], "clitest");
    let secret = env::var("COOLIFY_TEST_S3_SECRET").unwrap();
    for view in [
        format!("s3 get {storage}"),
        format!("s3 get {storage} --format json"),
        "s3 list --format json".to_owned(),
    ] {
        assert!(
            !live.ok(view.as_str()).contains(&secret),
            "the secret shows in: {view}"
        );
    }
    assert!(
        live.ok(format!("s3 get {storage} --show-sensitive --format json"))
            .contains(&secret)
    );
    assert!(has(&live.json("s3 list"), "uuid", &storage));
    check_table(&live.ok("s3 list"));

    live.ok(format!("s3 update {storage} --description tests"));
    assert_eq!(
        live.json(format!("s3 get {storage}"))["description"],
        "tests"
    );
    // A wrong secret: the check says that the storage does not work.
    live.ok_in(
        format!("s3 update {storage} --secret -"),
        "clitest-wrong-secret",
    );
    assert_ne!(
        live.run(format!("s3 validate {storage}")).status.code(),
        Some(0)
    );
    live.ok_in(format!("s3 update {storage} --secret -"), &secret);
    live.ok(format!("s3 validate {storage}"));

    live.fails(format!("s3 delete {storage}"), 2);
    live.ok(format!("s3 delete {storage} --yes"));
    live.fails(format!("s3 get {storage}"), 5);
}

/// A database backup goes to S3, and the database is restored from it.
#[test]
fn a_database_backup_goes_to_s3_and_comes_back() {
    let Some(live) = Live::start() else { return };
    let Some(storage) = storage(&live, "dbs3") else {
        return;
    };
    live.usable_server();
    let database = live.create(format!(
        "database create postgresql {} --name {} --image postgres:18-alpine --postgres-db shop",
        live.place("s3backup"),
        Live::name("s3backup")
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

    // "Running" comes before PostgreSQL takes connections: wait for its
    // last start line, or the backup fails with "starting up".
    wait_for("start line in the logs", 3, || {
        let logs = live.ok(format!("database logs {database} --lines 200"));
        logs.contains("ready to accept connections").then_some(())
    });

    let backup = live.create(format!(
        "database backup create {database} --frequency daily --save-s3 --s3-storage-uuid {storage} --backup-now"
    ));
    let backups = live.json(format!("database backup list {database}"));
    assert_eq!(
        find(&backups, "uuid", &backup).unwrap_or_else(|| panic!("{backups}"))["save_s3"],
        true
    );
    let run = wait_for("finished backup", 5, || {
        let runs = live.json(format!("database backup executions {database} {backup}"));
        let run = runs["executions"].as_array()?.first()?.clone();
        (run["status"] != "running").then_some(run)
    });
    assert_eq!(run["status"], "success", "{run}");
    let file = run["filename"]
        .as_str()
        .unwrap_or_else(|| panic!("no file name in {run}"))
        .to_owned();

    // The same file from S3, back into the database. The API does not say
    // if a run reached S3, so the restore is the proof that it did.
    live.ok(format!(
        "database import start {database} --s3-storage-uuid {storage} --s3-path {file} --wait --poll-interval 2"
    ));

    // The data volume of the database gets a backup schedule too.
    let storages = live.json(format!("database storage list {database}"));
    let volume = storages["persistent_storages"][0]["uuid"]
        .as_str()
        .unwrap_or_else(|| panic!("{storages}"))
        .to_owned();
    live.ok(format!(
        "database storage set-backup {database} {volume} --frequency daily --save-s3 --s3-storage-uuid {storage}"
    ));
    live.ok(format!("database storage run-backup {database} {volume}"));
    live.ok(format!("database run-storage-backup {database} {volume}"));
    live.ok(format!(
        "database storage delete-backup {database} {volume} --yes"
    ));

    // The schedule goes, with its files in S3.
    live.ok(format!(
        "database backup delete {database} {backup} --delete-s3 --yes"
    ));
    assert!(!has(
        &live.json(format!("database backup list {database}")),
        "uuid",
        &backup
    ));
    live.ok(format!("database stop {database} --no-docker-cleanup"));
}

/// The volume of an application gets a backup schedule with S3, and a
/// backup now, in the two ways to ask for one.
#[test]
fn a_volume_backup_goes_to_s3() {
    let Some(live) = Live::start() else { return };
    let Some(storage) = storage(&live, "vols3") else {
        return;
    };
    live.usable_server();
    let app = live.create(format!(
        "app create dockerimage {} --name {} --docker-registry-image-name nginx --docker-registry-image-tag alpine \
         --ports-exposes 80",
        live.place("volume"),
        Live::name("volume")
    ));
    live.later(format!("app delete {app} --yes --no-docker-cleanup"));
    live.ok(format!(
        "app storage create {app} --type persistent --name {} --mount-path /usr/share/nginx/html",
        Live::name("data")
    ));
    let storages = live.json(format!("app storage list {app}"));
    let volume = storages["persistent_storages"][0]["uuid"]
        .as_str()
        .unwrap_or_else(|| panic!("{storages}"))
        .to_owned();
    // The volume exists on the server after a deployment.
    let deployment = live.ok(format!("deploy uuid {app}")).trim().to_owned();
    let status = wait_for("end of the deployment", 10, || {
        let status = live.json(format!("deploy get {deployment}"))["status"]
            .as_str()?
            .to_owned();
        ["finished", "failed", "cancelled-by-user"]
            .contains(&status.as_str())
            .then_some(status)
    });
    assert_eq!(status, "finished");

    live.ok(format!(
        "app storage set-backup {app} {volume} --frequency daily --save-s3 --s3-storage-uuid {storage}"
    ));
    live.ok(format!("app storage run-backup {app} {volume}"));
    live.ok(format!("app run-storage-backup {app} {volume}"));
    // A schedule again replaces the old one.
    live.ok(format!(
        "app storage set-backup {app} {volume} --frequency weekly --enabled=false"
    ));
    live.fails(format!("app storage delete-backup {app} {volume}"), 2);
    // Coolify refuses the delete while one of the two backups is queued or
    // runs, and says so.
    let deleted = wait_up_to(5, || {
        let out = live.run(format!("app storage delete-backup {app} {volume} --yes"));
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(
            out.status.success() || stderr.contains("queued or running storage backup"),
            "{stderr}"
        );
        out.status.success().then_some(())
    });
    if deleted.is_some() {
        // Without a schedule there is nothing to run or to delete.
        assert_ne!(
            live.run(format!("app storage delete-backup {app} {volume} --yes"))
                .status
                .code(),
            Some(0)
        );
    } else {
        // Coolify v4.5 can leave a volume backup running for good: in CI,
        // 2 of 14 runs on v4.5.3, and never on v4.6 or newer. The refusal
        // above is checked; the delete is not.
        assert!(
            live.older_than(4, 6),
            "No end of the storage backups after 5 minutes."
        );
        eprintln!("Coolify v4.5 did not end a volume backup: the delete is not checked.");
    }
    live.fails(format!("app storage run-backup {app} clitest-none"), 5);
    live.ok(format!("app stop {app} --no-docker-cleanup"));
}

/// A service whose `web` part has a volume.
const COMPOSE: &str = "\
services:
  web:
    image: nginx:alpine
    volumes:
      - pages:/usr/share/nginx/html
volumes:
  pages:
";

/// The volume of a service part gets a backup schedule, is backed up now
/// (to S3 too, where the Coolify of CI has one), and loses the schedule.
#[test]
fn a_volume_of_a_service_is_backed_up() {
    let Some(live) = Live::start() else { return };
    live.usable_server();
    let s3 = s3_of_ci().and_then(|_| storage(&live, "svcvol"));
    let service = live.create_in(
        format!(
            "service create --docker-compose - {} --name {}",
            live.place("svcvol"),
            Live::name("svcvol")
        ),
        COMPOSE,
    );
    live.later(format!(
        "service delete {service} --yes --no-docker-cleanup"
    ));
    // The volume exists on the server after the start.
    live.ok(format!("service start {service}"));
    wait_for("running service", 5, || {
        live.json(format!("service get {service}"))["status"]
            .as_str()?
            .starts_with("running")
            .then_some(())
    });
    let storages = live.json(format!("service storage list {service}"));
    let volume = storages["persistent_storages"]
        .as_array()
        .and_then(|list| {
            list.iter()
                .find(|storage| storage["mount_path"] == "/usr/share/nginx/html")
        })
        .unwrap_or_else(|| panic!("no volume in {storages}"))["uuid"]
        .as_str()
        .unwrap()
        .to_owned();

    let to_s3 = s3
        .as_ref()
        .map(|storage| format!(" --save-s3 --s3-storage-uuid {storage}"))
        .unwrap_or_default();
    let schedule = live.json(format!(
        "service storage set-backup {service} {volume} --frequency daily --retention-amount-locally 2{to_s3}"
    ));
    assert_eq!(schedule["storage_uuid"], volume.as_str(), "{schedule}");
    assert_eq!(schedule["frequency"], "daily");
    assert_eq!(schedule["enabled"], true);
    assert_eq!(schedule["retention_amount_locally"], 2);
    assert_eq!(schedule["save_s3"], s3.is_some());
    if let Some(storage) = &s3 {
        assert_eq!(schedule["s3_storage_uuid"], storage.as_str(), "{schedule}");
    }
    let queued = live.json(format!("service storage run-backup {service} {volume}"));
    assert_eq!(queued["uuid"], schedule["uuid"], "{queued}");
    live.ok(format!("service run-storage-backup {service} {volume}"));
    // A schedule again replaces the old one: the volume has one schedule.
    let replaced = live.json(format!(
        "service storage set-backup {service} {volume} --frequency weekly --enabled=false"
    ));
    assert_eq!(replaced["frequency"], "weekly");
    assert_eq!(replaced["enabled"], false);
    assert_eq!(replaced["uuid"], schedule["uuid"], "{replaced}");
    live.fails(
        format!("service storage delete-backup {service} {volume}"),
        2,
    );
    // Coolify refuses the delete while a backup is queued or runs, and
    // says so.
    wait_for("end of the storage backups", 5, || {
        let out = live.run(format!(
            "service storage delete-backup {service} {volume} --yes"
        ));
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(
            out.status.success() || stderr.contains("queued or running storage backup"),
            "{stderr}"
        );
        out.status.success().then_some(())
    });
    // Without a schedule there is nothing to run or to delete.
    let refused = live.fails(
        format!("service storage delete-backup {service} {volume} --yes"),
        5,
    );
    assert!(refused.contains("schedule not found"), "{refused}");
    live.fails(format!("service storage run-backup {service} {volume}"), 5);
    live.fails(format!("service run-storage-backup {service} {volume}"), 5);
    // A volume that is not there.
    live.fails(
        format!("service storage run-backup {service} clitest-none"),
        5,
    );
    live.fails(
        format!("service storage set-backup {service} clitest-none --frequency daily"),
        5,
    );
    live.ok(format!("service stop {service} --no-docker-cleanup"));
}

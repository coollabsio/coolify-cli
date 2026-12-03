//! Live tests of services: a Docker Compose service with an application
//! and a database part, a one-click service, and a service that runs.
mod live;

use live::{Live, check_table, find, has, wait_for};

/// Two small containers: Coolify sees `web` as an application and `cache`
/// as a database of the service.
const COMPOSE: &str = "\
services:
  web:
    image: nginx:alpine
    environment:
      - GREETING=hello
  cache:
    image: redis:7-alpine
";

/// A new Compose service. It is not started.
fn compose_service(live: &Live, what: &str) -> String {
    let service = live.create_in(
        format!(
            "service create --docker-compose - {} --name {}",
            live.place(what),
            Live::name(what)
        ),
        COMPOSE,
    );
    live.later(format!(
        "service delete {service} --yes --no-docker-cleanup"
    ));
    service
}

#[test]
fn a_compose_service_is_created_and_changed() {
    let Some(live) = Live::start() else { return };
    let service = compose_service(&live, "service");
    assert!(has(&live.json("service list"), "uuid", &service));
    assert!(has(&live.json("resource list"), "uuid", &service));
    check_table(&live.ok("service list"));
    check_table(&live.ok(format!("service get {service}")));

    let name = Live::name("renamed");
    live.ok(format!(
        "service update {service} --name {name} --description tests"
    ));
    let saved = live.json(format!("service get {service}"));
    assert_eq!(saved["name"], name.as_str());
    assert_eq!(saved["description"], "tests");
    live.fails(format!("service update {service}"), 2);

    // The parts of the service: one application and one database.
    let applications = live.json(format!("service application list {service}"));
    let web =
        find(&applications, "name", "web").unwrap_or_else(|| panic!("no web in {applications}"));
    let web = web["uuid"].as_str().unwrap().to_owned();
    let databases = live.json(format!("service database list {service}"));
    assert!(has(&databases, "name", "cache"), "no cache in {databases}");
    check_table(&live.ok(format!("service application list {service}")));
    check_table(&live.ok(format!("service database list {service}")));
    live.ok(format!(
        "service application update {service} {web} --human-name Website --description front --gzip-enabled=false"
    ));
    let part = live.json(format!("service application get {service} {web}"));
    assert_eq!(part["human_name"], "Website");
    assert_eq!(part["description"], "front");
    assert_eq!(part["is_gzip_enabled"], false);
    live.fails(format!("service application get {service} clitest-none"), 5);

    // A new Compose file replaces the old one.
    live.ok_in(
        format!("service update {service} --docker-compose -"),
        "services:\n  web:\n    image: nginx:stable-alpine\n",
    );
    let saved = live.json(format!("service get {service} --show-sensitive"));
    assert!(
        saved["docker_compose_raw"]
            .as_str()
            .unwrap()
            .contains("nginx:stable-alpine"),
        "{saved}"
    );
}

#[test]
fn variables_tasks_and_tags() {
    let Some(live) = Live::start() else { return };
    let service = compose_service(&live, "extras");

    live.ok_in(
        format!("service env sync {service} --file -"),
        "GREETING=hi\nEXTRA=\"two words\" # a note\n",
    );
    assert_eq!(
        live.json(format!("service env get {service} EXTRA -s"))["value"],
        "two words"
    );
    assert_eq!(
        live.json(format!("service env get {service} GREETING -s"))["value"],
        "hi"
    );
    live.ok(format!(
        "service env create {service} --key ADDED --value 1"
    ));
    live.ok(format!("service env update {service} ADDED --value 2"));
    let variables = live.json(format!("service env list {service} --show-sensitive"));
    assert_eq!(find(&variables, "key", "ADDED").unwrap()["value"], "2");
    check_table(&live.ok(format!("service env list {service}")));
    live.ok(format!("service env delete {service} ADDED --yes"));
    live.fails(format!("service env get {service} ADDED"), 5);
    // Preview variables are for applications.
    live.fails(format!("service env get {service} EXTRA --preview"), 2);

    let created = live.json([
        "service",
        "task",
        "create",
        &service,
        "--name",
        "clitest-task",
        "--command",
        "nginx -t",
        "--frequency",
        "daily",
        "--container",
        "web",
    ]);
    let task = created["uuid"]
        .as_str()
        .unwrap_or_else(|| panic!("{created}"))
        .to_owned();
    let tasks = live.json(format!("service task list {service}"));
    assert_eq!(
        find(&tasks, "uuid", &task).unwrap_or_else(|| panic!("{tasks}"))["container"],
        "web"
    );
    live.ok(format!(
        "service task update {service} {task} --enabled=false"
    ));
    live.ok(format!("service task delete {service} {task} --yes"));
    assert!(!has(
        &live.json(format!("service task list {service}")),
        "uuid",
        &task
    ));

    let tag = Live::name("tag");
    live.ok(format!("service tag add {service} {tag}"));
    let tags = live.json(format!("service tag list {service}"));
    let uuid = find(&tags, "name", &tag).unwrap_or_else(|| panic!("{tags}"))["uuid"]
        .as_str()
        .unwrap()
        .to_owned();
    live.later(format!("tag delete {uuid} --yes"));
    // The tag is removed by its UUID too.
    live.ok(format!("service tag remove {service} {uuid}"));
    assert!(!has(
        &live.json(format!("service tag list {service}")),
        "name",
        &tag
    ));
}

/// A storage for one part of a service. Coolify lets it be added and
/// deleted, but not changed.
#[test]
fn storages_of_a_part() {
    let Some(live) = Live::start() else { return };
    let service = compose_service(&live, "storage");
    let web = live.json(format!("service application list {service}"))[0]["uuid"]
        .as_str()
        .unwrap()
        .to_owned();
    let volume = Live::name("volume");
    live.ok(format!(
        "service storage create {service} --type persistent --name {volume} --mount-path /clitest-data --resource-uuid {web}"
    ));
    let storages = live.json(format!("service storage list {service}"));
    let storage = storages["persistent_storages"]
        .as_array()
        .and_then(|list| {
            list.iter()
                .find(|storage| storage["mount_path"] == "/clitest-data")
        })
        .unwrap_or_else(|| panic!("no storage in {storages}"))["uuid"]
        .as_str()
        .unwrap()
        .to_owned();
    check_table(&live.ok(format!("service storage list {service}")));
    // The reason of Coolify shows.
    let refused = live.fails(
        format!("service storage update {service} {storage} --type persistent --mount-path /clitest-moved"),
        1,
    );
    assert!(refused.contains("read-only"), "{refused}");
    // Without --resource-uuid, Coolify can't know the part.
    assert_ne!(
        live.run(format!(
            "service storage create {service} --type persistent --mount-path /clitest-other"
        ))
        .status
        .code(),
        Some(0)
    );
    let (code, _) = live.any(format!("service storage delete {service} {storage} --yes"));
    assert!(code == 0 || code == 1, "exit {code}");
}

/// A service moves to another environment, and is copied.
#[test]
fn move_and_clone() {
    let Some(live) = Live::start() else { return };
    let (server, project) = (live.server(), live.project("move"));
    let service = live.create_in(
        format!(
            "service create --docker-compose - --server-uuid {server} --project-uuid {project} \
             --environment-name production --name {}",
            Live::name("move")
        ),
        COMPOSE,
    );
    live.later(format!(
        "service delete {service} --yes --no-docker-cleanup"
    ));
    live.ok(format!(
        "project environments create {project} --name staging"
    ));
    let staging = live.json(format!("project environments get {project} staging"))["uuid"]
        .as_str()
        .unwrap()
        .to_owned();
    live.ok(format!(
        "service move {service} --environment-uuid {staging}"
    ));
    let moved = live.json(format!("project environments get {project} staging"));
    assert!(
        moved.to_string().contains(&service),
        "the service is not in staging: {moved}"
    );

    let destination = live.json("destination list")[0]["uuid"]
        .as_str()
        .expect("a destination")
        .to_owned();
    let name = Live::name("copy");
    let copy = live.create(format!(
        "service clone {service} --destination {destination} --name {name}"
    ));
    live.later(format!("service delete {copy} --yes --no-docker-cleanup"));
    assert_ne!(copy, service);
    assert_eq!(
        live.json(format!("service get {copy}"))["name"],
        name.as_str()
    );
    // The copy has the parts of the original.
    assert!(has(
        &live.json(format!("service application list {copy}")),
        "name",
        "web"
    ));
    assert!(has(
        &live.json(format!("service database list {copy}")),
        "name",
        "cache"
    ));
}

#[test]
fn a_one_click_service_and_what_coolify_refuses() {
    let Some(live) = Live::start() else { return };
    let place = live.place("oneclick");
    let service = live.create(format!(
        "service create uptime-kuma {place} --name {}",
        Live::name("kuma")
    ));
    live.later(format!(
        "service delete {service} --yes --no-docker-cleanup"
    ));
    let applications = live.json(format!("service application list {service}"));
    assert!(
        !applications.as_array().unwrap().is_empty(),
        "a one-click service has a container"
    );
    live.ok(format!(
        "service delete {service} --yes --no-docker-cleanup"
    ));
    wait_for("end of the service", 2, || {
        live.gone(format!("service get {service}")).then_some(())
    });

    // A type that does not exist, and a file that is not Compose.
    assert_ne!(
        live.run(format!("service create clitest-no-such-type {place}"))
            .status
            .code(),
        Some(0)
    );
    assert_ne!(
        live.run_in(
            format!("service create --docker-compose - {place}"),
            "services: ["
        )
        .status
        .code(),
        Some(0)
    );
    assert_ne!(
        live.run_in(
            format!("service create --docker-compose - {place}"),
            "just text"
        )
        .status
        .code(),
        Some(0)
    );
    live.fails(format!("service create {place}"), 2);
    live.fails(
        format!("service create uptime-kuma --docker-compose x {place}"),
        2,
    );
}

/// The status of a part of a service: `application` or `database`.
fn part_status(live: &Live, service: &str, kind: &str, part: &str) -> String {
    live.json(format!("service {kind} get {service} {part}"))["status"]
        .as_str()
        .unwrap_or_default()
        .to_owned()
}

/// Each part of a running service stops and starts by itself, shows its
/// logs, and takes changes. A scheduled task runs in a container.
fn parts_of_a_running_service(live: &Live, service: &str, web: &str) {
    let databases = live.json(format!("service database list {service}"));
    let cache = find(&databases, "name", "cache")
        .unwrap_or_else(|| panic!("no cache in {databases}"))["uuid"]
        .as_str()
        .unwrap()
        .to_owned();
    assert_eq!(
        live.json(format!("service database get {service} {cache}"))["name"],
        "cache"
    );
    live.ok(format!("service database logs {service} {cache} -n 5"));
    live.ok(format!(
        "service database update {service} {cache} --human-name Cache --description sessions"
    ));
    let saved = live.json(format!("service database get {service} {cache}"));
    assert_eq!(saved["human_name"], "Cache");
    assert_eq!(saved["description"], "sessions");

    // covers: service application stop, service application start,
    // service application restart, service database stop,
    // service database start, service database restart;
    for (kind, part) in [("application", web), ("database", cache.as_str())] {
        live.ok(format!("service {kind} stop {service} {part}"));
        wait_for("stopped part", 3, || {
            part_status(live, service, kind, part)
                .starts_with("exited")
                .then_some(())
        });
        live.ok(format!("service {kind} start {service} {part}"));
        wait_for("running part", 3, || {
            part_status(live, service, kind, part)
                .starts_with("running")
                .then_some(())
        });
        live.ok(format!("service {kind} restart {service} {part}"));
    }
    wait_for("running parts", 3, || {
        (part_status(live, service, "application", web).starts_with("running")
            && part_status(live, service, "database", &cache).starts_with("running"))
        .then_some(())
    });

    // A task that runs now, in the web container.
    let created = live.json([
        "service",
        "task",
        "create",
        service,
        "--name",
        "clitest-now",
        "--command",
        "nginx -v",
        "--frequency",
        "0 0 1 1 *",
        "--container",
        "web",
    ]);
    let task = created["uuid"]
        .as_str()
        .unwrap_or_else(|| panic!("{created}"))
        .to_owned();
    live.ok(format!("service task execute {service} {task}"));
    let run = wait_for("end of the task", 3, || {
        let runs = live.json(format!("service task executions {service} {task}"));
        let run = runs["executions"]
            .as_array()
            .or_else(|| runs.as_array())?
            .first()?
            .clone();
        (run["status"] != "running").then_some(run)
    });
    assert_eq!(run["status"], "success", "{run}");
    live.ok(format!("service task delete {service} {task} --yes"));
}

/// A service starts, shows its logs, restarts, and stops.
#[test]
fn a_service_runs() {
    let Some(live) = Live::start() else { return };
    live.usable_server();
    let service = live.create_in(
        format!(
            "service create --docker-compose - {} --name {}",
            live.place("running"),
            Live::name("running")
        ),
        COMPOSE,
    );
    live.later(format!(
        "service delete {service} --yes --no-docker-cleanup"
    ));
    let status = |live: &Live| {
        live.json(format!("service get {service}"))["status"]
            .as_str()
            .unwrap_or_default()
            .to_owned()
    };

    live.ok(format!("service start {service}"));
    wait_for("running service", 5, || {
        status(&live).starts_with("running").then_some(())
    });
    let logs = wait_for("log line", 2, || {
        let logs = live.ok(format!(
            "service logs {service} --sub-service-name web --lines 30"
        ));
        (!logs.trim().is_empty()).then_some(logs)
    });
    assert!(
        logs.contains("nginx") || logs.contains("docker-entrypoint"),
        "{logs}"
    );
    let web = live.json(format!("service application list {service}"))[0]["uuid"]
        .as_str()
        .unwrap()
        .to_owned();
    live.ok(format!("service application logs {service} {web} -n 5"));
    assert!(
        live.fails(
            format!("service logs {service} --sub-service-name clitest-none"),
            5
        )
        .len()
            > 1
    );

    parts_of_a_running_service(&live, &service, &web);

    // Stop first, then restart: a restart of a running service would show
    // "running" at once, before the restart is done.
    live.ok(format!("service stop {service} --no-docker-cleanup"));
    wait_for("stopped service", 3, || {
        status(&live).starts_with("exited").then_some(())
    });
    live.ok(format!("service restart {service}"));
    wait_for("running service", 5, || {
        status(&live).starts_with("running").then_some(())
    });
}

/// A service with a `PostgreSQL` part.
const COMPOSE_WITH_POSTGRES: &str = "\
services:
  web:
    image: nginx:alpine
  db:
    image: postgres:18-alpine
    environment:
      - POSTGRES_USER=shopper
      - POSTGRES_PASSWORD=clitest-import
      - POSTGRES_DB=shop
";

/// A new service whose `PostgreSQL` part runs and takes connections. Gives
/// the service and the part.
fn service_with_postgres(live: &Live) -> (String, String) {
    live.usable_server();
    let service = live.create_in(
        format!(
            "service create --docker-compose - {} --name {}",
            live.place("import"),
            Live::name("import")
        ),
        COMPOSE_WITH_POSTGRES,
    );
    live.later(format!(
        "service delete {service} --yes --no-docker-cleanup"
    ));
    let databases = live.json(format!("service database list {service}"));
    let database = find(&databases, "name", "db").unwrap_or_else(|| panic!("no db in {databases}"))
        ["uuid"]
        .as_str()
        .unwrap()
        .to_owned();
    live.ok(format!("service start {service}"));
    wait_for("running service", 5, || {
        live.json(format!("service get {service}"))["status"]
            .as_str()?
            .starts_with("running")
            .then_some(())
    });
    // An import needs the status of the database itself to be running
    // (Coolify's `StartDatabaseImport`), and it can come after the status of
    // the service.
    wait_for("running database of the service", 5, || {
        live.json(format!("service database get {service} {database}"))["status"]
            .as_str()?
            .starts_with("running")
            .then_some(())
    });
    wait_for("start line in the logs", 3, || {
        let logs = live.ok(format!(
            "service database logs {service} {database} --lines 200"
        ));
        logs.contains("ready to accept connections").then_some(())
    });
    (service, database)
}

/// What can't be imported: each one fails before or at Coolify, with its
/// own exit code.
fn imports_that_are_refused(live: &Live, service: &str, database: &str) {
    live.fails(
        format!("service database import upload {service} {database} /clitest/no-such-file.sql"),
        3,
    );
    live.fails(
        format!(
            "service database import start {service} {database} --upload-id x --server-path /tmp/x"
        ),
        2,
    );
    live.fails(
        format!("service database import start {service} {database}"),
        2,
    );
    let refused = live.fails(
        format!("service database import start {service} {database} --upload-id clitest-none"),
        1,
    );
    assert!(refused.contains("valid UUID"), "{refused}");
    let refused = live.fails(
        format!("service database import start {service} clitest-none --server-path /tmp/x"),
        5,
    );
    assert!(refused.contains("Service database not found"), "{refused}");
    live.fails(
        format!("service database import status {service} {database} 999999999"),
        5,
    );
}

/// A local backup file goes into a database of a service: in two steps
/// (upload, then start), and in one. The proof that both imports ran is a
/// third import with a query: its output has the number of rows. A file
/// that `PostgreSQL` refuses ends with an error and the reason.
#[test]
fn a_database_of_a_service_takes_a_backup_file() {
    let Some(live) = Live::start() else { return };
    let (service, database) = service_with_postgres(&live);
    let file = |name: &str, sql: &str| {
        let path = live.home.path().join(name);
        std::fs::write(&path, sql).unwrap();
        path.to_str().unwrap().to_owned()
    };
    // An import of a local file in one step, which waits for the end.
    let import = |file: &str| {
        [
            "service",
            "database",
            "import",
            "start",
            &service,
            &database,
            "--file",
            file,
            "--wait",
            "--poll-interval",
            "2",
        ]
        .map(str::to_owned)
        .to_vec()
    };
    let rows = file(
        "rows.sql",
        "create table if not exists clitest_import (id int);\ninsert into clitest_import values (1);\n",
    );

    // In two steps.
    let uploaded = live.json([
        "service", "database", "import", "upload", &service, &database, &rows,
    ]);
    assert_eq!(uploaded["filename"], "rows.sql", "{uploaded}");
    let upload = uploaded["upload_id"]
        .as_str()
        .unwrap_or_else(|| panic!("no upload ID in {uploaded}"))
        .to_owned();
    let started = live.json(format!(
        "service database import start {service} {database} --upload-id {upload}"
    ));
    let activity = started["id"]
        .as_u64()
        .unwrap_or_else(|| panic!("no import ID in {started}"))
        .to_string();
    // --wait ends with the import, and with success only when it worked.
    let output = live.ok(format!(
        "service database import status {service} {database} {activity} --wait --poll-interval 2"
    ));
    assert!(output.contains("INSERT 0 1"), "{output}");
    let state = live.json(format!(
        "service database import status {service} {database} {activity}"
    ));
    assert_eq!(state["status"], "finished", "{state}");
    assert_eq!(state["exit_code"], 0, "{state}");
    // In one step.
    live.ok(import(&rows));
    // The proof: the table has one row from each import.
    let count = file(
        "count.sql",
        "select 'rows=' || count(*) from clitest_import;\n",
    );
    let output = live.ok(import(&count));
    assert!(output.contains("rows=2"), "{output}");

    // A file that PostgreSQL refuses: the import ends as an error, with
    // the reason of PostgreSQL.
    let broken = file("broken.sql", "select * from clitest_no_such_table;\n");
    let out = live.run(import(&broken));
    let (said, reason) = (
        String::from_utf8_lossy(&out.stderr),
        String::from_utf8_lossy(&out.stdout),
    );
    assert_eq!(out.status.code(), Some(1), "{said}");
    assert!(said.contains("ended as error"), "{said}");
    assert!(reason.contains("clitest_no_such_table"), "{reason}");

    imports_that_are_refused(&live, &service, &database);
    live.ok(format!("service stop {service} --no-docker-cleanup"));
}

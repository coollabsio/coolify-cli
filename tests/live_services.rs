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

    let volume = Live::name("volume");
    let created = live.run(format!(
        "service storage create {service} --type persistent --name {volume} --mount-path /clitest-data --resource-uuid {}",
        live.json(format!("service application list {service}"))[0]["uuid"].as_str().unwrap()
    ));
    assert!(created.status.success(), "{created:?}");
    assert!(
        live.json(format!("service storage list {service}"))
            .to_string()
            .contains("/clitest-data")
    );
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
        "services:\n  web:\n    image: nginx:alpine\n",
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

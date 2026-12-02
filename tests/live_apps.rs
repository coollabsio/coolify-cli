//! Live tests of applications: every kind without Git access, settings,
//! variables, storages, scheduled tasks, tags, and deployments.
mod live;

use live::{Live, check_table, find, has, wait_for};
use serde_json::{Value, json};

/// A new application from a small image. It is not deployed.
fn image_app(live: &Live, what: &str) -> String {
    let app = live.create(format!(
        "app create dockerimage {} --name {} --docker-registry-image-name nginx \
         --docker-registry-image-tag alpine --ports-exposes 80",
        live.place(what),
        Live::name(what)
    ));
    live.later(format!("app delete {app} --yes --no-docker-cleanup"));
    app
}

#[test]
fn every_kind_without_a_git_account_is_created() {
    let Some(live) = Live::start() else { return };
    let place = live.place("kinds");

    let image = live.create(format!(
        "app create dockerimage {place} --name {} --docker-registry-image-name nginx \
         --docker-registry-image-tag alpine --ports-exposes 80 --description tests",
        Live::name("image")
    ));
    live.later(format!("app delete {image} --yes --no-docker-cleanup"));
    let saved = live.json(format!("app get {image}"));
    assert_eq!(saved["build_pack"], "dockerimage");
    assert_eq!(saved["docker_registry_image_name"], "nginx");
    assert_eq!(saved["docker_registry_image_tag"], "alpine");
    assert_eq!(saved["ports_exposes"], "80");
    assert_eq!(saved["description"], "tests");

    let dockerfile =
        "FROM nginx:alpine\nRUN echo clitest > /usr/share/nginx/html/index.html\nEXPOSE 80\n";
    let built = live.create_in(
        format!(
            "app create dockerfile {place} --name {} --dockerfile - --ports-exposes 80",
            Live::name("dockerfile")
        ),
        dockerfile,
    );
    live.later(format!("app delete {built} --yes --no-docker-cleanup"));
    let saved = live.json(format!("app get {built} --show-sensitive"));
    assert_eq!(saved["build_pack"], "dockerfile");
    assert_eq!(
        saved["dockerfile"].as_str().unwrap().trim(),
        dockerfile.trim()
    );

    let public = live.create(format!(
        "app create public {place} --name {} --git-repository https://github.com/coollabsio/coolify-examples \
         --git-branch main --build-pack nixpacks --ports-exposes 3000 --base-directory /nodejs",
        Live::name("public")
    ));
    live.later(format!("app delete {public} --yes --no-docker-cleanup"));
    let saved = live.json(format!("app get {public}"));
    assert_eq!(saved["build_pack"], "nixpacks");
    assert_eq!(saved["git_branch"], "main");
    assert_eq!(saved["base_directory"], "/nodejs");
    assert!(
        saved["git_repository"]
            .as_str()
            .unwrap()
            .contains("coollabsio/coolify-examples")
    );

    let apps = live.json("app list");
    for app in [&image, &built, &public] {
        assert!(has(&apps, "uuid", app), "{app} is not in the list");
        // The detail view has no row that breaks the table.
        check_table(&live.ok(format!("app get {app}")));
    }
    check_table(&live.ok("app list"));

    // What Coolify can't take is refused with a reason.
    live.fails(format!("app create dockerimage {place}"), 2);
    live.fails(
        format!(
            "app create public {place} --git-repository x --git-branch main --build-pack cobol"
        ),
        2,
    );
    let no_server = live.run(
        "app create dockerimage --server-uuid clitest-none --project-uuid clitest-none \
         --environment-name production --docker-registry-image-name nginx",
    );
    assert!(
        matches!(no_server.status.code(), Some(1 | 5)),
        "{no_server:?}"
    );

    for app in [image, built, public] {
        live.ok(format!("app delete {app} --yes --no-docker-cleanup"));
        wait_for("end of the application", 2, || {
            live.gone(format!("app get {app}")).then_some(())
        });
    }
}

#[test]
fn settings_change() {
    let Some(live) = Live::start() else { return };
    let app = image_app(&live, "settings");
    let domain = format!("https://{}.example.com", Live::name("site"));
    live.ok(format!(
        "app update {app} --name {} --description tests --domains {domain} --ports-exposes 80,8080 \
         --health-check-enabled --health-check-path /health --docker-tag stable-alpine \
         --set limits_memory=128m --set is_force_https_enabled=false",
        Live::name("renamed")
    ));
    let saved = live.json(format!("app get {app}"));
    assert_eq!(saved["description"], "tests");
    assert_eq!(saved["fqdn"], domain.as_str());
    assert_eq!(saved["ports_exposes"], "80,8080");
    assert_eq!(saved["health_check_enabled"], true);
    assert_eq!(saved["health_check_path"], "/health");
    assert_eq!(saved["docker_registry_image_tag"], "stable-alpine");
    assert_eq!(saved["limits_memory"], "128m");
    assert!(
        saved["name"]
            .as_str()
            .unwrap()
            .starts_with("clitest-renamed")
    );

    // A JSON object reaches every field too.
    live.ok_in(
        format!("app update {app} --json -"),
        r#"{"limits_cpus":"0.5","health_check_enabled":false}"#,
    );
    let saved = live.json(format!("app get {app}"));
    assert_eq!(saved["limits_cpus"], "0.5");
    assert_eq!(saved["health_check_enabled"], false);

    live.fails(format!("app update {app}"), 2);
    // Coolify names the field that it does not know.
    assert!(
        live.fails(format!("app update {app} --set clitest_no_field=1"), 1)
            .contains("clitest_no_field")
    );
    live.fails("app update clitest-none --description x", 5);
    assert!(has(&live.json("resource list"), "uuid", &app));
}

#[test]
fn variables() {
    let Some(live) = Live::start() else { return };
    let app = image_app(&live, "env");
    live.ok(format!(
        "app env create {app} --key GREETING --value hello --comment first"
    ));
    // The same key again is a conflict.
    assert_ne!(
        live.run(format!("app env create {app} --key GREETING --value again"))
            .status
            .code(),
        Some(0)
    );
    live.ok(format!("app env update {app} GREETING --value hi"));
    assert_eq!(
        live.json(format!("app env get {app} GREETING --show-sensitive"))["value"],
        "hi"
    );
    assert_eq!(
        live.json(format!("app env get {app} GREETING"))["value"],
        "********"
    );
    assert!(!live.ok(format!("app env list {app}")).contains("\thi"));

    // Coolify also makes a copy of each new variable for preview
    // deployments. The copy changes apart from the normal one.
    live.ok(format!(
        "app env update {app} GREETING --value preview-hi --preview"
    ));
    live.ok(format!(
        "app env create {app} --key ONLY_PREVIEW --value 1 --preview"
    ));
    let normal = live.json(format!("app env list {app} --show-sensitive"));
    assert_eq!(find(&normal, "key", "GREETING").unwrap()["value"], "hi");
    assert!(!has(&normal, "key", "ONLY_PREVIEW"), "{normal}");
    let preview = live.json(format!("app env list {app} --preview --show-sensitive"));
    assert_eq!(
        find(&preview, "key", "GREETING").unwrap()["value"],
        "preview-hi"
    );
    assert!(has(&preview, "key", "ONLY_PREVIEW"), "{preview}");
    let all = live.json(format!("app env list {app} --all"));
    assert_eq!(
        all.as_array().unwrap().len(),
        normal.as_array().unwrap().len() + preview.as_array().unwrap().len()
    );
    live.ok(format!(
        "app env update {app} GREETING --value preview-hello --preview"
    ));
    assert_eq!(
        live.json(format!("app env get {app} GREETING -s"))["value"],
        "hi",
        "the normal one changed"
    );

    // A .env file: new keys are added, old ones change, nothing is deleted.
    live.ok_in(
        format!("app env sync {app} --file - --build-time=false"),
        "# a comment\nGREETING=synced\nexport COLOR=\"dark blue\" # note\nEMPTY=\nQUOTE='it''s'\n",
    );
    let variables = live.json(format!("app env list {app} --show-sensitive"));
    assert_eq!(
        find(&variables, "key", "GREETING").unwrap()["value"],
        "synced"
    );
    let color = find(&variables, "key", "COLOR").unwrap();
    assert_eq!(color["value"], "dark blue");
    assert_eq!(color["is_buildtime"], false);
    assert!(has(&variables, "key", "EMPTY"), "{variables}");
    check_table(&live.ok(format!("app env list {app} --all")));

    // More than one line, and text that a shell would change.
    let lines = "first line\nsecond $LINE `x` \"quoted\"\n\tthird";
    live.ok_in(
        format!("app env create {app} --key LINES --value - --is-multiline --is-literal"),
        lines,
    );
    assert_eq!(
        live.json(format!("app env get {app} LINES -s"))["value"],
        lines
    );

    // A key means the normal variable. The copy for preview deployments
    // stays, and is found and deleted with --preview.
    live.ok(format!("app env delete {app} COLOR --yes"));
    assert!(
        live.fails(format!("app env get {app} COLOR"), 5)
            .contains("--preview")
    );
    live.fails(format!("app env delete {app} COLOR --yes"), 5);
    assert_eq!(
        live.json(format!("app env get {app} COLOR --preview -s"))["value"],
        "dark blue"
    );
    live.ok(format!("app env delete {app} COLOR --preview --yes"));
    live.fails(format!("app env get {app} COLOR --preview"), 5);
    live.fails(format!("app env delete {app} GREETING"), 2);
}

#[test]
fn storages() {
    let Some(live) = Live::start() else { return };
    let app = image_app(&live, "extras");

    live.ok(format!(
        "app storage create {app} --type persistent --name {} --mount-path /clitest-data",
        Live::name("volume")
    ));
    live.ok_in(
        format!("app storage create {app} --type file --mount-path /clitest/site.conf --content -"),
        "server { listen 80; }",
    );
    let storages = live.json(format!("app storage list {app} --show-sensitive"));
    let volume = storages["persistent_storages"][0]["uuid"]
        .as_str()
        .unwrap_or_else(|| panic!("{storages}"))
        .to_owned();
    let file = storages["file_storages"][0]["uuid"]
        .as_str()
        .unwrap_or_else(|| panic!("{storages}"))
        .to_owned();
    assert_eq!(
        storages["file_storages"][0]["content"],
        "server { listen 80; }"
    );
    check_table(&live.ok(format!("app storage list {app}")));
    live.ok_in(
        format!("app storage update {app} {file} --type file --content -"),
        "server { listen 8080; }",
    );
    let storages = live.json(format!("app storage list {app} --show-sensitive"));
    assert_eq!(
        storages["file_storages"][0]["content"],
        "server { listen 8080; }"
    );
    live.ok(format!("app storage delete {app} {volume} --yes"));
    live.ok(format!("app storage delete {app} {file} --yes"));
    let storages = live.json(format!("app storage list {app}"));
    assert_eq!(storages["persistent_storages"], json!([]));
    assert_eq!(storages["file_storages"], json!([]));
}

#[test]
fn scheduled_tasks() {
    let Some(live) = Live::start() else { return };
    let app = image_app(&live, "tasks");
    let created = live.json([
        "app",
        "task",
        "create",
        &app,
        "--name",
        "clitest-task",
        "--command",
        "echo clitest",
        "--frequency",
        "0 4 * * *",
    ]);
    let task = created["uuid"]
        .as_str()
        .unwrap_or_else(|| panic!("{created}"))
        .to_owned();
    let tasks = live.json(format!("app task list {app}"));
    let saved = find(&tasks, "uuid", &task).unwrap_or_else(|| panic!("{tasks}"));
    assert_eq!(saved["command"], "echo clitest");
    assert_eq!(saved["frequency"], "0 4 * * *");
    live.ok(format!(
        "app task update {app} {task} --enabled=false --frequency daily --timeout 120"
    ));
    let tasks = live.json(format!("app task list {app}"));
    let saved = find(&tasks, "uuid", &task).unwrap();
    assert_eq!(saved["enabled"], false);
    assert_eq!(saved["frequency"], "daily");
    assert_eq!(saved["timeout"], 120);
    check_table(&live.ok(format!("app task list {app}")));
    live.json(format!("app task executions {app} {task}"));
    assert_ne!(
        live.run([
            "app",
            "task",
            "create",
            &app,
            "--name",
            "bad",
            "--command",
            "true",
            "--frequency",
            "whenever"
        ])
        .status
        .code(),
        Some(0)
    );
    live.ok(format!("app task delete {app} {task} --yes"));
    assert!(!has(
        &live.json(format!("app task list {app}")),
        "uuid",
        &task
    ));
}

#[test]
fn tags() {
    let Some(live) = Live::start() else { return };
    let app = image_app(&live, "tags");
    let (first, second) = (Live::name("tag"), Live::name("label"));
    live.ok(format!("app tag add {app} {first} {second}"));
    let tags = live.json(format!("app tag list {app}"));
    for tag in [&first, &second] {
        let uuid =
            find(&tags, "name", tag).unwrap_or_else(|| panic!("{tag} is not in {tags}"))["uuid"]
                .as_str()
                .unwrap();
        live.later(format!("tag delete {uuid} --yes"));
    }
    assert!(has(
        &live.json(format!("app list --tag {first}")),
        "uuid",
        &app
    ));
    live.ok(format!("app tag remove {app} {first}"));
    assert!(!has(
        &live.json(format!("app list --tag {first}")),
        "uuid",
        &app
    ));
    assert!(has(
        &live.json(format!("app tag list {app}")),
        "name",
        &second
    ));
}

/// Waits for the end of a deployment and returns its status.
fn deployed(live: &Live, deployment: &str) -> String {
    wait_for("end of the deployment", 10, || {
        let status = live.json(format!("deploy get {deployment}"))["status"]
            .as_str()?
            .to_owned();
        ["finished", "failed", "cancelled-by-user"]
            .contains(&status.as_str())
            .then_some(status)
    })
}

fn status(live: &Live, app: &str) -> String {
    live.json(format!("app get {app}"))["status"]
        .as_str()
        .unwrap_or_default()
        .to_owned()
}

/// A scheduled task of a running application runs when it is asked to.
fn a_task_runs_now(live: &Live, app: &str) {
    let created = live.json([
        "app",
        "task",
        "create",
        app,
        "--name",
        "clitest-now",
        "--command",
        "nginx -v",
        "--frequency",
        "0 0 1 1 *",
    ]);
    let task = created["uuid"]
        .as_str()
        .unwrap_or_else(|| panic!("{created}"))
        .to_owned();
    live.ok(format!("app task execute {app} {task}"));
    let run = wait_for("end of the task", 3, || {
        let runs = live.json(format!("app task executions {app} {task}"));
        let run = runs["executions"]
            .as_array()
            .or_else(|| runs.as_array())?
            .first()?
            .clone();
        (run["status"] != "running").then_some(run)
    });
    assert_eq!(run["status"], "success", "{run}");
    check_table(&live.ok(format!("app task executions {app} {task}")));
    live.ok(format!("app task delete {app} {task} --yes"));
}

/// An application deploys, runs, restarts, and stops, and each way to
/// start a deployment gives the UUID of the deployment.
#[test]
fn an_application_deploys_in_every_way() {
    let Some(live) = Live::start() else { return };
    live.usable_server();
    let app = image_app(&live, "deploy");
    let name = live.json(format!("app get {app}"))["name"]
        .as_str()
        .unwrap()
        .to_owned();
    let tag = Live::name("deploy");
    live.ok(format!("app tag add {app} {tag}"));
    let tags = live.json("tag list");
    let tag_uuid = find(&tags, "name", &tag).unwrap()["uuid"].as_str().unwrap();
    live.later(format!("tag delete {tag_uuid} --yes"));
    live.ok(format!("app env create {app} --key GREETING --value hello"));

    // `deploy uuid` prints the UUID of each deployment that it started,
    // and --follow ends with the deployment.
    let deployment = live.ok(format!("deploy uuid {app}")).trim().to_owned();
    assert!(
        !deployment.is_empty() && !deployment.contains(char::is_whitespace),
        "{deployment}"
    );
    let followed = live.ok(format!("app deployments logs {app} {deployment} --follow"));
    let log = live.ok(format!("app deployments logs {app} {deployment}"));
    assert_eq!(deployed(&live, &deployment), "finished", "{log}");
    assert_ne!(log.trim(), "");
    assert_ne!(followed.trim(), "", "--follow printed nothing");
    let json_log = live.json(format!("app deployments logs {app} {deployment} --lines 5"));
    assert!(json_log["logs"].is_string(), "{json_log}");
    let deployments = live.json(format!("app deployments list {app}"));
    assert!(
        has(&deployments["deployments"], "deployment_uuid", &deployment),
        "{deployments}"
    );
    check_table(&live.ok(format!("app deployments list {app}")));
    assert_eq!(
        live.json(format!("deploy get {deployment}"))["status"],
        "finished"
    );

    wait_for("running application", 3, || {
        status(&live, &app).starts_with("running").then_some(())
    });
    live.ok(format!("app logs {app} --lines 20"));
    assert!(live.json(format!("app logs {app} -n 5 --show-timestamps"))["logs"].is_string());
    live.json(format!("app rollback images {app}"));
    live.json(format!("app previews list {app}"));
    live.json(format!("app destinations list {app}"));

    a_task_runs_now(&live, &app);

    // By name, by tag, and several names in one request. --wait ends with
    // the deployment.
    for command in [
        format!("deploy name {name} --wait"),
        format!("deploy tag {tag}"),
        format!("deploy batch {name}"),
    ] {
        let started = live.ok(command.as_str());
        let deployment = started.trim();
        assert!(
            !deployment.is_empty() && !deployment.contains(char::is_whitespace),
            "{command}: {started:?}"
        );
        assert_eq!(deployed(&live, deployment), "finished", "{command}");
    }
    live.fails("deploy name clitest-no-such-name", 5);
    live.json("deploy list");

    // A deployment that is cancelled right away ends as cancelled, or it
    // was faster and finished.
    let started = live.json(format!("app restart {app}"));
    let deployment = started["deployment_uuid"]
        .as_str()
        .unwrap_or_else(|| panic!("{started}"))
        .to_owned();
    let cancel = live.run(format!("deploy cancel {deployment} --yes"));
    let end = deployed(&live, &deployment);
    assert!(
        end == "cancelled-by-user" || end == "finished",
        "{end}: {cancel:?}"
    );

    live.ok(format!("app stop {app} --no-docker-cleanup"));
    wait_for("stopped application", 3, || {
        status(&live, &app).starts_with("exited").then_some(())
    });
    // `app start` deploys it again, and --wait ends with the deployment.
    let started: Value = live.json(format!("app start {app} --wait --timeout 600"));
    let deployment = started["deployment_uuid"]
        .as_str()
        .unwrap_or_else(|| panic!("{started}"));
    assert_eq!(deployed(&live, deployment), "finished");
    live.ok(format!("app stop {app} --no-docker-cleanup"));
    wait_for("stopped application", 3, || {
        status(&live, &app).starts_with("exited").then_some(())
    });
}

/// An application moves to another environment, and is copied.
#[test]
fn move_and_clone() {
    let Some(live) = Live::start() else { return };
    let (server, project) = (live.server(), live.project("move"));
    let app = live.create(format!(
        "app create dockerimage --server-uuid {server} --project-uuid {project} --environment-name production \
         --name {} --docker-registry-image-name nginx --docker-registry-image-tag alpine --ports-exposes 80",
        Live::name("move")
    ));
    live.later(format!("app delete {app} --yes --no-docker-cleanup"));
    live.ok(format!("app env create {app} --key COPIED --value yes"));
    live.ok(format!(
        "project environments create {project} --name staging"
    ));
    let staging = live.json(format!("project environments get {project} staging"))["uuid"]
        .as_str()
        .unwrap()
        .to_owned();
    live.ok(format!("app move {app} --environment-uuid {staging}"));
    let moved = live.json(format!("project environments get {project} staging"));
    assert!(
        moved.to_string().contains(&app),
        "the application is not in staging: {moved}"
    );

    let destination = live.json("destination list")[0]["uuid"]
        .as_str()
        .expect("a destination")
        .to_owned();
    let name = Live::name("copy");
    let copy = live.create(format!(
        "app clone {app} --destination {destination} --name {name}"
    ));
    live.later(format!("app delete {copy} --yes --no-docker-cleanup"));
    assert_ne!(copy, app);
    assert_eq!(live.json(format!("app get {copy}"))["name"], name.as_str());
    // The copy has the variables of the original.
    assert!(has(
        &live.json(format!("app env list {copy}")),
        "key",
        "COPIED"
    ));
}

/// The body of `GET /` at a port of the machine that Coolify runs on, or
/// `None` when nothing answers with a success there.
fn page(live: &Live, port: u16) -> Option<String> {
    use std::io::{Read, Write};
    let host = live
        .url
        .split("://")
        .nth(1)?
        .split([':', '/'])
        .next()?
        .to_owned();
    let address = std::net::ToSocketAddrs::to_socket_addrs(&(host.as_str(), port))
        .ok()?
        .next()?;
    let mut stream =
        std::net::TcpStream::connect_timeout(&address, std::time::Duration::from_secs(5)).ok()?;
    stream
        .set_read_timeout(Some(std::time::Duration::from_secs(5)))
        .ok()?;
    stream
        .write_all(format!("GET / HTTP/1.0\r\nHost: {host}\r\n\r\n").as_bytes())
        .ok()?;
    let mut answer = String::new();
    stream.read_to_string(&mut answer).ok()?;
    let (head, body) = answer.split_once("\r\n\r\n")?;
    head.starts_with("HTTP/1.1 200").then(|| body.to_owned())
}

/// The proof that a deployment does what the commands said: the container
/// is built from the Dockerfile that was sent, listens on the port that was
/// mapped, and has the variable with the value that was set.
#[test]
fn a_deployed_application_serves_what_was_set() {
    const PORT: u16 = 18480;
    let Some(live) = Live::start_throwaway() else {
        return;
    };
    live.usable_server();
    // The page is the value of GREETING at the start of the container.
    let dockerfile = "FROM nginx:alpine\n\
        CMD [\"sh\", \"-c\", \"echo \\\"$GREETING\\\" > /usr/share/nginx/html/index.html && exec nginx -g 'daemon off;'\"]\n";
    let app = live.create_in(
        format!(
            "app create dockerfile {} --name {} --dockerfile - --ports-exposes 80 --ports-mappings {PORT}:80",
            live.place("proof"),
            Live::name("proof")
        ),
        dockerfile,
    );
    live.later(format!("app delete {app} --yes --no-docker-cleanup"));
    let first = "hello from the first deployment";
    live.ok([
        "app", "env", "create", &app, "--key", "GREETING", "--value", first,
    ]);

    let deployment = live.ok(format!("deploy uuid {app}")).trim().to_owned();
    let log = live.ok(format!("app deployments logs {app} {deployment} --follow"));
    assert_eq!(deployed(&live, &deployment), "finished", "{log}");
    let served = wait_for("answer of the application", 3, || page(&live, PORT));
    assert_eq!(served.trim(), first);

    // A new value reaches the container with the next deployment, not before.
    let second = "hello from the second deployment";
    live.ok(["app", "env", "update", &app, "GREETING", "--value", second]);
    assert_eq!(page(&live, PORT).as_deref().map(str::trim), Some(first));
    let deployment = live.ok(format!("deploy uuid {app}")).trim().to_owned();
    assert_eq!(deployed(&live, &deployment), "finished");
    wait_for("new answer of the application", 3, || {
        page(&live, PORT).filter(|served| served.trim() == second)
    });

    // A stopped application answers no more.
    live.ok(format!("app stop {app} --no-docker-cleanup"));
    wait_for("closed port", 3, || {
        page(&live, PORT).is_none().then_some(())
    });
}

/// An application from a private repository, with a deploy key. It is not
/// deployed: the key is not one that the repository knows.
#[test]
fn an_application_with_a_deploy_key() {
    let Some(live) = Live::start() else { return };
    let key_file = live.home.path().join("deploy-key");
    let made = std::process::Command::new("ssh-keygen")
        .args(["-t", "ed25519", "-q", "-N", "", "-C", "clitest", "-f"])
        .arg(&key_file)
        .status()
        .unwrap();
    assert!(made.success());
    let key = live.create([
        "private-key",
        "add",
        &Live::name("deploy"),
        key_file.to_str().unwrap(),
    ]);
    live.later(format!("private-key remove {key} --yes"));
    let app = live.create(format!(
        "app create deploy-key {} --private-key-uuid {key} --name {} \
         --git-repository git@github.com:coollabsio/coolify-examples.git --git-branch main --build-pack static \
         --ports-exposes 80",
        live.place("deploykey"),
        Live::name("deploykey")
    ));
    live.later(format!("app delete {app} --yes --no-docker-cleanup"));
    let saved = live.json(format!("app get {app}"));
    assert_eq!(saved["build_pack"], "static");
    assert!(
        saved["git_repository"]
            .as_str()
            .unwrap()
            .contains("coollabsio/coolify-examples"),
        "{saved}"
    );
    // A key that an application uses can't be removed.
    assert_ne!(
        live.run(format!("private-key remove {key} --yes"))
            .status
            .code(),
        Some(0)
    );
    // A key that does not exist is refused.
    let place = live.place("nokey");
    assert_ne!(
        live.run(format!(
            "app create deploy-key {place} --private-key-uuid clitest-none --git-repository git@github.com:a/b.git \
             --git-branch main --build-pack static"
        ))
        .status
        .code(),
        Some(0)
    );
    live.ok(format!("app delete {app} --yes --no-docker-cleanup"));
    wait_for("end of the application", 2, || {
        live.gone(format!("app get {app}")).then_some(())
    });
}

/// A server with two destinations, and the rule for more destinations of
/// one application.
#[test]
fn more_destinations() {
    let Some(live) = Live::start() else { return };
    let (server, project) = (live.server(), live.project("destinations"));
    let first = live.json("destination list")[0]["uuid"]
        .as_str()
        .expect("a destination")
        .to_owned();
    // The name sorts after "coolify": see the destination test of the servers.
    let network = format!("net-{}", Live::name("c"));
    let second = live.create(format!(
        "destination create --server {server} --network {network}"
    ));
    live.later(format!("destination delete {second} --yes"));
    // With two destinations on the server, a new application must name one.
    let image =
        "--docker-registry-image-name nginx --docker-registry-image-tag alpine --ports-exposes 80";
    let place =
        format!("--server-uuid {server} --project-uuid {project} --environment-name production");
    assert!(
        live.fails(format!("app create dockerimage {place} {image}"), 1)
            .contains("destination")
    );
    let app = live.create(format!(
        "app create dockerimage {place} {image} --destination-uuid {first} --name {}",
        Live::name("two")
    ));
    live.later(format!("app delete {app} --yes --no-docker-cleanup"));

    // More destinations are for more servers: Coolify refuses one on the
    // server that the application is on already, and the CLI shows why.
    let refused = live.fails(
        format!("app destinations add {app} --destination {second}"),
        1,
    );
    assert!(refused.contains("same server"), "{refused}");
    assert!(
        !live
            .json(format!("app destinations list {app}"))
            .to_string()
            .contains(&second)
    );
    check_table(&live.ok(format!("app destinations list {app}")));
    live.fails(format!("app destinations remove {app} {second}"), 2);
    assert_ne!(
        live.run(format!("app destinations remove {app} {second} --yes"))
            .status
            .code(),
        Some(0)
    );
    live.fails(
        format!("app destinations add {app} --destination clitest-none"),
        5,
    );
    live.ok(format!("app delete {app} --yes --no-docker-cleanup"));
    wait_for("end of the application", 2, || {
        live.gone(format!("app get {app}")).then_some(())
    });
    live.ok(format!("destination delete {second} --yes"));
}

/// The preview of a pull request of a Docker image application: it is
/// made, changed, deployed with its own image tag, and deleted.
#[test]
fn a_preview_deployment() {
    let Some(live) = Live::start() else { return };
    live.usable_server();
    let app = image_app(&live, "preview");
    live.ok(format!("app update {app} --is-preview-deployments-enabled"));
    assert_eq!(live.json(format!("app previews list {app}")), json!([]));
    live.fails(format!("app previews get {app} 7"), 5);

    live.ok(format!(
        "app previews create {app} 7 --docker-tag stable-alpine --no-deploy"
    ));
    let previews = live.json(format!("app previews list {app}"));
    assert_eq!(previews.as_array().unwrap().len(), 1, "{previews}");
    assert_eq!(previews[0]["pull_request_id"], 7);
    assert_eq!(
        live.json(format!("app previews get {app} 7"))["pull_request_id"],
        7
    );
    check_table(&live.ok(format!("app previews list {app}")));
    // The same pull request again makes no second preview.
    live.ok(format!(
        "app previews create {app} 7 --docker-tag stable-alpine --no-deploy"
    ));
    assert_eq!(
        live.json(format!("app previews list {app}"))
            .as_array()
            .unwrap()
            .len(),
        1
    );

    let domain = format!("https://{}.example.com", Live::name("pr7"));
    live.ok(format!("app previews update {app} 7 --domains {domain}"));
    assert_eq!(
        live.json(format!("app previews get {app} 7"))["domains"],
        domain.as_str()
    );
    live.fails(format!("app previews update {app} 7"), 2);
    // A variable for previews only.
    live.ok(format!(
        "app env create {app} --key PREVIEW_ONLY --value yes --preview"
    ));

    // The preview deploys with its own tag, next to the application.
    let deployment = live
        .ok(format!(
            "deploy uuid {app} --pull-request-id 7 --docker-tag stable-alpine"
        ))
        .trim()
        .to_owned();
    let log = live.ok(format!("app deployments logs {app} {deployment} --follow"));
    assert_eq!(deployed(&live, &deployment), "finished", "{log}");
    let started = live.json(format!("deploy get {deployment}"));
    assert_eq!(started["pull_request_id"], 7, "{started}");
    wait_for("log of the preview", 2, || {
        live.run(format!("app previews logs {app} 7 --lines 20"))
            .status
            .success()
            .then_some(())
    });
    // --pull-request-id 0 would be the application itself.
    live.fails(format!("deploy uuid {app} --pull-request-id 0"), 2);

    live.fails(format!("app previews delete {app} 7"), 2);
    live.ok(format!("app previews delete {app} 7 --yes"));
    wait_for("end of the preview", 2, || {
        live.gone(format!("app previews get {app} 7")).then_some(())
    });
}

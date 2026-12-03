//! Live tests of what happens when more than one client works on the same
//! thing at the same time: two people with the CLI, or one in the web UI
//! and one with the CLI.
//!
//! Each test runs real commands in parallel against the real Coolify. The
//! rules: no command crashes or hangs, each one ends with a success or a
//! clear refusal, nothing is there twice, no change of one client undoes a
//! change of another, and the end state is one that a client asked for.
mod live;

use live::{Live, find, wait_for};
use serde_json::Value;
use std::fmt::Write as _;
use std::process::{Command, Output, Stdio};

/// A new application from an image. Not deployed.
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

fn words(line: &str) -> Vec<String> {
    line.split(' ').map(str::to_owned).collect()
}

/// The exit code of each command, after the check that none crashed.
fn codes(commands: &[Vec<String>], outputs: &[Output]) -> Vec<i32> {
    commands
        .iter()
        .zip(outputs)
        .map(|(args, out)| live::check_exit(args, out))
        .collect()
}

/// How many variables of an application have this key (not for previews).
fn count_of(live: &Live, app: &str, key: &str) -> usize {
    live.json(format!("app env list {app}"))
        .as_array()
        .unwrap()
        .iter()
        .filter(|variable| variable["key"] == key && variable["is_preview"] != true)
        .count()
}

/// Checks a variable that clients added at the same moment, and leaves it
/// there once.
///
/// Coolify looks for the key and then adds the variable, without a lock, so
/// two clients can both add it (seen with Coolify 4.5 and 4.6; the database
/// of 4.7.10 refuses the second one, and that client gets a 500). The CLI
/// can't prevent that. What it must do then: refuse each command by key
/// with the UUIDs, change nothing, and repair it with deletes by UUID.
fn one_after_the_race(live: &Live, app: &str, key: &str) {
    let all = live.json(format!("app env list {app}"));
    let uuids = |preview: bool| -> Vec<String> {
        let same = |item: &&Value| item["key"] == key && (item["is_preview"] == true) == preview;
        all.as_array()
            .unwrap()
            .iter()
            .filter(same)
            .map(|item| item["uuid"].as_str().unwrap().to_owned())
            .collect()
    };
    let normal = uuids(false);
    assert!(!normal.is_empty(), "{key} is not there");
    if normal.len() > 1 {
        eprintln!("Coolify added {key} {} times", normal.len());
        for command in [
            format!("app env get {app} {key}"),
            format!("app env update {app} {key} --value guessed"),
            format!("app env update {app} {} --value guessed", normal[1]),
            format!("app env delete {app} {key} --yes"),
        ] {
            let said = live.fails(command.as_str(), 1);
            assert!(
                normal.iter().all(|uuid| said.contains(uuid.as_str())),
                "{command}: {said}"
            );
        }
        assert_eq!(
            count_of(live, app, key),
            normal.len(),
            "a refused command changed something"
        );
    }
    // The copies for previews, which Coolify makes by itself, go the same way.
    for extra in normal.iter().skip(1).chain(uuids(true).iter().skip(1)) {
        live.ok(format!("app env delete {app} {extra} --yes"));
    }
    assert_eq!(count_of(live, app, key), 1, "{key} after the repair");
}

/// Two clients change different settings of one application, again and
/// again, at the same time. No change of one undoes a change of the other:
/// the CLI sends only the setting that it was asked to change.
#[test]
fn two_clients_change_different_settings() {
    const ROUNDS: usize = 12;
    let Some(live) = Live::start() else { return };
    let app = image_app(&live, "disjoint");
    live.ok(format!("app env create {app} --key COUNTER --value 0"));
    for round in 1..=ROUNDS {
        // The first client is "the other person": a raw request, as a web
        // UI or a script sends it. The others are CLI commands.
        let commands = vec![
            words(&format!(
                "api /applications/{app} -X patch -f description=other-{round}"
            )),
            words(&format!(
                "app update {app} --set limits_memory={}m",
                100 + round
            )),
            words(&format!(
                "app update {app} --health-check-path /health-{round}"
            )),
            words(&format!("app env update {app} COUNTER --value {round}")),
        ];
        let outputs = live.at_once(&commands);
        assert_eq!(codes(&commands, &outputs), [0, 0, 0, 0], "round {round}");
        // Each of the four changes of this round is there.
        let saved = live.json(format!("app get {app}"));
        assert_eq!(
            saved["description"],
            format!("other-{round}").as_str(),
            "round {round}"
        );
        assert_eq!(
            saved["limits_memory"],
            format!("{}m", 100 + round).as_str(),
            "round {round}"
        );
        assert_eq!(
            saved["health_check_path"],
            format!("/health-{round}").as_str(),
            "round {round}"
        );
        let counter = live.json(format!("app env get {app} COUNTER --show-sensitive"));
        assert_eq!(
            counter["value"],
            round.to_string().as_str(),
            "round {round}"
        );
    }
    // What nobody changed is as it was at the start.
    let saved = live.json(format!("app get {app}"));
    assert_eq!(saved["docker_registry_image_name"], "nginx");
    assert_eq!(saved["ports_exposes"], "80");
    assert_eq!(count_of(&live, &app, "COUNTER"), 1);
}

/// Many clients write one value at the same time. Each one works or is
/// refused with a reason, and the value at the end is one of theirs: whole,
/// not a mix, and readable.
#[test]
fn many_clients_write_one_value() {
    const CLIENTS: usize = 8;
    let Some(live) = Live::start() else { return };
    let app = image_app(&live, "samevalue");
    live.ok(format!("app env create {app} --key SHARED --value start"));
    let project = live.project("samevalue");
    for round in 0..3 {
        let values: Vec<String> = (0..CLIENTS)
            .map(|client| format!("round-{round}-client-{client}-{}", "x".repeat(200)))
            .collect();
        let commands: Vec<Vec<String>> = values
            .iter()
            .map(|value| words(&format!("app env update {app} SHARED --value {value}")))
            .collect();
        let outputs = live.at_once(&commands);
        let results = codes(&commands, &outputs);
        assert!(
            results.iter().all(|code| matches!(code, 0 | 1)),
            "round {round}: {results:?}"
        );
        assert!(results.contains(&0), "round {round}: no client could write");
        let saved = live.json(format!("app env get {app} SHARED --show-sensitive"));
        let saved = saved["value"].as_str().unwrap_or_default();
        assert!(
            values.iter().any(|value| value == saved),
            "round {round}: the value is none of the clients': {saved:?}"
        );
        assert_eq!(count_of(&live, &app, "SHARED"), 1, "round {round}");

        let commands: Vec<Vec<String>> = (0..CLIENTS)
            .map(|client| {
                words(&format!(
                    "project update {project} --description round-{round}-client-{client}"
                ))
            })
            .collect();
        let outputs = live.at_once(&commands);
        assert!(
            codes(&commands, &outputs).iter().all(|code| *code == 0),
            "round {round}"
        );
        let saved = live.json(format!("project get {project}"));
        assert!(
            saved["description"]
                .as_str()
                .unwrap()
                .starts_with(&format!("round-{round}-client-")),
            "{saved}"
        );
    }
}

/// Many clients create the same thing at the same time. Each one makes it
/// or is told that it is there, and it is there at the end. A tag is never
/// there twice. Coolify can add a variable or an environment twice (it
/// looks, then adds, without a lock): the CLI must then say so and not
/// guess, see `one_after_the_race`.
#[test]
fn many_clients_create_the_same_thing() {
    const CLIENTS: usize = 8;
    let Some(live) = Live::start() else { return };
    let app = image_app(&live, "samething");
    let project = live.project("samething");

    // A variable.
    let commands = vec![words(&format!("app env create {app} --key ONLY_ONE --value x")); CLIENTS];
    let results = codes(&commands, &live.at_once(&commands));
    assert!(
        results.iter().all(|code| matches!(code, 0 | 1)),
        "{results:?}"
    );
    assert!(
        results.contains(&0),
        "no client could create the variable: {results:?}"
    );
    one_after_the_race(&live, &app, "ONLY_ONE");
    // The commands by key still mean that one variable.
    live.ok(format!("app env update {app} ONLY_ONE --value y"));
    assert_eq!(
        live.json(format!("app env get {app} ONLY_ONE --show-sensitive"))["value"],
        "y"
    );

    // An environment of a project.
    let commands = vec![
        words(&format!(
            "project environments create {project} --name staging"
        ));
        CLIENTS
    ];
    let results = codes(&commands, &live.at_once(&commands));
    assert!(
        results.iter().all(|code| matches!(code, 0 | 1)),
        "{results:?}"
    );
    assert!(
        results.contains(&0),
        "no client could create the environment: {results:?}"
    );
    let environments = live.json(format!("project environments list {project}"));
    let named = environments
        .as_array()
        .unwrap()
        .iter()
        .filter(|item| item["name"] == "staging")
        .count();
    assert!(named >= 1, "{environments}");

    // Two `env sync` of one new file.
    let path = live.home.path().join("twice.env");
    std::fs::write(&path, "SYNC_A=1\nSYNC_B=2\nSYNC_C=3\n").unwrap();
    let sync = vec![
        "app".to_owned(),
        "env".to_owned(),
        "sync".to_owned(),
        app.clone(),
        "--file".to_owned(),
        path.to_str().unwrap().to_owned(),
    ];
    let commands = vec![sync; 2];
    let results = codes(&commands, &live.at_once(&commands));
    assert!(
        results.iter().all(|code| matches!(code, 0 | 1)),
        "{results:?}"
    );
    assert!(results.contains(&0), "no sync worked: {results:?}");
    for key in ["SYNC_A", "SYNC_B", "SYNC_C"] {
        one_after_the_race(&live, &app, key);
    }

    // A tag of the team.
    let name = Live::name("once");
    let commands = vec![words(&format!("tag create --name {name}")); CLIENTS];
    let results = codes(&commands, &live.at_once(&commands));
    let tags = live.json("tag list");
    let made: Vec<&Value> = tags
        .as_array()
        .unwrap()
        .iter()
        .filter(|tag| tag["name"] == name.as_str())
        .collect();
    for tag in &made {
        live.later(format!(
            "tag delete {} --yes",
            tag["uuid"].as_str().unwrap()
        ));
    }
    assert!(
        results.contains(&0),
        "no client could create the tag: {results:?}"
    );
    assert_eq!(made.len(), 1, "the tag is there {} times", made.len());
}

/// One client deletes a thing while others still change and read it. Each
/// of them gets a success or "not found", and the thing is gone at the end.
#[test]
fn a_delete_while_others_work() {
    let Some(live) = Live::start() else { return };
    // A project.
    let project = live.project("deleted");
    live.ok(format!(
        "project environments create {project} --name staging"
    ));
    let mut commands: Vec<Vec<String>> = Vec::new();
    for client in 0..4 {
        commands.push(words(&format!(
            "project update {project} --description client-{client}"
        )));
        commands.push(words(&format!("project get {project}")));
        commands.push(words(&format!("project environments list {project}")));
    }
    commands.insert(5, words(&format!("project delete {project} --yes")));
    let results = codes(&commands, &live.at_once(&commands));
    assert!(
        results.iter().all(|code| matches!(code, 0 | 1 | 5)),
        "{results:?}"
    );
    assert_eq!(results[5], 0, "the delete did not work: {results:?}");
    live.fails(format!("project get {project}"), 5);
    live.fails(format!("project update {project} --description late"), 5);

    // A variable.
    let app = image_app(&live, "deleted");
    live.ok(format!("app env create {app} --key GOING --value 0"));
    let mut commands: Vec<Vec<String>> = (0..6)
        .map(|client| words(&format!("app env update {app} GOING --value {client}")))
        .collect();
    commands.insert(3, words(&format!("app env delete {app} GOING --yes")));
    let results = codes(&commands, &live.at_once(&commands));
    assert!(
        results.iter().all(|code| matches!(code, 0 | 1 | 5)),
        "{results:?}"
    );
    assert_eq!(results[3], 0, "the delete did not work: {results:?}");
    // A late change may have made it again as a new variable; it is never
    // there twice, and a delete now removes what is left.
    assert!(count_of(&live, &app, "GOING") <= 1);
    live.any(format!("app env delete {app} GOING --yes"));
    assert_eq!(count_of(&live, &app, "GOING"), 0);
}

/// `env sync` reads the variables, then sends its file. Another client
/// adds and changes other variables during each sync: none of them is
/// lost, and no key is there twice. (Two syncs of one file at the same
/// moment are in `many_clients_create_the_same_thing`.)
#[test]
fn a_sync_keeps_what_another_client_adds() {
    let Some(live) = Live::start() else { return };
    let app = image_app(&live, "sync");
    let mut file = String::new();
    for n in 0..12 {
        writeln!(file, "FILE_{n}=value-{n}").unwrap();
    }
    let path = live.home.path().join("race.env");
    std::fs::write(&path, &file).unwrap();
    let path = path.to_str().unwrap().to_owned();
    for round in 0..4 {
        let mut commands = vec![vec![
            "app".to_owned(),
            "env".to_owned(),
            "sync".to_owned(),
            app.clone(),
            "--file".to_owned(),
            path.clone(),
        ]];
        commands.push(words(&format!(
            "app env create {app} --key OTHER_{round} --value mine-{round}"
        )));
        if round > 0 {
            commands.push(words(&format!(
                "app env update {app} OTHER_{} --value changed-{round}",
                round - 1
            )));
        }
        let results = codes(&commands, &live.at_once(&commands));
        assert!(
            results.iter().all(|code| matches!(code, 0 | 1)),
            "round {round}: {results:?}"
        );
        assert_eq!(results[0], 0, "round {round}: the sync failed");
        assert_eq!(
            results[1], 0,
            "round {round}: the other client could not add its variable"
        );
    }
    // One more sync, alone, so every key of the file is there for sure.
    live.ok(format!("app env sync {app} --file {path}"));
    let variables = live.json(format!("app env list {app} --show-sensitive"));
    for n in 0..12 {
        assert_eq!(count_of(&live, &app, &format!("FILE_{n}")), 1, "FILE_{n}");
        assert_eq!(
            find(&variables, "key", &format!("FILE_{n}")).unwrap()["value"],
            format!("value-{n}").as_str()
        );
    }
    for round in 0..4 {
        assert_eq!(
            count_of(&live, &app, &format!("OTHER_{round}")),
            1,
            "OTHER_{round} of the other client"
        );
    }
    assert_eq!(
        find(&variables, "key", "OTHER_3").unwrap()["value"],
        "mine-3"
    );
}

/// Three people start a deployment of one application at the same moment.
/// Each command ends cleanly, every deployment that started ends, and the
/// application runs.
#[test]
fn three_people_deploy_at_once() {
    let Some(live) = Live::start() else { return };
    live.usable_server();
    let app = image_app(&live, "deployrace");
    let commands = vec![
        words(&format!("deploy uuid {app}")),
        words(&format!("app start {app}")),
        words(&format!("deploy uuid {app} --format json")),
    ];
    let results = codes(&commands, &live.at_once(&commands));
    assert!(
        results.iter().all(|code| matches!(code, 0 | 1)),
        "{results:?}"
    );
    assert!(results.contains(&0), "no deployment started: {results:?}");
    // Every deployment of the application comes to an end.
    wait_for("end of every deployment", 10, || {
        let list = live.json(format!("app deployments list {app}"));
        let all = list["deployments"].as_array()?;
        let open = all
            .iter()
            .any(|d| matches!(d["status"].as_str(), Some("queued" | "in_progress")));
        (!all.is_empty() && !open).then_some(())
    });
    let list = live.json(format!("app deployments list {app}"));
    let finished = list["deployments"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|d| d["status"] == "finished")
        .count();
    assert!(finished >= 1, "no deployment finished: {list}");
    wait_for("running application", 3, || {
        live.json(format!("app get {app}"))["status"]
            .as_str()?
            .starts_with("running")
            .then_some(())
    });

    // A stop and a deployment at the same moment: both commands end, and
    // the application comes to rest in one of the two states.
    let commands = vec![
        words(&format!("app stop {app} --no-docker-cleanup")),
        words(&format!("deploy uuid {app}")),
    ];
    let results = codes(&commands, &live.at_once(&commands));
    assert!(
        results.iter().all(|code| matches!(code, 0 | 1)),
        "{results:?}"
    );
    wait_for("rest after the stop and the deployment", 10, || {
        let list = live.json(format!("app deployments list {app}"));
        let open = list["deployments"]
            .as_array()?
            .iter()
            .any(|d| matches!(d["status"].as_str(), Some("queued" | "in_progress")));
        (!open).then_some(())
    });
    let status = live.json(format!("app get {app}"))["status"]
        .as_str()
        .unwrap_or_default()
        .to_owned();
    assert!(
        status.starts_with("running") || status.starts_with("exited"),
        "{status}"
    );
    live.ok(format!("app stop {app} --no-docker-cleanup"));
}

/// Someone changes an application in the web UI while someone else changes
/// it with the CLI. The UI part is code inside Coolify that saves the
/// model as a page of the UI does (load, set one field, save), 30 times.
/// At the end, each side has its last value, and the CLI never failed.
#[test]
fn the_web_ui_and_the_cli_change_one_application() {
    const SAVES: usize = 30;
    let Some(live) = Live::start_throwaway() else {
        return;
    };
    let app = image_app(&live, "uirace");
    live.ok(format!("app env create {app} --key FROM_UI --value 0"));
    live.ok(format!("app env create {app} --key FROM_CLI --value 0"));
    // The UI: the description of the application, and the value of one variable.
    let php = format!(
        r#"$app = App\Models\Application::where("uuid", "{app}")->firstOrFail();
for ($i = 1; $i <= {SAVES}; $i++) {{
    $app->refresh();
    $app->description = "ui-" . $i;
    $app->save();
    $variable = $app->environment_variables()->where("key", "FROM_UI")->firstOrFail();
    $variable->value = "ui-" . $i;
    $variable->save();
    usleep(120000);
}}
echo "UI_DONE", PHP_EOL;"#
    );
    let ui = Command::new("sudo")
        .args([
            "docker",
            "exec",
            "coolify",
            "php",
            "artisan",
            "tinker",
            "--execute",
            &php,
        ])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("this test needs the Coolify container of the CI script");
    // The CLI: other settings and another variable, until the UI is done.
    let mut round = 0;
    let mut ui = Some(ui);
    let out = loop {
        round += 1;
        live.ok(format!(
            "app update {app} --set limits_memory={}m --health-check-path /cli-{round}",
            100 + round
        ));
        live.ok(format!("app env update {app} FROM_CLI --value cli-{round}"));
        if ui.as_mut().unwrap().try_wait().unwrap().is_some() {
            break ui.take().unwrap().wait_with_output().unwrap();
        }
        assert!(round < 2000, "the UI part did not end");
    };
    let said = String::from_utf8_lossy(&out.stdout);
    assert!(
        said.contains("UI_DONE"),
        "the UI part failed: {said} {}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(
        round >= 3,
        "the CLI made only {round} changes while the UI worked"
    );

    let saved = live.json(format!("app get {app}"));
    // The UI's last save is there: no CLI change put an older value back.
    assert_eq!(saved["description"], format!("ui-{SAVES}").as_str());
    assert_eq!(
        live.json(format!("app env get {app} FROM_UI --show-sensitive"))["value"],
        format!("ui-{SAVES}").as_str()
    );
    // And the CLI's last changes are there: no UI save put an older value back.
    assert_eq!(saved["limits_memory"], format!("{}m", 100 + round).as_str());
    assert_eq!(saved["health_check_path"], format!("/cli-{round}").as_str());
    assert_eq!(
        live.json(format!("app env get {app} FROM_CLI --show-sensitive"))["value"],
        format!("cli-{round}").as_str()
    );
    assert_eq!(count_of(&live, &app, "FROM_UI"), 1);
    assert_eq!(count_of(&live, &app, "FROM_CLI"), 1);
}

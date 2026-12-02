//! Two or more `coolify` commands change the config of this machine at the
//! same time: two terminals, a script next to a person, or agents that work
//! in parallel.
//!
//! The config has a lock, so each change waits for its turn. The rules: no
//! change is lost, nothing is there twice, a change that came too late gets
//! a clear reason, the file is always whole, and no command hangs.
mod common;

use common::{Fixture, coolify_routes, response};
use serde_json::Value;
use std::{
    fs::{self, File},
    io::{BufRead, BufReader, Write},
    net::TcpListener,
    path::PathBuf,
    process::Output,
    sync::{Arc, Barrier, Mutex},
    thread,
    time::{Duration, Instant},
};

/// A Coolify that answers the checks of `context add` and `set-token`, for
/// as many requests as come, until the test process ends. `before` runs
/// with the path of each request, before the answer goes out.
fn coolify(mut before: impl FnMut(&str) + Send + 'static) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    thread::spawn(move || {
        let routes = coolify_routes();
        for stream in listener.incoming().flatten() {
            let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
            let mut reader = BufReader::new(&stream);
            let mut first = String::new();
            let _ = reader.read_line(&mut first);
            loop {
                let mut line = String::new();
                if reader.read_line(&mut line).unwrap_or(0) == 0 || line.trim_end().is_empty() {
                    break;
                }
            }
            let path = first.split(' ').nth(1).unwrap_or_default();
            before(path);
            let answer = routes.iter().find(|(route, _)| *route == path).map_or_else(
                || response("404 Not Found", br#"{"message":"Not found."}"#),
                |(_, answer)| answer.clone(),
            );
            let _ = (&stream).write_all(&answer);
        }
    });
    url
}

fn words(line: &str) -> Vec<String> {
    line.split(' ').map(str::to_owned).collect()
}

/// Runs the commands at the same moment, each in its own process.
fn at_once(f: &Fixture, commands: &[Vec<String>]) -> Vec<Output> {
    let gate = Barrier::new(commands.len());
    thread::scope(|scope| {
        let runs: Vec<_> = commands
            .iter()
            .map(|args| {
                let gate = &gate;
                scope.spawn(move || {
                    let args: Vec<&str> = args.iter().map(String::as_str).collect();
                    gate.wait();
                    f.run(&args)
                })
            })
            .collect();
        runs.into_iter().map(|run| run.join().unwrap()).collect()
    })
}

fn said(out: &Output) -> String {
    String::from_utf8_lossy(&out.stderr).into_owned()
}

fn codes(outputs: &[Output]) -> Vec<i32> {
    outputs
        .iter()
        .map(|out| {
            out.status
                .code()
                .unwrap_or_else(|| panic!("killed: {}", said(out)))
        })
        .collect()
}

fn context<'a>(doc: &'a Value, name: &str) -> &'a Value {
    doc["instances"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["name"] == name)
        .unwrap_or_else(|| panic!("no context {name}: {doc}"))
}

/// The config is whole after the race: one active context, no name twice,
/// the fields that the CLI doesn't know are still there, and no temporary
/// file is left. Returns the names of the contexts.
fn whole(f: &Fixture) -> Vec<String> {
    let doc = f.read();
    let rows = doc["instances"].as_array().unwrap();
    let names: Vec<String> = rows
        .iter()
        .map(|row| row["name"].as_str().unwrap().to_owned())
        .collect();
    let mut unique = names.clone();
    unique.sort();
    unique.dedup();
    assert_eq!(unique.len(), names.len(), "a name is there twice: {doc}");
    let active = rows.iter().filter(|row| row["default"] == true).count();
    assert_eq!(active, 1, "{active} contexts are active: {doc}");
    assert_eq!(
        doc["future"],
        serde_json::json!([1, 2]),
        "an unknown field is gone"
    );
    assert_eq!(doc["lastUpdateCheckTime"], "unchanged");
    let left: Vec<String> = fs::read_dir(f.path.parent().unwrap())
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|name| name.contains(".tmp"))
        .collect();
    assert!(left.is_empty(), "{left:?}");
    names
}

/// Twelve commands add twelve contexts at the same moment. Each one reads
/// the config, adds its context, and writes the config: without the lock,
/// the last writer would keep only its own.
#[test]
fn contexts_added_at_the_same_time_are_all_kept() {
    const WRITERS: usize = 12;
    let url = coolify(|_| {});
    let f = Fixture::new("https://two.invalid");
    let commands: Vec<Vec<String>> = (0..WRITERS)
        .map(|n| {
            words(&format!(
                "context add --url {url} --token token-{n} --name added-{n}"
            ))
        })
        .collect();
    let outputs = at_once(&f, &commands);
    for (n, out) in outputs.iter().enumerate() {
        assert_eq!(out.status.code(), Some(0), "writer {n}: {}", said(out));
    }
    let names = whole(&f);
    assert_eq!(names.len(), 2 + WRITERS, "{names:?}");
    let doc = f.read();
    for n in 0..WRITERS {
        let row = context(&doc, &format!("added-{n}"));
        assert_eq!(row["token"], format!("token-{n}").as_str());
        assert_eq!(row["fqdn"], url.as_str());
    }
    // What was there before is as it was.
    assert_eq!(context(&doc, "first")["token"], "first-secret");
    assert_eq!(context(&doc, "second")["token"], "second-secret");
    assert_eq!(context(&doc, "second")["extra"]["enabled"], true);
    // The active context is one of the new ones: `context add` makes its
    // context the active one.
    let active = doc["instances"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["default"] == true)
        .unwrap();
    assert!(
        active["name"].as_str().unwrap().starts_with("added-"),
        "{doc}"
    );
}

/// Eight commands add a context with the same name at the same moment.
/// One of them makes it, with its own token; each of the others is told
/// that the name is taken, and changes nothing.
#[test]
fn one_name_added_many_times_is_there_once() {
    const WRITERS: usize = 8;
    let url = coolify(|_| {});
    let f = Fixture::new("https://two.invalid");
    let commands: Vec<Vec<String>> = (0..WRITERS)
        .map(|n| {
            words(&format!(
                "context add --url {url} --token token-{n} --name same"
            ))
        })
        .collect();
    let outputs = at_once(&f, &commands);
    let results = codes(&outputs);
    let winners: Vec<usize> = (0..WRITERS).filter(|n| results[*n] == 0).collect();
    assert_eq!(winners.len(), 1, "{results:?}");
    for (n, out) in outputs.iter().enumerate() {
        if results[n] != 0 {
            assert_eq!(results[n], 3, "writer {n}: {}", said(out));
            assert!(
                said(out).contains("You already have one called same."),
                "writer {n}: {}",
                said(out)
            );
            assert!(out.stdout.is_empty(), "writer {n} said that it worked");
        }
    }
    let names = whole(&f);
    assert_eq!(names, ["first", "second", "same"]);
    // The token is the one of the command that said that it worked.
    assert_eq!(
        context(&f.read(), "same")["token"],
        format!("token-{}", winners[0]).as_str()
    );
}

/// Four commands change different parts of the config at the same moment,
/// again and again: the address of a context (on its host, so it keeps its
/// token), its token, the token of another context, and the active context. Each change is there after
/// each round.
#[test]
fn changes_of_different_parts_are_all_kept() {
    let f = Fixture::new("https://two.invalid");
    for round in 0..6 {
        let active = if round % 2 == 0 { "second" } else { "first" };
        let commands = vec![
            words(&format!(
                "context update second --url https://two.invalid/round-{round}"
            )),
            words(&format!("context update second --token second-{round}")),
            words(&format!("context update first --token first-{round}")),
            words(&format!("context use {active}")),
        ];
        let outputs = at_once(&f, &commands);
        for (command, out) in commands.iter().zip(&outputs) {
            assert_eq!(
                out.status.code(),
                Some(0),
                "round {round}: {command:?}: {}",
                said(out)
            );
        }
        assert_eq!(whole(&f), ["first", "second"]);
        let doc = f.read();
        let second = context(&doc, "second");
        assert_eq!(
            second["fqdn"],
            format!("https://two.invalid/round-{round}").as_str()
        );
        assert_eq!(second["token"], format!("second-{round}").as_str());
        assert_eq!(second["extra"]["enabled"], true);
        assert_eq!(
            context(&doc, "first")["token"],
            format!("first-{round}").as_str()
        );
        assert_eq!(
            context(&doc, active)["default"],
            true,
            "round {round}: {doc}"
        );
    }
}

/// A context is deleted and renamed at the same moment, while others use
/// and change it. One of the delete and the rename works; each command
/// that came too late says that the context is not there, and the config
/// is in the state that the commands that worked describe.
#[test]
fn a_delete_and_a_rename_of_one_context() {
    for round in 0..8 {
        let f = Fixture::new("https://two.invalid");
        let commands = vec![
            words("context delete second --yes"),
            words("context update second --name third"),
            words("context use second"),
            words("context update second --token changed"),
            words("context use first"),
        ];
        let outputs = at_once(&f, &commands);
        let results = codes(&outputs);
        for (n, out) in outputs.iter().enumerate() {
            match results[n] {
                0 => {}
                3 => assert!(
                    said(out).contains("There's no context called second."),
                    "round {round}: {:?}: {}",
                    commands[n],
                    said(out)
                ),
                code => panic!(
                    "round {round}: {:?} ended with {code}: {}",
                    commands[n],
                    said(out)
                ),
            }
        }
        let (deleted, renamed) = (results[0] == 0, results[1] == 0);
        assert!(
            deleted != renamed,
            "round {round}: delete and rename: {results:?}"
        );
        assert_eq!(results[4], 0, "round {round}: `first` was always there");
        let names = whole(&f);
        if deleted {
            assert_eq!(names, ["first"], "round {round}");
        } else {
            assert_eq!(names, ["first", "third"], "round {round}");
            let doc = f.read();
            // The renamed context kept what belongs to it.
            assert_eq!(context(&doc, "third")["extra"]["enabled"], true);
            let token = context(&doc, "third")["token"].as_str().unwrap().to_owned();
            let expected = if results[3] == 0 {
                "changed"
            } else {
                "second-secret"
            };
            assert_eq!(token, expected, "round {round}: {results:?}");
        }
    }
}

/// The token check of `set-token` runs before the config is locked. When
/// another command changes the address of the context in that time, the
/// token is not saved: it would be sent to an address that it was not
/// checked for.
#[test]
fn a_token_is_not_saved_when_the_address_changed_during_its_check() {
    let config: Arc<Mutex<Option<PathBuf>>> = Arc::new(Mutex::new(None));
    let seen = Arc::clone(&config);
    // The "other command": it changes the address while Coolify answers
    // the last request of the check.
    let url = coolify(move |path| {
        if path != "/api/v1/teams/current" {
            return;
        }
        let path = seen.lock().unwrap().clone().expect("the test set the path");
        let mut doc: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        doc["instances"][1]["fqdn"] = "https://moved.invalid".into();
        fs::write(&path, doc.to_string()).unwrap();
    });
    let f = Fixture::new(&url);
    *config.lock().unwrap() = Some(f.path.clone());
    let out = f.run(&["context", "set-token", "second", "--token", "new-token"]);
    assert_eq!(out.status.code(), Some(3), "{}", said(&out));
    assert!(
        said(&out).contains("The address of second changed while the token was checked."),
        "{}",
        said(&out)
    );
    assert!(out.stdout.is_empty(), "it said that it worked");
    let doc = f.read();
    assert_eq!(context(&doc, "second")["token"], "second-secret");
    assert_eq!(context(&doc, "second")["fqdn"], "https://moved.invalid");
}

/// A lock that stays (a stopped `coolify`) must not make the next command
/// wait without end. The command gives up after about ten seconds, says
/// why, and changes nothing. Commands that only read don't wait at all.
#[test]
fn a_lock_that_stays_ends_the_command_with_a_reason() {
    let f = Fixture::new("https://two.invalid");
    let lock = File::options()
        .create(true)
        .truncate(false)
        .write(true)
        .open(f.path.with_extension("json.lock"))
        .unwrap();
    lock.lock().unwrap();

    let start = Instant::now();
    let out = f.run(&["context", "list", "--format", "json"]);
    assert_eq!(out.status.code(), Some(0), "{}", said(&out));
    assert!(
        start.elapsed() < Duration::from_secs(5),
        "a read waited for the lock"
    );

    let start = Instant::now();
    let out = f.run(&["context", "use", "second"]);
    let waited = start.elapsed();
    assert_eq!(out.status.code(), Some(3), "{}", said(&out));
    assert!(
        said(&out).contains("Another coolify command is changing the config."),
        "{}",
        said(&out)
    );
    assert!(
        (Duration::from_secs(8)..Duration::from_secs(30)).contains(&waited),
        "it waited {waited:?}"
    );
    assert_eq!(context(&f.read(), "first")["default"], true);
    assert_eq!(whole(&f), ["first", "second"]);

    // When the lock is free again, the same command works.
    lock.unlock().unwrap();
    let out = f.run(&["context", "use", "second"]);
    assert_eq!(out.status.code(), Some(0), "{}", said(&out));
    assert_eq!(context(&f.read(), "second")["default"], true);
}

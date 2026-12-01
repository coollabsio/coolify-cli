//! Races that always happen here, because a test server plays the other
//! person: between the two requests of a command, someone (in the web UI,
//! or with another CLI) changes or deletes the thing.
//!
//! Some commands read before they write: they look a variable, a tag, or an
//! app up by its name, then change it by its UUID. What they read can be
//! out of date when they write. Each such command must then fail with a
//! clear reason and the right exit code, must not try the change again by
//! itself, and must not undo what the other person did.
mod common;

use common::{Fixture, response, serve_requests};
use serde_json::{Value, json};
use std::{
    io::{BufRead, BufReader, Read, Write},
    net::TcpListener,
    process::Output,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    thread,
    time::Duration,
};

const VARIABLES: &str = r#"[
    {"uuid":"e1","key":"API_KEY","value":"old","is_preview":false},
    {"uuid":"e2","key":"API_KEY","value":"old","is_preview":true}]"#;

/// Runs a command against a server that answers each request by its line,
/// and returns what the command did and the requests in their order.
fn race(
    args: &[&str],
    stdin: &str,
    answers: Vec<(&'static str, Vec<u8>)>,
) -> (Output, Vec<(String, String)>) {
    let count = answers.len();
    let (url, server) = serve_requests(answers, count);
    let mut all = args.to_vec();
    all.extend(["--context", "second"]);
    let out = Fixture::new(&url).run_with_stdin(&all, &[], stdin);
    (out, server.join().unwrap())
}

fn gone(what: &str) -> Vec<u8> {
    response(
        "404 Not Found",
        json!({"message": format!("{what} not found.")})
            .to_string()
            .as_bytes(),
    )
}

fn stderr(out: &Output) -> String {
    String::from_utf8_lossy(&out.stderr).into_owned()
}

/// The variable is deleted in the UI after the CLI found it by its key.
#[test]
fn a_variable_goes_away_before_the_change() {
    for (args, change) in [
        (
            &["app", "env", "update", "a1", "API_KEY", "--value", "new"][..],
            "PATCH /api/v1/applications/a1/envs",
        ),
        (
            &["app", "env", "delete", "a1", "API_KEY", "--yes"],
            "DELETE /api/v1/applications/a1/envs/e1",
        ),
    ] {
        let (out, requests) = race(
            args,
            "",
            vec![
                (
                    "GET /api/v1/applications/a1/envs",
                    response("200 OK", VARIABLES.as_bytes()),
                ),
                (change, gone("Environment variable")),
            ],
        );
        assert_eq!(out.status.code(), Some(5), "{args:?}: {}", stderr(&out));
        assert!(
            stderr(&out).contains("Environment variable not found."),
            "{}",
            stderr(&out)
        );
        // One look and one try: no second try of the change.
        assert_eq!(requests.len(), 2, "{args:?}");
        assert!(out.stdout.is_empty(), "{args:?} said that it worked");
    }
}

/// Two clients added one key at the same moment, and Coolify kept both
/// (seen on a real Coolify). A command by key can't know which one is
/// meant: it says so with both UUIDs and changes nothing. A delete by UUID
/// repairs it.
#[test]
fn a_key_that_is_there_twice_is_never_guessed() {
    const TWICE: &str = r#"[
        {"uuid":"t1","key":"TOKEN_URL","value":"one","is_preview":false},
        {"uuid":"t2","key":"TOKEN_URL","value":"two","is_preview":false},
        {"uuid":"p1","key":"TOKEN_URL","value":"one","is_preview":true},
        {"uuid":"o1","key":"OTHER","value":"x","is_preview":false}]"#;
    let list = || {
        (
            "GET /api/v1/applications/a1/envs",
            response("200 OK", TWICE.as_bytes()),
        )
    };
    for args in [
        &["app", "env", "get", "a1", "TOKEN_URL"][..],
        &["app", "env", "update", "a1", "TOKEN_URL", "--value", "new"],
        &["app", "env", "delete", "a1", "TOKEN_URL", "--yes"],
        // Coolify changes a variable by its key, so a UUID doesn't help here.
        &["app", "env", "update", "a1", "t2", "--value", "new"],
    ] {
        let (out, requests) = race(args, "", vec![list()]);
        let said = stderr(&out);
        assert_eq!(out.status.code(), Some(1), "{args:?}: {said}");
        assert!(
            said.contains("TOKEN_URL is there 2 times"),
            "{args:?}: {said}"
        );
        assert!(said.contains("t1, t2"), "{args:?}: {said}");
        assert!(
            said.contains("env delete a1 <variable-uuid>"),
            "{args:?}: {said}"
        );
        assert_eq!(requests.len(), 1, "{args:?} sent a change");
        assert!(out.stdout.is_empty(), "{args:?} said that it worked");
    }
    // The preview variable and the other key are there once: no refusal.
    for args in [
        &["app", "env", "get", "a1", "TOKEN_URL", "--preview"][..],
        &["app", "env", "get", "a1", "OTHER"],
        &["app", "env", "get", "a1", "t2"],
    ] {
        let (out, _) = race(args, "", vec![list()]);
        assert_eq!(out.status.code(), Some(0), "{args:?}: {}", stderr(&out));
    }
    // The repair: a delete by UUID removes exactly that one.
    let (out, requests) = race(
        &["app", "env", "delete", "a1", "t2", "--yes"],
        "",
        vec![
            list(),
            (
                "DELETE /api/v1/applications/a1/envs/t2",
                response("200 OK", br#"{"message":"Environment variable deleted."}"#),
            ),
        ],
    );
    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    assert_eq!(requests[1].0, "DELETE /api/v1/applications/a1/envs/t2");
}

/// Someone adds the same key while a variable is created: the CLI says
/// that it is there now, and how to change it.
#[test]
fn a_variable_appears_before_the_create() {
    let conflict = response(
        "409 Conflict",
        br#"{"message":"Environment variable already exists. Use PATCH request to update it."}"#,
    );
    let (out, requests) = race(
        &[
            "app", "env", "create", "a1", "--key", "API_KEY", "--value", "new",
        ],
        "",
        vec![("POST /api/v1/applications/a1/envs", conflict)],
    );
    assert_eq!(out.status.code(), Some(1));
    assert!(
        stderr(&out).contains("coolify app env update a1 API_KEY"),
        "{}",
        stderr(&out)
    );
    assert_eq!(requests.len(), 1);
}

/// `env sync` reads the keys that exist, then sends the file. A variable
/// that someone adds in between is not in its request, so it stays; and
/// the request deletes nothing.
#[test]
fn sync_sends_only_the_keys_of_the_file() {
    let (out, requests) = race(
        &["app", "env", "sync", "a1", "--file", "-"],
        "API_KEY=new\nADDED=1\n",
        vec![
            (
                "GET /api/v1/applications/a1/envs",
                response("200 OK", VARIABLES.as_bytes()),
            ),
            (
                "PATCH /api/v1/applications/a1/envs/bulk",
                response("201 Created", b"[]"),
            ),
        ],
    );
    assert!(out.status.success(), "{}", stderr(&out));
    assert_eq!(requests.len(), 2);
    let body: Value = serde_json::from_str(&requests[1].1).unwrap();
    let keys: Vec<&str> = body["data"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|pair| pair["key"].as_str())
        .collect();
    assert_eq!(keys, ["API_KEY", "ADDED"]);
    assert_eq!(
        body.as_object().unwrap().len(),
        1,
        "the request has more than the pairs: {body}"
    );

    // The application is deleted in between: one clear error.
    let (out, requests) = race(
        &["app", "env", "sync", "a1", "--file", "-"],
        "API_KEY=new\n",
        vec![
            (
                "GET /api/v1/applications/a1/envs",
                response("200 OK", VARIABLES.as_bytes()),
            ),
            (
                "PATCH /api/v1/applications/a1/envs/bulk",
                gone("Application"),
            ),
        ],
    );
    assert_eq!(out.status.code(), Some(5), "{}", stderr(&out));
    assert_eq!(requests.len(), 2);
}

/// A tag is removed by its name: the CLI finds its UUID first. Someone
/// removes the tag in between.
#[test]
fn a_tag_goes_away_before_it_is_removed() {
    let (out, requests) = race(
        &["app", "tag", "remove", "a1", "production"],
        "",
        vec![
            (
                "GET /api/v1/applications/a1/tags",
                response("200 OK", br#"[{"uuid":"t1","name":"production"}]"#),
            ),
            ("DELETE /api/v1/applications/a1/tags/t1", gone("Tag")),
        ],
    );
    assert_eq!(out.status.code(), Some(5), "{}", stderr(&out));
    assert!(stderr(&out).contains("Tag not found."), "{}", stderr(&out));
    assert_eq!(requests.len(), 2);
}

/// `deploy name` finds the resource by its name first. Someone deletes
/// the resource in between: no deployment, and "not found".
#[test]
fn a_resource_goes_away_before_the_deployment() {
    let (out, requests) = race(
        &["deploy", "name", "shop"],
        "",
        vec![
            (
                "GET /api/v1/resources",
                response(
                    "200 OK",
                    br#"[{"uuid":"a1","name":"shop","type":"application"}]"#,
                ),
            ),
            ("POST /api/v1/deploy?uuid=a1", gone("Resource")),
        ],
    );
    assert_eq!(out.status.code(), Some(5), "{}", stderr(&out));
    assert_eq!(requests.len(), 2);
    assert_eq!(
        String::from_utf8_lossy(&out.stdout),
        "",
        "a deployment was reported"
    );
}

/// A GitLab app is named by its ID: the CLI looks it up, then changes it.
#[test]
fn a_git_app_goes_away_before_the_change() {
    for (args, change) in [
        (
            &["gitlab", "update", "5", "--name", "new"][..],
            "PATCH /api/v1/gitlab-apps/5",
        ),
        (
            &["gitlab", "delete", "5", "--yes"],
            "DELETE /api/v1/gitlab-apps/5",
        ),
    ] {
        let (out, requests) = race(
            args,
            "",
            vec![
                (
                    "GET /api/v1/gitlab-apps",
                    response("200 OK", br#"[{"id":5,"uuid":"g5","name":"acme"}]"#),
                ),
                (change, gone("GitLab app")),
            ],
        );
        assert_eq!(out.status.code(), Some(5), "{args:?}: {}", stderr(&out));
        assert_eq!(requests.len(), 2, "{args:?}");
    }
}

/// Someone changes the same thing at the same moment, and Coolify answers
/// with a conflict: the CLI shows the reason and stops.
#[test]
fn a_conflict_is_shown_and_not_tried_again() {
    let conflict = || {
        response(
            "409 Conflict",
            br#"{"message":"The resource was changed by someone else."}"#,
        )
    };
    for (args, line) in [
        (
            &["project", "update", "p1", "--description", "x"][..],
            "PATCH /api/v1/projects/p1",
        ),
        (
            &["app", "update", "a1", "--description", "x"],
            "PATCH /api/v1/applications/a1",
        ),
        (
            &["server", "update", "s1", "--description", "x"],
            "PATCH /api/v1/servers/s1",
        ),
        (
            &["database", "delete", "d1", "--yes"],
            "DELETE /api/v1/databases/d1",
        ),
    ] {
        let (out, requests) = race(args, "", vec![(line, conflict())]);
        assert_eq!(out.status.code(), Some(1), "{args:?}");
        assert!(
            stderr(&out).contains("The resource was changed by someone else."),
            "{}",
            stderr(&out)
        );
        assert_eq!(requests.len(), 1, "{args:?}");
    }
}

/// A change is sent once. When the connection breaks before the answer,
/// the CLI can't know if Coolify did the work, so it must not send the
/// change again by itself: that could create a thing twice or deploy twice.
#[test]
fn a_change_is_never_sent_twice() {
    for args in [
        &["project", "create", "--name", "shop"][..],
        &["deploy", "uuid", "a1"],
        &["app", "env", "create", "a1", "--key", "K", "--value", "v"],
        &["project", "delete", "p1", "--yes"],
        &["app", "restart", "a1"],
        &["database", "backup", "trigger", "d1", "b1"],
    ] {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let seen = Arc::new(AtomicUsize::new(0));
        let count = Arc::clone(&seen);
        thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                // Read the whole request, then close without an answer.
                let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
                let mut reader = BufReader::new(&stream);
                let mut length = 0;
                loop {
                    let mut line = String::new();
                    if reader.read_line(&mut line).unwrap_or(0) == 0 || line.trim_end().is_empty() {
                        break;
                    }
                    if let Some((name, value)) = line.split_once(':')
                        && name.eq_ignore_ascii_case("content-length")
                    {
                        length = value.trim().parse().unwrap_or(0);
                    }
                }
                let mut body = vec![0; length];
                let _ = reader.read_exact(&mut body);
                count.fetch_add(1, Ordering::SeqCst);
                let _ = (&stream).flush();
            }
        });
        let mut all = args.to_vec();
        all.extend(["--context", "second"]);
        let out = Fixture::new(&url).run(&all);
        assert!(
            matches!(out.status.code(), Some(1 | 6)),
            "{args:?}: {}",
            stderr(&out)
        );
        thread::sleep(Duration::from_millis(200));
        assert_eq!(
            seen.load(Ordering::SeqCst),
            1,
            "{args:?} was sent more than once"
        );
    }
}

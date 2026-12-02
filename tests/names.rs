//! A name in place of a UUID: the CLI finds the UUID in the list of that
//! kind of resource.

mod common;

use common::{Fixture, response, serve_requests};
use std::process::Output;

fn run(url: &str, args: &[&str]) -> (Output, String) {
    let mut args = args.to_vec();
    args.extend(["--context", "second"]);
    let out = Fixture::new(url).run(&args);
    let said = String::from_utf8_lossy(&out.stderr).into_owned();
    (out, said)
}

const APPS: &[u8] = br#"[
    {"uuid":"a1","name":"shop","environment_id":1},
    {"uuid":"a2","name":"shop","environment_id":2},
    {"uuid":"a3","name":"My Blog","environment_id":1},
    {"uuid":"a4","name":"api","environment_id":1}]"#;

#[test]
fn a_name_that_coolify_does_not_have_as_a_uuid_is_looked_up() {
    let missing = response("404 Not Found", br#"{"message":"Application not found."}"#);
    let (url, server) = serve_requests(
        vec![
            ("DELETE /api/v1/applications/api", missing),
            ("GET /api/v1/applications", response("200 OK", APPS)),
            ("DELETE /api/v1/applications/a4", response("200 OK", b"{}")),
        ],
        3,
    );
    let (out, said) = run(&url, &["app", "delete", "api", "--yes"]);
    let requests = server.join().unwrap();
    assert_eq!(out.status.code(), Some(0), "{said}");
    let lines: Vec<&str> = requests.iter().map(|(line, _)| line.as_str()).collect();
    assert_eq!(
        lines,
        [
            "DELETE /api/v1/applications/api",
            "GET /api/v1/applications",
            "DELETE /api/v1/applications/a4",
        ]
    );
}

#[test]
fn a_name_that_cant_be_a_uuid_is_looked_up_first() {
    let (url, server) = serve_requests(
        vec![
            ("GET /api/v1/applications", response("200 OK", APPS)),
            (
                "GET /api/v1/applications/a3",
                response("200 OK", br#"{"uuid":"a3","name":"My Blog"}"#),
            ),
        ],
        2,
    );
    let (out, said) = run(&url, &["app", "get", "My Blog", "--format", "json"]);
    server.join().unwrap();
    assert_eq!(out.status.code(), Some(0), "{said}");
    assert!(String::from_utf8_lossy(&out.stdout).contains("\"a3\""));
}

#[test]
fn a_name_of_two_resources_lists_them_and_stops() {
    let missing = response("404 Not Found", br#"{"message":"Application not found."}"#);
    let (url, server) = serve_requests(
        vec![
            ("GET /api/v1/applications/shop", missing),
            ("GET /api/v1/applications", response("200 OK", APPS)),
            (
                "GET /api/v1/projects",
                response("200 OK", br#"[{"uuid":"p1","name":"Web"}]"#),
            ),
            (
                "GET /api/v1/projects/p1/environments",
                response(
                    "200 OK",
                    br#"[{"id":1,"name":"production"},{"id":2,"name":"staging"}]"#,
                ),
            ),
        ],
        4,
    );
    let (out, said) = run(&url, &["app", "get", "shop"]);
    server.join().unwrap();
    assert_eq!(out.status.code(), Some(3), "{said}");
    assert!(
        said.contains(
            "More than one app is called shop: a1 (Web / production), a2 (Web / staging)."
        ),
        "{said}"
    );
    assert!(said.contains("Give the UUID instead."), "{said}");
}

#[test]
fn an_unknown_name_says_where_the_names_are() {
    let missing = response("404 Not Found", br#"{"message":"Server not found."}"#);
    let (url, server) = serve_requests(
        vec![
            ("GET /api/v1/servers/nope", missing),
            (
                "GET /api/v1/servers",
                response("200 OK", br#"[{"uuid":"s1","name":"web"}]"#),
            ),
        ],
        2,
    );
    let (out, said) = run(&url, &["server", "get", "nope"]);
    server.join().unwrap();
    assert_eq!(out.status.code(), Some(5), "{said}");
    assert!(
        said.contains("no server with the UUID or name nope."),
        "{said}"
    );
    assert!(said.contains("coolify server list"), "{said}");
}

#[test]
fn a_found_uuid_that_isnt_one_never_goes_into_a_path() {
    // `../x` is a name that Coolify allows. The list answer is checked: a
    // "UUID" with a path in it makes the answer unreadable.
    let (url, server) = serve_requests(
        vec![(
            "GET /api/v1/servers",
            response("200 OK", br#"[{"uuid":"../../teams","name":"../x"}]"#),
        )],
        1,
    );
    let (out, said) = run(&url, &["server", "get", "../x"]);
    let requests = server.join().unwrap();
    assert_eq!(requests.len(), 1);
    assert_eq!(out.status.code(), Some(1), "{said}");
    assert!(said.contains("can't read"), "{said}");
}

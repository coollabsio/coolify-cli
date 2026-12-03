mod common;

use common::{Fixture, response, serve_body};
use serde_json::{Value, json};
use std::process::Output;

const PLACE: [&str; 6] = [
    "--server-uuid",
    "s1",
    "--project-uuid",
    "p1",
    "--environment-name",
    "production",
];

fn create(kind: &str, extra: &[&str], stdin: &str) -> (Output, String, Value) {
    let (url, server) = serve_body(response("201 Created", br#"{"uuid":"a9"}"#));
    let f = Fixture::new(&url);
    let mut args = vec!["app", "create", kind];
    args.extend(PLACE);
    args.extend(extra);
    args.extend(["--context", "second"]);
    let out = f.run_with_stdin(&args, &[], stdin);
    let (head, sent) = server.join().unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(
        String::from_utf8(out.stdout.clone()).unwrap(),
        "Created the application.\na9\n"
    );
    (out, head[0].clone(), serde_json::from_str(&sent).unwrap())
}

const GIT: [&str; 6] = [
    "--git-repository",
    "coollabsio/shop",
    "--git-branch",
    "main",
    "--build-pack",
    "nixpacks",
];

#[test]
fn public_sends_place_git_and_options() {
    let mut extra = GIT.to_vec();
    extra.extend([
        "--ports-exposes",
        "3000",
        "--instant-deploy",
        "--tag",
        "web",
        "--tags",
        "shop,eu",
        "--compose-domain",
        "web=https://shop.example.com",
        "--build-command",
        "npm run build",
        "--is-gzip-enabled=false",
        "--set",
        "limits_memory=512m",
    ]);
    let (_, line, body) = create("public", &extra, "");
    assert_eq!(line, "POST /api/v1/applications/public HTTP/1.1");
    assert_eq!(
        body,
        json!({
            "server_uuid": "s1", "project_uuid": "p1", "environment_name": "production",
            "instant_deploy": true, "tags": ["web", "shop", "eu"],
            "git_repository": "coollabsio/shop", "git_branch": "main", "build_pack": "nixpacks",
            "ports_exposes": "3000", "build_command": "npm run build", "is_gzip_enabled": false,
            "limits_memory": "512m",
            "docker_compose_domains": [{"name": "web", "domain": "https://shop.example.com"}]
        })
    );
}

/// The Dockerfile path and the kept repository of a Git application
/// (coollabsio/coolify-cli#97 and #108).
#[test]
fn git_sends_dockerfile_location_and_preserve_repository() {
    let mut extra = GIT.to_vec();
    extra.extend([
        "--dockerfile-location",
        "/api/Dockerfile",
        "--is-preserve-repository-enabled",
    ]);
    let (_, _, body) = create("public", &extra, "");
    assert_eq!(body["dockerfile_location"], "/api/Dockerfile");
    assert_eq!(body["is_preserve_repository_enabled"], true);
}

#[test]
fn private_sources_use_their_endpoints() {
    for (kind, path, flag, key) in [
        (
            "github",
            "private-github-app",
            "--github-app-uuid",
            "github_app_uuid",
        ),
        (
            "gitea",
            "private-gitea-app",
            "--gitea-app-uuid",
            "gitea_app_uuid",
        ),
        (
            "deploy-key",
            "private-deploy-key",
            "--private-key-uuid",
            "private_key_uuid",
        ),
    ] {
        let mut extra = GIT.to_vec();
        extra.extend([flag, "x1"]);
        let (_, line, body) = create(kind, &extra, "");
        assert_eq!(line, format!("POST /api/v1/applications/{path} HTTP/1.1"));
        assert_eq!(body[key], "x1", "{kind}");
    }
}

#[test]
fn dockerfile_and_image() {
    let dockerfile = "FROM nginx:alpine\n";
    let (_, line, body) = create("dockerfile", &["--dockerfile", "-"], dockerfile);
    assert_eq!(line, "POST /api/v1/applications/dockerfile HTTP/1.1");
    assert_eq!(body["dockerfile"], "RlJPTSBuZ2lueDphbHBpbmUK");

    // Coolify sets port 80 over the given ports of a Dockerfile app, so
    // they are sent again after the create.
    let (url, server) = common::serve_requests(
        vec![
            (
                "POST /api/v1/applications/dockerfile",
                response("201 Created", br#"{"uuid":"a9"}"#),
            ),
            ("PATCH /api/v1/applications/a9", response("200 OK", b"{}")),
        ],
        2,
    );
    let mut args = vec!["app", "create", "dockerfile"];
    args.extend(PLACE);
    args.extend([
        "--dockerfile",
        "FROM node",
        "--ports-exposes",
        "3000",
        "--context",
        "second",
    ]);
    let out = Fixture::new(&url).run(&args);
    let requests = server.join().unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(
        serde_json::from_str::<Value>(&requests[1].1).unwrap(),
        json!({"ports_exposes": "3000"})
    );

    // The raw compose setting is for Docker Compose apps only.
    let mut args = vec!["app", "create", "dockerimage"];
    args.extend(PLACE);
    args.extend([
        "--docker-registry-image-name",
        "nginx",
        "--is-raw-compose-deployment-enabled",
        "--context",
        "second",
    ]);
    assert_eq!(
        Fixture::new("http://127.0.0.1:1").run(&args).status.code(),
        Some(2)
    );

    let (_, line, body) = create(
        "dockerimage",
        &[
            "--docker-registry-image-name",
            "ghcr.io/me/shop",
            "--docker-registry-image-tag",
            "v2",
        ],
        "",
    );
    assert_eq!(line, "POST /api/v1/applications/dockerimage HTTP/1.1");
    assert_eq!(body["docker_registry_image_name"], "ghcr.io/me/shop");
    assert_eq!(body["docker_registry_image_tag"], "v2");
}

#[test]
fn wrong_arguments_fail_before_the_network() {
    let f = Fixture::new("http://127.0.0.1:1");
    let mut no_environment = vec![
        "app",
        "create",
        "public",
        "--server-uuid",
        "s1",
        "--project-uuid",
        "p1",
    ];
    no_environment.extend(GIT);
    let mut bad_pack = vec!["app", "create", "public"];
    bad_pack.extend(PLACE);
    bad_pack.extend([
        "--git-repository",
        "r",
        "--git-branch",
        "b",
        "--build-pack",
        "maven",
    ]);
    let mut compose_on_image = vec!["app", "create", "dockerimage"];
    compose_on_image.extend(PLACE);
    compose_on_image.extend([
        "--docker-registry-image-name",
        "x",
        "--compose-domain",
        "web=https://a",
    ]);
    for args in [no_environment, bad_pack, compose_on_image] {
        let mut args = args;
        args.extend(["--context", "second"]);
        assert_eq!(f.run(&args).status.code(), Some(2), "{args:?}");
    }
}

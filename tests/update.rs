//! `update`: installs a release from a mirror (`COOLIFY_DOWNLOAD_URL`) into
//! a copy of the binary, only after the checksum and the version match.
#![cfg(unix)]
mod common;

use common::{response, serve_routes};
use serde_json::Value;
use std::{
    fs,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    process::{Command, Output},
};
use tempfile::{TempDir, tempdir};

fn archive_name(version: &str) -> String {
    let os = if cfg!(target_os = "macos") {
        "darwin"
    } else {
        "linux"
    };
    let arch = if cfg!(target_arch = "aarch64") {
        "arm64"
    } else {
        "amd64"
    };
    format!("coolify_{version}_{os}_{arch}.tar.gz")
}

fn sha256(bytes: &[u8]) -> String {
    use std::fmt::Write;
    ring::digest::digest(&ring::digest::SHA256, bytes)
        .as_ref()
        .iter()
        .fold(String::new(), |mut hex, b| {
            let _ = write!(hex, "{b:02x}");
            hex
        })
}

/// A copy of the CLI in a temporary folder, and a release archive whose
/// `coolify` is a script that prints `prints`.
fn setup(prints: &str) -> (TempDir, PathBuf, Vec<u8>) {
    let dir = tempdir().unwrap();
    let bin = dir.path().join("bin");
    let stage = dir.path().join("stage");
    fs::create_dir_all(&bin).unwrap();
    fs::create_dir_all(&stage).unwrap();
    let exe = bin.join("coolify");
    fs::copy(env!("CARGO_BIN_EXE_coolify"), &exe).unwrap();
    let script = stage.join("coolify");
    fs::write(&script, format!("#!/bin/sh\necho {prints}\n")).unwrap();
    fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).unwrap();
    let archive = dir.path().join("release.tar.gz");
    let status = Command::new("tar")
        .arg("-czf")
        .arg(&archive)
        .arg("-C")
        .arg(&stage)
        .arg("coolify")
        .status()
        .unwrap();
    assert!(status.success());
    let bytes = fs::read(archive).unwrap();
    (dir, exe, bytes)
}

fn update(dir: &Path, exe: &Path, url: &str, args: &[&str]) -> Output {
    Command::new(exe)
        .args(args)
        .env("HOME", dir.join("home"))
        .env("COOLIFY_DOWNLOAD_URL", url)
        .output()
        .unwrap()
}

/// Serves the archive and a checksums.txt with `hash` for it.
fn mirror(bytes: &[u8], hash: &str) -> (String, std::thread::JoinHandle<Vec<Vec<String>>>) {
    let name = archive_name("9.9.9");
    let sums = format!("0000  other.zip\n{hash}  {name}\n");
    let archive: &'static str = Box::leak(format!("/{name}").into_boxed_str());
    serve_routes(
        vec![
            (archive, response("200 OK", bytes)),
            ("/checksums.txt", response("200 OK", sums.as_bytes())),
        ],
        2,
    )
}

#[test]
fn installs_a_checked_release() {
    let (dir, exe, bytes) = setup("9.9.9");
    let hash = sha256(&bytes);
    let (url, server) = mirror(&bytes, &hash);
    let out = update(
        dir.path(),
        &exe,
        &url,
        &["update", "9.9.9", "--format", "json"],
    );
    server.join().unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let value: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(value["version"], "9.9.9");
    assert_eq!(value["updated"], true);
    assert_eq!(fs::read_to_string(&exe).unwrap(), "#!/bin/sh\necho 9.9.9\n");
    assert_eq!(
        fs::metadata(&exe).unwrap().permissions().mode() & 0o777,
        0o755
    );
    // No staged file is left next to the binary.
    let names: Vec<_> = fs::read_dir(exe.parent().unwrap())
        .unwrap()
        .map(|e| e.unwrap().file_name())
        .collect();
    assert_eq!(names, ["coolify"]);
}

#[test]
fn a_wrong_checksum_changes_nothing() {
    let (dir, exe, bytes) = setup("9.9.9");
    let before = sha256(&fs::read(&exe).unwrap());
    let (url, server) = mirror(&bytes, &sha256(b"something else"));
    let out = update(dir.path(), &exe, &url, &["update", "9.9.9"]);
    server.join().unwrap();
    assert_eq!(out.status.code(), Some(1));
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("doesn't match its checksum. Nothing changed."),
        "{stderr}"
    );
    assert_eq!(sha256(&fs::read(&exe).unwrap()), before);
}

#[test]
fn a_wrong_version_in_the_archive_changes_nothing() {
    let (dir, exe, bytes) = setup("9.9.8");
    let before = sha256(&fs::read(&exe).unwrap());
    let hash = sha256(&bytes);
    let (url, server) = mirror(&bytes, &hash);
    let out = update(dir.path(), &exe, &url, &["update", "9.9.9"]);
    server.join().unwrap();
    assert_eq!(out.status.code(), Some(1));
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("The archive has version 9.9.8, not 9.9.9."),
        "{stderr}"
    );
    assert_eq!(sha256(&fs::read(&exe).unwrap()), before);
}

#[test]
fn a_mirror_needs_a_version() {
    let (dir, exe, _) = setup("9.9.9");
    let out = update(dir.path(), &exe, "http://127.0.0.1:1", &["update"]);
    assert_eq!(out.status.code(), Some(2));
    let out = update(dir.path(), &exe, "http://127.0.0.1:1", &["update", "nine"]);
    assert_eq!(out.status.code(), Some(3));
    assert!(String::from_utf8_lossy(&out.stderr).contains("nine is not a version."));
}

/// A mirror must be HTTPS (plain HTTP only on this machine) and carry no
/// credentials, which would show in messages.
#[test]
fn unsafe_mirrors_are_refused() {
    let (dir, exe, _) = setup("9.9.9");
    for url in [
        "http://203.0.113.7/x",
        "https://user:pw@mirror.example/x",
        "ftp://mirror.example",
    ] {
        let out = update(dir.path(), &exe, url, &["update", "9.9.9"]);
        assert_eq!(out.status.code(), Some(3), "{url}");
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(
            stderr.contains("isn't a usable mirror address"),
            "{url}: {stderr}"
        );
        assert!(!stderr.contains("pw@"), "{stderr}");
    }
}

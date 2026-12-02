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
    process::{Command, Output, Stdio},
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

/// Runs the copy of the CLI with a PATH that has the system tools (tar)
/// and, first, the `tools` folder of the test: no cosign unless the test
/// puts one there, whatever is installed on this machine.
fn update(dir: &Path, exe: &Path, url: &str, args: &[&str]) -> Output {
    let tools = dir.join("tools");
    fs::create_dir_all(&tools).unwrap();
    Command::new(exe)
        .args(args)
        .env("HOME", dir.join("home"))
        .env("COOLIFY_DOWNLOAD_URL", url)
        .env("PATH", format!("{}:/usr/bin:/bin", tools.display()))
        .output()
        .unwrap()
}

/// Puts a fake `cosign` in the test's PATH. It answers `version`, records
/// the arguments of `verify-blob`, and ends that with `verdict`.
fn fake_cosign(dir: &Path, verdict: i32) {
    let tools = dir.join("tools");
    fs::create_dir_all(&tools).unwrap();
    let script = format!(
        "#!/bin/sh\n[ \"$1\" = version ] && exit 0\necho \"$@\" >> '{}'\nexit {verdict}\n",
        dir.join("cosign.log").display()
    );
    let path = tools.join("cosign");
    fs::write(&path, script).unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
}

/// Like `mirror`, with a signature bundle for checksums.txt.
fn signed_mirror(bytes: &[u8], hash: &str) -> (String, std::thread::JoinHandle<Vec<Vec<String>>>) {
    let name = archive_name("9.9.9");
    let sums = format!("{hash}  {name}\n");
    let archive: &'static str = Box::leak(format!("/{name}").into_boxed_str());
    serve_routes(
        vec![
            (archive, response("200 OK", bytes)),
            ("/checksums.txt", response("200 OK", sums.as_bytes())),
            ("/checksums.txt.sigstore.json", response("200 OK", b"{}")),
        ],
        3,
    )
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

/// Two updates at the same moment: two terminals, or a script next to a
/// person. Each one stages its own copy and renames it into place, so the
/// binary is never half-written: both end without an error, the new binary
/// is whole, and no staged file is left.
#[test]
fn two_updates_at_the_same_time_leave_one_whole_binary() {
    let (dir, exe, bytes) = setup("9.9.9");
    let name = archive_name("9.9.9");
    let sums = format!("{}  {name}\n", sha256(&bytes));
    let archive: &'static str = Box::leak(format!("/{name}").into_boxed_str());
    let (url, server) = serve_routes(
        vec![
            (archive, response("200 OK", &bytes)),
            ("/checksums.txt", response("200 OK", sums.as_bytes())),
        ],
        4,
    );
    let tools = dir.path().join("tools");
    fs::create_dir_all(&tools).unwrap();
    // Both run before either one replaces the binary.
    let start = || {
        Command::new(&exe)
            .args(["update", "9.9.9", "--format", "json"])
            .env("HOME", dir.path().join("home"))
            .env("COOLIFY_DOWNLOAD_URL", &url)
            .env("PATH", format!("{}:/usr/bin:/bin", tools.display()))
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap()
    };
    let children = [start(), start()];
    for child in children {
        let out = child.wait_with_output().unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        let value: Value = serde_json::from_slice(&out.stdout).unwrap();
        assert_eq!(value["version"], "9.9.9");
        assert_eq!(value["updated"], true);
    }
    server.join().unwrap();
    assert_eq!(fs::read_to_string(&exe).unwrap(), "#!/bin/sh\necho 9.9.9\n");
    assert_eq!(
        fs::metadata(&exe).unwrap().permissions().mode() & 0o777,
        0o755
    );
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

/// With cosign installed, the signature of checksums.txt is checked for
/// the release workflow of this repository at the tag of the version.
#[test]
fn a_valid_signature_is_reported() {
    let (dir, exe, bytes) = setup("9.9.9");
    fake_cosign(dir.path(), 0);
    let hash = sha256(&bytes);
    let (url, server) = signed_mirror(&bytes, &hash);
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
    assert_eq!(value["signature"], "verified");
    let log = fs::read_to_string(dir.path().join("cosign.log")).unwrap();
    assert!(
        log.contains("verify-blob --bundle checksums.txt.sigstore.json"),
        "{log}"
    );
    assert!(
        log.contains("--certificate-identity https://github.com/ShadowsWorkshop/coolify-cli-v2/.github/workflows/release.yml@refs/tags/v9.9.9"),
        "{log}"
    );
    assert!(
        log.contains(
            "--certificate-oidc-issuer https://token.actions.githubusercontent.com checksums.txt"
        ),
        "{log}"
    );
}

#[test]
fn a_bad_signature_changes_nothing() {
    let (dir, exe, bytes) = setup("9.9.9");
    fake_cosign(dir.path(), 1);
    let before = sha256(&fs::read(&exe).unwrap());
    let hash = sha256(&bytes);
    let (url, server) = signed_mirror(&bytes, &hash);
    let out = update(dir.path(), &exe, &url, &["update", "9.9.9"]);
    server.join().unwrap();
    assert_eq!(out.status.code(), Some(1));
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("The release signature isn't valid. Nothing changed."),
        "{stderr}"
    );
    assert_eq!(sha256(&fs::read(&exe).unwrap()), before);
    // Both forms were tried, cosign 3 and the flag of cosign 2, for the
    // repository and for the one before it moved.
    let log = fs::read_to_string(dir.path().join("cosign.log")).unwrap();
    let lines: Vec<&str> = log.lines().collect();
    assert_eq!(lines.len(), 4, "{log}");
    assert!(lines[1].contains("--new-bundle-format"), "{log}");
    assert!(
        lines[2].contains("/ShadowArcanist/coolify-cli-v2/"),
        "{log}"
    );
}

/// The releases up to 0.1.0-alpha.4 were signed before the repository
/// moved: a signature of the old repository is valid too.
#[test]
fn a_signature_from_before_the_move_is_valid() {
    let (dir, exe, bytes) = setup("9.9.9");
    let tools = dir.path().join("tools");
    fs::create_dir_all(&tools).unwrap();
    let script = "#!/bin/sh\n[ \"$1\" = version ] && exit 0\ncase \"$*\" in *github.com/ShadowArcanist/coolify-cli-v2/*) exit 0;; esac\nexit 1\n";
    let cosign = tools.join("cosign");
    fs::write(&cosign, script).unwrap();
    fs::set_permissions(&cosign, fs::Permissions::from_mode(0o755)).unwrap();
    let hash = sha256(&bytes);
    let (url, server) = signed_mirror(&bytes, &hash);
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
    assert_eq!(value["signature"], "verified");
}

/// Without cosign the SHA-256 alone decides, unless the signature is
/// required.
#[test]
fn a_required_signature_needs_cosign() {
    let (dir, exe, bytes) = setup("9.9.9");
    let before = sha256(&fs::read(&exe).unwrap());
    let hash = sha256(&bytes);
    let (url, server) = signed_mirror(&bytes, &hash);
    let out = update(
        dir.path(),
        &exe,
        &url,
        &["update", "9.9.9", "--require-signature"],
    );
    server.join().unwrap();
    assert_eq!(out.status.code(), Some(3));
    assert!(String::from_utf8_lossy(&out.stderr).contains("can't be checked without cosign"));
    assert_eq!(sha256(&fs::read(&exe).unwrap()), before);
}

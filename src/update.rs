//! `coolify update`: replaces the running binary with a release from GitHub,
//! after it checks the archive against the release's `checksums.txt`.

use crate::{
    error::{Error, Kind, Result},
    resource,
    ui::Ui,
};
use clap::Args;
use serde_json::{Value, json};
use std::{
    cmp::Ordering,
    fmt::Write as _,
    fs,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::Duration,
};
use ureq::Agent;

const REPO: &str = "ShadowsWorkshop/coolify-cli-v2";
/// The repository before it moved. Its release workflow signed the
/// releases up to 0.1.0-alpha.4, so a signature from it is valid too.
const OLD_REPO: &str = "ShadowArcanist/coolify-cli-v2";
const CURRENT: &str = env!("CARGO_PKG_VERSION");
/// Release archives are a few MB; this bounds a broken or hostile answer.
const ARCHIVE_LIMIT: u64 = 100 * 1024 * 1024;
const TEXT_LIMIT: u64 = 1024 * 1024;

#[derive(Args)]
pub struct Update {
    /// The version to install, for example 2.0.0. It can be older than the
    /// running one. Default: the latest stable release, or the newest
    /// pre-release if there is no stable release yet. A build for a coming
    /// Coolify version (2.1.0-v5.20261202.1) updates to the newest build for
    /// that Coolify version.
    #[arg(value_name = "VERSION")]
    target: Option<String>,
    /// Only say if a newer release is available. Change nothing.
    #[arg(long, conflicts_with = "target")]
    check: bool,
    /// Stop when the release signature can't be checked. Without it, the
    /// signature is checked when cosign is installed, and the SHA-256
    /// always.
    #[arg(long)]
    require_signature: bool,
}

pub fn run(args: Update, ui: Ui) -> Result<()> {
    // COOLIFY_DOWNLOAD_URL is a mirror with the release files, as for the
    // install scripts.
    let mirror = std::env::var("COOLIFY_DOWNLOAD_URL")
        .ok()
        .filter(|url| !url.is_empty());
    if let Some(url) = &mirror {
        // No credentials in the address (they would show in messages), and
        // plain HTTP only for this machine: anyone on the network path could
        // swap both the archive and its checksums.
        if crate::config::check_url(url).is_err() || crate::api::unencrypted(url) {
            return Err(Error::config("COOLIFY_DOWNLOAD_URL isn't a usable mirror address.")
                .hint("Use an https:// address without a user name, query, or fragment. Plain http:// works only for localhost."));
        }
    }
    let agent = agent(mirror.as_deref());
    let pinned = args.target.is_some();
    let target = match args.target {
        Some(target) => {
            let target = target.trim_start_matches('v').to_owned();
            if parse(&target).is_none() {
                return Err(Error::config(format!("{target} is not a version."))
                    .hint("Use a version such as 0.2.0 or 0.2.0-beta.1."));
            }
            target
        }
        // `--check` asks GitHub; only a download from a mirror needs a version.
        None if mirror.is_some() && !args.check => crate::conflict(
            "update",
            "COOLIFY_DOWNLOAD_URL needs a version: `coolify update VERSION`",
        ),
        None => {
            let agent = agent.clone();
            ui.check("Looking for the latest release…", move || latest(&agent))?
        }
    };
    let newer = compare(&target, CURRENT) == Some(Ordering::Greater);
    if args.check {
        let message = if newer {
            format!("Coolify CLI {target} is available. You have {CURRENT}. Run `coolify update`.")
        } else {
            format!("You have the latest version, {CURRENT}.")
        };
        let value = json!({ "current": CURRENT, "latest": target, "update_available": newer });
        resource::report(ui, &value, &message);
        return Ok(());
    }
    if target == CURRENT || (!pinned && !newer) {
        let value = json!({ "version": CURRENT, "updated": false });
        resource::report(ui, &value, &format!("You already have {CURRENT}."));
        return Ok(());
    }

    let exe = std::env::current_exe()
        .and_then(fs::canonicalize)
        .map_err(|e| Error::config("Couldn't find the coolify binary.").cause(e.to_string()))?;
    let base = mirror.map_or_else(
        || format!("https://github.com/{REPO}/releases/download/v{target}"),
        |url| url.trim_end_matches('/').to_owned(),
    );
    let archive = archive_name(&target);
    let message = format!("Downloading Coolify CLI {target}…");
    let (agent, url) = (agent.clone(), base.clone());
    let name = archive.clone();
    let require = args.require_signature;
    let (bytes, sums, bundle) = ui.check(&message, move || {
        let bytes = download(&agent, &format!("{url}/{name}"), ARCHIVE_LIMIT)?;
        let sums = download(&agent, &format!("{url}/checksums.txt"), TEXT_LIMIT)?;
        // The signature is needed only when it will be checked.
        let bundle = if require || cosign_installed() {
            match download(&agent, &format!("{url}/{SIGNATURE}"), TEXT_LIMIT) {
                Ok(bundle) => Some(bundle),
                Err(e) if e.kind() == Kind::NotFound => None,
                Err(e) => return Err(e),
            }
        } else {
            None
        };
        Ok((bytes, sums, bundle))
    })?;
    let dir = tempfile::tempdir()
        .map_err(|e| Error::config("Couldn't create a temporary folder.").cause(e.to_string()))?;
    // First who made checksums.txt, then what it says about the archive.
    let signed = check_signature(dir.path(), &target, &sums, bundle.as_deref(), require)?;
    verify(&archive, &bytes, &String::from_utf8_lossy(&sums))?;
    let binary = unpack(dir.path(), &archive, &bytes)?;
    check_binary(&binary, &target)?;
    replace(&binary, &exe)?;
    let signature = if signed { "verified" } else { "not checked" };
    let value = json!({ "version": target, "previous": CURRENT, "path": exe.display().to_string(),
        "updated": true, "signature": signature });
    let message = format!("Updated Coolify CLI from {CURRENT} to {target}.");
    resource::report(ui, &value, &message);
    if !ui.json() {
        ui.note(if signed {
            "The release signature is valid."
        } else {
            "The SHA-256 matched. Install cosign to check the release signature too."
        });
    }
    Ok(())
}

/// The Sigstore bundle of `checksums.txt`, which the release workflow makes
/// with cosign and GitHub's identity token (no key to keep or to steal).
const SIGNATURE: &str = "checksums.txt.sigstore.json";

fn cosign_installed() -> bool {
    Command::new("cosign")
        .arg("version")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|status| status.success())
}

/// Checks with cosign that the release workflow of this repository (or of
/// `OLD_REPO`), at the tag of `version`, signed `checksums.txt`. Returns false when it
/// could not check (no cosign, or a release without a signature), which is
/// an error with `require`.
fn check_signature(
    dir: &Path,
    version: &str,
    sums: &[u8],
    bundle: Option<&[u8]>,
    require: bool,
) -> Result<bool> {
    let unchecked = |reason: &str, hint: &str| {
        if require {
            Err(Error::config(format!("{reason} Nothing changed.")).hint(hint))
        } else {
            Ok(false)
        }
    };
    if !cosign_installed() {
        return unchecked(
            "The release signature can't be checked without cosign.",
            "Install cosign (https://docs.sigstore.dev/cosign), or leave out --require-signature.",
        );
    }
    let Some(bundle) = bundle else {
        return unchecked(
            "This release has no signature.",
            "Releases are signed from the first one after 0.1.0-alpha.1.",
        );
    };
    let save = |name: &str, bytes: &[u8]| {
        fs::write(dir.join(name), bytes)
            .map_err(|e| Error::config(format!("Couldn't save {name}.")).cause(e.to_string()))
    };
    save("checksums.txt", sums)?;
    save(SIGNATURE, bundle)?;
    let run = |repo: &str, extra: &[&str]| {
        let identity =
            format!("https://github.com/{repo}/.github/workflows/release.yml@refs/tags/v{version}");
        Command::new("cosign")
            .arg("verify-blob")
            .args(extra)
            .args(["--bundle", SIGNATURE, "--certificate-identity", &identity])
            .args([
                "--certificate-oidc-issuer",
                "https://token.actions.githubusercontent.com",
            ])
            .arg("checksums.txt")
            .current_dir(dir)
            .stdout(Stdio::null())
            .output()
    };
    // cosign 3 reads the bundle as it is; cosign 2.4 to 2.6 needs the flag.
    let mut last = String::new();
    for repo in [REPO, OLD_REPO] {
        for extra in [&[][..], &["--new-bundle-format"]] {
            match run(repo, extra) {
                Ok(output) if output.status.success() => return Ok(true),
                Ok(output) => last = String::from_utf8_lossy(&output.stderr).into_owned(),
                Err(e) => last = e.to_string(),
            }
        }
    }
    Err(
        Error::api("The release signature isn't valid. Nothing changed.")
            .hint("Don't install this download. If it happens again, report it.")
            .cause(last),
    )
}

/// An agent without the Coolify token. Redirects are on: GitHub sends
/// release files from another host. Only HTTPS, unless a mirror says http://.
fn agent(mirror: Option<&str>) -> Agent {
    let https_only = !mirror.is_some_and(|url| url.starts_with("http://"));
    Agent::config_builder()
        .tls_config(crate::api::tls_config())
        .https_only(https_only)
        .http_status_as_error(false)
        .timeout_global(Some(Duration::from_secs(300)))
        .user_agent(concat!("coolify-cli/", env!("CARGO_PKG_VERSION")))
        .build()
        .into()
}

/// A GitHub token from `GH_TOKEN` or `GITHUB_TOKEN`, as `gh` reads them.
/// GitHub allows few API requests without a token from one address, and
/// CI runners share their addresses.
fn github_token() -> Option<String> {
    ["GH_TOKEN", "GITHUB_TOKEN"]
        .into_iter()
        .filter_map(|name| std::env::var(name).ok())
        .map(|token| token.trim().to_owned())
        .find(|token| !token.is_empty())
}

fn download(agent: &Agent, url: &str, limit: u64) -> Result<Vec<u8>> {
    let failed = || Error::network(format!("Couldn't download {url}."));
    let api = url.starts_with("https://api.github.com/");
    let mut request = agent.get(url);
    // Only to the API. ureq drops the header when GitHub redirects.
    if let Some(token) = github_token().filter(|_| api) {
        request = request.header("Authorization", format!("Bearer {token}"));
    }
    let mut response = request
        .call()
        .map_err(|e| failed().hint("Check your connection.").cause(e.to_string()))?;
    let used_up = response
        .headers()
        .get("x-ratelimit-remaining")
        .is_some_and(|left| left == "0");
    match response.status().as_u16() {
        403 | 429 if api && used_up => Err(Error::network(
            "GitHub allows no more API requests from this address for now.",
        )
        .hint(
            "Try again later, set GH_TOKEN to a GitHub token, or give the version: \
             `coolify update VERSION`.",
        )),
        200 => response
            .body_mut()
            .with_config()
            .limit(limit)
            .read_to_vec()
            .map_err(|e| failed().cause(e.to_string())),
        404 if url.starts_with("https://github.com/")
            || url.starts_with("https://api.github.com/") =>
        {
            Err(
                Error::not_found(format!("{url} doesn't exist.")).hint(format!(
                    "Check the version on https://github.com/{REPO}/releases."
                )),
            )
        }
        404 => Err(Error::not_found(format!("{url} doesn't exist."))
            .hint("Check the version and the mirror address (COOLIFY_DOWNLOAD_URL).")),
        status => Err(failed().cause(format!("GET {url} returned {status}"))),
    }
}

/// The line of a version: `v5` for `2.1.0-v5.20261202.1`, a build of the
/// `v5.x` branch for a coming Coolify major version, and `v4.8` for
/// `2.1.0-v4.8.20261202.1`, a build of `v4.8.x` for a coming minor
/// version. `None` for a release of `main`.
fn line(version: &str) -> Option<&str> {
    let (_, pre) = parse(version)?;
    let digits = |n: &str| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit());
    let major = pre.first()?.strip_prefix('v').filter(|n| digits(n))?;
    // The date of a build has eight digits; a minor version comes before it.
    let minor = match pre.as_slice() {
        [_, minor, _, _] if digits(minor) && minor.len() < 8 => minor.len() + 1,
        _ => 0,
    };
    let start = version.find('-')? + 1;
    Some(&version[start..=start + major.len() + minor])
}

/// The newest version in a list of GitHub releases that is on `line`.
fn newest(releases: &Value, line_of: Option<&str>) -> Option<String> {
    releases
        .as_array()?
        .iter()
        .filter_map(|release| release["tag_name"].as_str()?.strip_prefix('v'))
        .filter(|version| parse(version).is_some() && line(version) == line_of)
        .max_by(|a, b| compare(a, b).unwrap_or(Ordering::Equal))
        .map(str::to_owned)
}

/// The latest stable release, or the newest pre-release if there is no
/// stable release yet (as the install scripts choose). A build of a version
/// branch gets the newest build of that branch.
fn latest(agent: &Agent) -> Result<String> {
    let api = format!("https://api.github.com/repos/{REPO}/releases");
    let list = || -> Result<Value> {
        let body = download(agent, &format!("{api}?per_page=100"), TEXT_LIMIT)?;
        Ok(serde_json::from_slice(&body).unwrap_or(Value::Null))
    };
    let mine = line(CURRENT);
    let version = match mine {
        Some(_) => newest(&list()?, mine),
        None => match download(agent, &format!("{api}/latest"), TEXT_LIMIT) {
            Ok(body) => serde_json::from_slice::<Value>(&body)
                .ok()
                .and_then(|v| Some(v["tag_name"].as_str()?.trim_start_matches('v').to_owned()))
                .filter(|version| parse(version).is_some()),
            Err(e) if e.kind() == Kind::NotFound => newest(&list()?, None),
            Err(e) => return Err(e),
        },
    };
    version.ok_or_else(|| match mine {
        Some(line) => Error::not_found(format!("GitHub has no build for Coolify {line}."))
            .hint("Give a version: `coolify update VERSION`."),
        None => Error::api("GitHub sent no release this CLI can read."),
    })
}

/// The release archive of this platform, as the release workflow names it.
fn archive_name(version: &str) -> String {
    let os = match std::env::consts::OS {
        "macos" => "darwin",
        os => os,
    };
    let arch = match std::env::consts::ARCH {
        "x86_64" => "amd64",
        "aarch64" => "arm64",
        arch => arch,
    };
    let ext = if cfg!(windows) { "zip" } else { "tar.gz" };
    format!("coolify_{version}_{os}_{arch}.{ext}")
}

/// Checks the archive against its line in `checksums.txt`
/// (`HASH  NAME` or `HASH *NAME`).
fn verify(archive: &str, bytes: &[u8], sums: &str) -> Result<()> {
    let expected = sums.lines().find_map(|line| {
        let (hash, name) = line.split_once(char::is_whitespace)?;
        (name.trim().trim_start_matches('*') == archive).then(|| hash.to_ascii_lowercase())
    });
    let Some(expected) = expected else {
        return Err(
            Error::api(format!("checksums.txt has no line for {archive}."))
                .hint("This release may not have a build for your platform."),
        );
    };
    let mut actual = String::new();
    for byte in ring::digest::digest(&ring::digest::SHA256, bytes).as_ref() {
        let _ = write!(actual, "{byte:02x}");
    }
    if actual != expected {
        return Err(Error::api(format!(
            "{archive} doesn't match its checksum. Nothing changed."
        ))
        .cause(format!("expected {expected}, got {actual}")));
    }
    Ok(())
}

/// Unpacks the binary with the system `tar` (Windows 10 and later have one
/// that reads zip files).
fn unpack(dir: &Path, archive: &str, bytes: &[u8]) -> Result<PathBuf> {
    let path = dir.join(archive);
    fs::write(&path, bytes)
        .map_err(|e| Error::config(format!("Couldn't save {archive}.")).cause(e.to_string()))?;
    let binary = if cfg!(windows) {
        "coolify.exe"
    } else {
        "coolify"
    };
    let tar = if cfg!(windows) {
        // The system copy, not one that an earlier PATH entry provides.
        let root = std::env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into());
        Path::new(&root).join("System32").join("tar.exe")
    } else {
        PathBuf::from("tar")
    };
    let flags = if cfg!(windows) { "-xf" } else { "-xzf" };
    let failed = || Error::config(format!("Couldn't unpack {archive}."));
    let status = Command::new(&tar)
        .arg(flags)
        .arg(&path)
        .arg("-C")
        .arg(dir)
        .arg(binary)
        .status()
        .map_err(|e| {
            failed()
                .hint("`coolify update` needs tar. Install it, or use the install script.")
                .cause(e.to_string())
        })?;
    if !status.success() {
        return Err(failed()
            .hint("The archive may not hold a coolify binary. Nothing changed.")
            .cause(format!("tar exited with {status}")));
    }
    Ok(dir.join(binary))
}

/// Runs the new binary once, so a wrong or broken build never replaces a
/// working one.
fn check_binary(binary: &Path, target: &str) -> Result<()> {
    let output = Command::new(binary).arg("version").output();
    let version = output
        .as_ref()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_owned());
    match version {
        Some(version) if version == target => Ok(()),
        Some(version) => Err(Error::api(format!(
            "The archive has version {version}, not {target}. Nothing changed."
        ))),
        None => Err(
            Error::config("Couldn't run the downloaded binary. Nothing changed.")
                .hint("Check that the temporary folder allows programs to run (not noexec).")
                .cause(match output {
                    Ok(o) => format!("exit status {}", o.status),
                    Err(e) => e.to_string(),
                }),
        ),
    }
}

/// Copies the new binary next to the running one, then renames it into
/// place, so `coolify` is never half-written. Windows can't replace a
/// running program, but it can rename it: the old one moves to
/// `coolify.exe.old`, which the next update deletes.
fn replace(new: &Path, exe: &Path) -> Result<()> {
    let dir = exe.parent().unwrap_or_else(|| Path::new("."));
    let denied = |e: std::io::Error| {
        Error::config(format!("Couldn't write to {}.", dir.display()))
            .hint("Run it again with permission to write there, or use the install script.")
            .cause(e.to_string())
    };
    let staged = tempfile::Builder::new()
        .prefix(".coolify.new.")
        .tempfile_in(dir)
        .map_err(denied)?;
    fs::copy(new, staged.path()).map_err(denied)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(staged.path(), fs::Permissions::from_mode(0o755)).map_err(denied)?;
    }
    #[cfg(windows)]
    {
        let old = exe.with_extension("exe.old");
        let _ = fs::remove_file(&old);
        fs::rename(exe, &old).map_err(denied)?;
        staged.persist(exe).map(drop).map_err(|e| {
            if fs::rename(&old, exe).is_ok() {
                denied(e.error)
            } else {
                // Neither binary is in place: say where the old one is.
                Error::config(format!("Couldn't put the new binary at {}.", exe.display()))
                    .hint(format!(
                        "Rename {} back to {}.",
                        old.display(),
                        exe.display()
                    ))
                    .cause(e.error.to_string())
            }
        })
    }
    #[cfg(not(windows))]
    staged.persist(exe).map(drop).map_err(|e| denied(e.error))
}

/// A release version: the three numbers and the pre-release parts. Build
/// metadata (`+…`) and numbers with leading zeros are not release tags, so
/// they are refused.
fn parse(version: &str) -> Option<([u64; 3], Vec<&str>)> {
    let (core, pre) = version
        .split_once('-')
        .map_or((version, None), |(c, p)| (c, Some(p)));
    // Only digits, and no leading zero (`01`), as SemVer says.
    let number = |n: &str| {
        let digits = !n.is_empty() && n.chars().all(|c| c.is_ascii_digit());
        (digits && (n == "0" || !n.starts_with('0'))).then(|| n.parse::<u64>().ok())?
    };
    let mut numbers = core.split('.').map(number);
    let core = [numbers.next()??, numbers.next()??, numbers.next()??];
    if numbers.next().is_some() {
        return None;
    }
    let pre: Vec<&str> = pre.map(|p| p.split('.').collect()).unwrap_or_default();
    let valid = |part: &&str| {
        let numeric = part.chars().all(|c| c.is_ascii_digit());
        !part.is_empty()
            && part.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
            && !(numeric && part.len() > 1 && part.starts_with('0'))
    };
    pre.iter().all(valid).then_some((core, pre))
}

/// Compares two versions by semantic-version precedence: 1.0.0-alpha < 1.0.0-alpha.2
/// < 1.0.0-beta < 1.0.0.
fn compare(a: &str, b: &str) -> Option<Ordering> {
    let (a, b) = (parse(a)?, parse(b)?);
    let order =
        a.0.cmp(&b.0)
            .then_with(|| match (a.1.is_empty(), b.1.is_empty()) {
                (true, true) => Ordering::Equal,
                (true, false) => Ordering::Greater,
                (false, true) => Ordering::Less,
                (false, false) => {
                    for (x, y) in a.1.iter().zip(&b.1) {
                        let order = match (x.parse::<u64>(), y.parse::<u64>()) {
                            (Ok(x), Ok(y)) => x.cmp(&y),
                            (Ok(_), Err(_)) => Ordering::Less,
                            (Err(_), Ok(_)) => Ordering::Greater,
                            (Err(_), Err(_)) => x.cmp(y),
                        };
                        if order != Ordering::Equal {
                            return order;
                        }
                    }
                    a.1.len().cmp(&b.1.len())
                }
            });
    Some(order)
}

#[cfg(test)]
mod tests {
    use super::{compare, line, newest, parse, verify};
    use serde_json::json;
    use std::cmp::Ordering::{Equal, Greater, Less};

    #[test]
    fn versions_follow_semver() {
        let order = [
            "0.1.0-alpha",
            "0.1.0-alpha.1",
            "0.1.0-alpha.2",
            "0.1.0-alpha.10",
            "0.1.0-alpha.beta",
            "0.1.0-beta",
            "0.1.0-rc.1",
            "0.1.0",
            "0.1.1",
            "0.2.0",
            "0.10.0",
            "1.0.0",
        ];
        for pair in order.windows(2) {
            assert_eq!(compare(pair[0], pair[1]), Some(Less), "{pair:?}");
            assert_eq!(compare(pair[1], pair[0]), Some(Greater), "{pair:?}");
        }
        assert_eq!(compare("1.0.0", "1.0.0"), Some(Equal));
        for bad in [
            "1.0",
            "1.0.0.0",
            "v1.0.0",
            "1.0.0-",
            "1.0.0-a..b",
            "1.0.0-a/b",
            "x.1.0",
            "1.0.0+build",
            "1.2.3+",
            "01.2.3",
            "1.2.3-alpha.01",
            "+1.2.3",
            "1.+2.3",
        ] {
            assert!(parse(bad).is_none(), "{bad}");
        }
        for good in ["0.0.0", "10.20.30", "1.0.0-0", "1.0.0-alpha.0", "1.0.0-0a"] {
            assert!(parse(good).is_some(), "{good}");
        }
        assert!(parse("").is_none());
    }

    #[test]
    fn an_update_stays_on_its_line() {
        assert_eq!(line("2.1.0-v5.20261202.1"), Some("v5"));
        assert_eq!(line("2.1.0-v4.8.20261202.1"), Some("v4.8"));
        for other in [
            "2.0.0",
            "2.0.0-beta.1",
            "2.0.0-v.1",
            "2.0.0-vx.1",
            "2.0.0-rc.v5",
        ] {
            assert_eq!(line(other), None, "{other}");
        }
        let releases = json!([
            {"tag_name": "v2.1.0-v5.20261203.1"},
            {"tag_name": "v2.1.0-v5.20261202.2"},
            {"tag_name": "v2.0.0-beta.2"},
            {"tag_name": "v2.1.0-v6.20261203.1"},
            {"tag_name": "v2.1.0-v5.1.20261204.1"},
            {"tag_name": "v2.1.0-v4.8.20261203.1"},
            {"tag_name": "v2.0.0-beta.1"},
            {"tag_name": "nightly"},
        ]);
        assert_eq!(newest(&releases, None).as_deref(), Some("2.0.0-beta.2"));
        assert_eq!(
            newest(&releases, Some("v5")).as_deref(),
            Some("2.1.0-v5.20261203.1")
        );
        assert_eq!(
            newest(&releases, Some("v4.8")).as_deref(),
            Some("2.1.0-v4.8.20261203.1")
        );
        assert_eq!(newest(&releases, Some("v7")), None);
        assert_eq!(newest(&json!({"message": "x"}), None), None);
    }

    #[test]
    fn checksums_must_match() {
        // SHA-256 of "abc".
        let hash = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
        verify(
            "a.tar.gz",
            b"abc",
            &format!("x  other.zip\n{hash}  a.tar.gz\n"),
        )
        .unwrap();
        verify(
            "a.tar.gz",
            b"abc",
            &format!("{} *a.tar.gz\n", hash.to_uppercase()),
        )
        .unwrap();
        let error = verify("a.tar.gz", b"abd", &format!("{hash}  a.tar.gz\n")).unwrap_err();
        assert!(
            error.message().contains("doesn't match"),
            "{}",
            error.message()
        );
        let error = verify("b.tar.gz", b"abc", &format!("{hash}  a.tar.gz\n")).unwrap_err();
        assert!(error.message().contains("no line"), "{}", error.message());
    }
}

//! `coolify deploy FOLDER`: pack a folder of static files and deploy it as
//! a static site (Coolify v4.8). The first deploy creates the application
//! and writes `.coolify.json` in the current folder, so the next deploy
//! from there updates the same application.

use crate::{
    ApiArgs,
    api::Client,
    deploy::Wait,
    error::{Error, Result},
    resource::{self, put, safe},
    ui::{Face, Ui},
};
use clap::Args;
use flate2::{Compression, write::GzEncoder};
use serde_json::{Map, Value, json};
use std::{
    fs,
    io::{self, Read, Write},
    path::{Path, PathBuf},
};
use ureq::http::Method;

/// The link file: which application a folder deploys to, per context.
const LINK: &str = ".coolify.json";
/// The largest archive that Coolify takes.
const MAX_ARCHIVE: u64 = 1024 * 1024 * 1024;

/// `coolify deploy FOLDER` and its flags.
#[derive(Args)]
pub struct Site {
    /// A folder of static files to deploy as a static site, such as ./dist.
    #[arg(value_name = "FOLDER")]
    pub folder: Option<PathBuf>,
    /// Deploy to this static site application instead of the linked one.
    #[arg(long, value_parser = resource::uuid)]
    app: Option<String>,
    /// Don't write the link file .coolify.json.
    #[arg(long)]
    no_link: bool,
    /// The server of a new application. The default is the only usable
    /// server.
    #[arg(long, alias = "server-uuid", value_parser = resource::uuid)]
    server: Option<String>,
    /// The project of a new application. The default is the only project.
    #[arg(long, alias = "project-uuid", value_parser = resource::uuid)]
    project: Option<String>,
    /// The environment of a new application.
    #[arg(long, alias = "environment-name", default_value = "production")]
    environment: String,
    /// The name of a new application. The default is the name of the
    /// current folder and a random suffix.
    #[arg(long)]
    name: Option<String>,
    /// The domains of a new application, comma-separated. The default is a
    /// generated domain.
    #[arg(long, alias = "domains")]
    domain: Option<String>,
    /// Serve index.html for unknown paths (a single-page app). For a new
    /// application.
    #[arg(long)]
    spa: bool,
    #[command(flatten)]
    wait: Wait,
    #[command(flatten)]
    api: ApiArgs,
}

impl Site {
    /// The flags that only a new application uses, when given.
    fn create_flags(&self) -> Vec<&'static str> {
        [
            (self.server.is_some(), "--server"),
            (self.project.is_some(), "--project"),
            (self.environment != "production", "--environment"),
            (self.name.is_some(), "--name"),
            (self.domain.is_some(), "--domain"),
            (self.spa, "--spa"),
        ]
        .into_iter()
        .filter_map(|(given, flag)| given.then_some(flag))
        .collect()
    }
}

/// The content of the link file. A target from `COOLIFY_URL` is no saved
/// context, so the file names none: other commands in the folder read the
/// context from it (`config::folder_context`).
fn link(context: Option<&str>, app: &str) -> Value {
    match context {
        Some(context) => json!({"context": context, "application_uuid": app}),
        None => json!({"application_uuid": app}),
    }
}

pub fn run(site: &Site, folder: &Path, ui: Ui) -> Result<()> {
    if !folder.is_dir() {
        return Err(Error::config(format!(
            "{} isn't a folder.",
            safe(&folder.display().to_string())
        ))
        .hint("See coolify deploy --help for the sub-commands."));
    }
    let (client, label, source) = crate::connect(&site.api)?;
    let context = (source != "environment").then_some(label.as_str());
    let app = linked_app(site, context, ui)?;
    let create = match &app {
        None => Some(create_body(&client, &label, site, ui)?),
        Some(uuid) => {
            let flags = site.create_flags();
            if !flags.is_empty() {
                ui.warn(&Error::config(format!(
                    "{} only change a new application; deploying to {uuid}.",
                    flags.join(", ")
                )));
            }
            None
        }
    };
    let packed = pack(folder)?;
    let shown = safe(&folder.display().to_string());
    tell(&packed, &shown, ui);
    let path = packed.archive.path().to_string_lossy().into_owned();
    let upload_id = upload(&client, &label, &path, app.as_deref(), ui)?;
    let (answer, app) = if let Some(mut body) = create {
        put(&mut body, "upload_id", Some(&upload_id));
        let request = (
            Method::POST,
            "/applications/archive".to_owned(),
            Some(Value::Object(body)),
        );
        let answer = resource::send(client.clone(), &label, ui, request)?;
        let uuid = answer["uuid"]
            .as_str()
            .ok_or_else(|| resource::unreadable(&label))?
            .to_owned();
        (answer, uuid)
    } else {
        let uuid = app.unwrap_or_default();
        let request = (
            Method::POST,
            format!("/applications/{uuid}/archive"),
            Some(json!({"upload_id": upload_id})),
        );
        (resource::send(client.clone(), &label, ui, request)?, uuid)
    };
    if !site.no_link {
        write_link(&link(context, &app))?;
    }
    let deployment = report(&answer, &app, &shown, &label, ui)?;
    site.wait.run(&client, &label, ui, &[(deployment, app)])
}

/// The application of `--app`, or of the link file for this context. A
/// link without a context is for a target from `COOLIFY_URL` only.
fn linked_app(site: &Site, context: Option<&str>, ui: Ui) -> Result<Option<String>> {
    if site.app.is_some() {
        return Ok(site.app.clone());
    }
    let Some(linked) = read_link()? else {
        return Ok(None);
    };
    let linked_context = linked["context"].as_str();
    if linked_context == context {
        return Ok(linked["application_uuid"].as_str().map(str::to_owned));
    }
    let name = |context: Option<&str>| {
        context.map_or("the Coolify of COOLIFY_URL".to_owned(), |c| {
            format!("the context {}", safe(c))
        })
    };
    ui.warn(&Error::config(format!(
        "{LINK} links {}, not {}: a new application is made.",
        name(linked_context),
        name(context)
    )));
    Ok(None)
}

/// What packing found: a missing index.html, the skipped files, the size.
fn tell(packed: &Packed, shown: &str, ui: Ui) {
    if !packed.index {
        ui.warn(&Error::config(format!(
            "{shown} has no index.html in its top folder."
        )));
    }
    if !packed.skipped.is_empty() {
        ui.note(&format!(
            "Skipped hidden files and folders: {}",
            safe(&packed.skipped.join(", "))
        ));
    }
    ui.note(&format!(
        "Packed {} files ({}) from {shown}.",
        packed.files,
        size(packed.bytes)
    ));
}

/// Prints the result and gives the UUID of the deployment. When Coolify
/// started none, the application is there, but the command fails.
fn report(answer: &Value, app: &str, shown: &str, label: &str, ui: Ui) -> Result<String> {
    let deployment = answer["deployment_uuid"].as_str();
    if ui.json() {
        let result = json!({
            "application_uuid": app,
            "deployment_uuid": deployment,
            "sha": answer["sha"],
            "domains": answer["domains"],
            "created": answer.get("uuid").is_some(),
            "link": answer["link"],
        });
        outln!("{result}");
    } else if ui.rich() {
        ui.say(
            Face::Happy,
            &format!("Deployed {shown} to application {app} on {label}."),
        );
        if let Some(domains) = answer["domains"].as_str() {
            ui.note(&format!("Domains: {}", safe(domains)));
        }
        if let Some(link) = answer["link"].as_str() {
            ui.note(&format!("Open in Coolify: {}", safe(link)));
        }
        if let Some(deployment) = deployment {
            ui.note(&format!(
                "Follow the build: coolify app deployments logs {app} {}",
                safe(deployment)
            ));
        }
    } else if let Some(deployment) = deployment {
        crate::ui::line(deployment);
    }
    deployment.map(str::to_owned).ok_or_else(|| {
        let reason = answer["message"]
            .as_str()
            .unwrap_or("Coolify didn't start a deployment.");
        Error::api(safe(reason)).hint(format!("Deploy it later with coolify deploy uuid {app}."))
    })
}

/// The body to create an application, with the only usable server and the
/// only project when they aren't given.
fn create_body(client: &Client, label: &str, site: &Site, ui: Ui) -> Result<Map<String, Value>> {
    let server = match &site.server {
        Some(server) => server.clone(),
        None => only(client, label, ui, "/servers", "server", |server| {
            let settings = &server["settings"];
            settings["is_usable"] == true
                && settings["is_reachable"] == true
                && settings["server_role"] != "build"
        })?,
    };
    let project = match &site.project {
        Some(project) => project.clone(),
        None => only(client, label, ui, "/projects", "project", |_| true)?,
    };
    let name = site.name.clone().unwrap_or_else(default_name);
    let mut body = Map::new();
    put(&mut body, "project_uuid", Some(project));
    put(&mut body, "server_uuid", Some(server));
    put(&mut body, "environment_name", Some(&site.environment));
    put(&mut body, "name", Some(name));
    put(&mut body, "domains", site.domain.as_ref());
    put(&mut body, "is_spa", site.spa.then_some(true));
    Ok(body)
}

/// The UUID of the one item at `path` that `fits`, or an error that lists
/// them all.
fn only(
    client: &Client,
    label: &str,
    ui: Ui,
    path: &str,
    noun: &str,
    fits: impl Fn(&Value) -> bool,
) -> Result<String> {
    let message = format!("Looking up the {noun}s on {label}…");
    let value = resource::fetch(client.clone(), ui, &message, path.to_owned())?;
    let items: Vec<&Value> = value
        .as_array()
        .ok_or_else(|| resource::unreadable(label))?
        .iter()
        .filter(|item| fits(item))
        .collect();
    match items.as_slice() {
        [item] => item["uuid"]
            .as_str()
            .map(str::to_owned)
            .ok_or_else(|| resource::unreadable(label)),
        [] => Err(
            Error::config(format!("{label} has no {noun} to deploy to."))
                .hint(format!("Give one with --{noun} UUID.")),
        ),
        many => {
            let names: Vec<String> = many
                .iter()
                .map(|item| {
                    format!(
                        "{} ({})",
                        resource::cell(&item["uuid"]),
                        resource::cell(&item["name"])
                    )
                })
                .collect();
            Err(Error::config(format!("{label} has more than one {noun}."))
                .hint(format!("Give one with --{noun}: {}", names.join(", "))))
        }
    }
}

/// The name of the current folder and six random letters and digits:
/// `my-site-k3x9p2`.
fn default_name() -> String {
    let base = std::env::current_dir()
        .ok()
        .and_then(|dir| dir.file_name()?.to_str().map(str::to_owned))
        .unwrap_or_else(|| "static-site".to_owned());
    let mut bytes = [0u8; 6];
    // Without random numbers the suffix is plain; the name stays usable.
    let _ = ring::rand::SecureRandom::fill(&ring::rand::SystemRandom::new(), &mut bytes);
    let alphabet = b"abcdefghijklmnopqrstuvwxyz0123456789";
    let suffix: String = bytes
        .iter()
        .map(|b| char::from(alphabet[usize::from(*b) % alphabet.len()]))
        .collect();
    format!("{base}-{suffix}")
}

/// Uploads the archive and gives its upload ID: in chunks to Coolify, or,
/// when the instance keeps uploads in S3 (409), with one PUT to S3.
fn upload(client: &Client, label: &str, path: &str, app: Option<&str>, ui: Ui) -> Result<String> {
    let fields: Vec<(&'static str, String)> = app
        .map(|uuid| ("application_uuid", uuid.to_owned()))
        .into_iter()
        .collect();
    let chunks = crate::upload::Upload {
        endpoint: "/applications/archive/uploads".to_owned(),
        fields,
        limit: (MAX_ARCHIVE, "1 GiB"),
        stopped: "nothing was deployed",
    };
    match crate::upload::chunks(client, label, path, &chunks, ui) {
        Ok(answer) => {
            if answer["sha"].as_str().is_none_or(str::is_empty) {
                return Err(Error::api(format!(
                    "{label} didn't put the uploaded parts together."
                )));
            }
            answer["upload_id"]
                .as_str()
                .map(str::to_owned)
                .ok_or_else(|| resource::unreadable(label))
        }
        Err(e) if e.raw_cause() == Some("HTTP 409") => upload_s3(client, label, path, app, ui),
        Err(e) => Err(e),
    }
}

fn upload_s3(
    client: &Client,
    label: &str,
    path: &str,
    app: Option<&str>,
    ui: Ui,
) -> Result<String> {
    let mut body = Map::new();
    put(&mut body, "application_uuid", app);
    let request = (
        Method::POST,
        "/applications/archive/uploads/s3".to_owned(),
        Some(Value::Object(body)),
    );
    let answer = resource::send(client.clone(), label, ui, request)?;
    let (Some(id), Some(url)) = (answer["upload_id"].as_str(), answer["url"].as_str()) else {
        return Err(resource::unreadable(label));
    };
    let headers: Vec<(String, String)> = answer["headers"]
        .as_object()
        .into_iter()
        .flatten()
        .filter_map(|(name, value)| Some((name.clone(), value.as_str()?.to_owned())))
        .collect();
    let file = fs::File::open(path)
        .map_err(|e| Error::config("Couldn't read the site archive.").cause(e.to_string()))?;
    let url = url.to_owned();
    ui.check("Uploading the site to the upload storage…", move || {
        crate::api::put_presigned(&url, &headers, file)
    })?;
    Ok(id.to_owned())
}

/// The link file of the current folder, if there is one.
fn read_link() -> Result<Option<Value>> {
    let text = match fs::read_to_string(LINK) {
        Ok(text) => text,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) => {
            return Err(Error::config(format!("Couldn't read {LINK}.")).cause(e.to_string()));
        }
    };
    let value: Value = serde_json::from_str(&text)
        .map_err(|e| Error::config(format!("{LINK} isn't valid JSON.")).cause(e.to_string()))?;
    if value["application_uuid"]
        .as_str()
        .is_none_or(|uuid| resource::uuid(uuid).is_err())
    {
        return Err(Error::config(format!("{LINK} has no application_uuid."))
            .hint(format!("Delete {LINK}, or deploy with --app UUID.")));
    }
    Ok(Some(value))
}

fn write_link(value: &Value) -> Result<()> {
    let fail = |e: io::Error| Error::config(format!("Couldn't write {LINK}.")).cause(e.to_string());
    let text = serde_json::to_string_pretty(value).expect("JSON values serialize");
    let mut options = fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let mut file = options.open(LINK).map_err(fail)?;
    file.write_all(format!("{text}\n").as_bytes()).map_err(fail)
}

/// A folder packed into a gzip tar archive in a temporary file.
struct Packed {
    archive: tempfile::NamedTempFile,
    files: u64,
    bytes: u64,
    index: bool,
    skipped: Vec<String>,
}

/// Hidden files and folders (.env, .git, editor state) would be public
/// files of the site, so only .well-known keeps its dot.
fn skipped(name: &str) -> bool {
    name == "node_modules" || (name.starts_with('.') && name != ".well-known")
}

/// Writes the regular files and folders of `folder` into a gzip tar archive,
/// with paths relative to it. A symbolic link or another special file is
/// an error, so the archive has only what is in the folder.
fn pack(folder: &Path) -> Result<Packed> {
    let fail = |e: io::Error| Error::config("Couldn't pack the folder.").cause(e.to_string());
    let root = fs::canonicalize(folder).map_err(fail)?;
    let archive = tempfile::Builder::new()
        .prefix("site-")
        .suffix(".tar.gz")
        .tempfile()
        .map_err(fail)?;
    let mut packed = Packed {
        archive,
        files: 0,
        bytes: 0,
        index: false,
        skipped: Vec::new(),
    };
    let file = packed.archive.as_file().try_clone().map_err(fail)?;
    let mut out = io::BufWriter::new(GzEncoder::new(file, Compression::default()));
    let mut open = vec![(root, String::new())];
    while let Some((dir, prefix)) = open.pop() {
        let mut entries: Vec<fs::DirEntry> = fs::read_dir(&dir)
            .map_err(fail)?
            .collect::<io::Result<_>>()
            .map_err(fail)?;
        entries.sort_by_key(fs::DirEntry::file_name);
        // Folders after the files, in order: a stack takes the last first.
        let mut folders = Vec::new();
        for entry in entries {
            let name = entry.file_name();
            let name = name.to_str().ok_or_else(|| {
                Error::config(format!(
                    "{} has a name that isn't UTF-8.",
                    safe(&entry.path().display().to_string())
                ))
            })?;
            let path = format!("{prefix}{name}");
            if skipped(name) {
                if name != LINK && name != ".DS_Store" {
                    packed.skipped.push(path);
                }
                continue;
            }
            let kind = entry.file_type().map_err(fail)?;
            let shown = || safe(&entry.path().display().to_string());
            if kind.is_symlink() {
                return Err(Error::config(format!("{} is a symbolic link.", shown()))
                    .hint("Replace it with the file or folder it points to."));
            }
            if kind.is_dir() {
                out.write_all(&header(&format!("{path}/"), 0, true)?)
                    .map_err(fail)?;
                folders.push((entry.path(), format!("{path}/")));
            } else if kind.is_file() {
                let mut file = fs::File::open(entry.path()).map_err(fail)?;
                let size = file.metadata().map_err(fail)?.len();
                out.write_all(&header(&path, size, false)?).map_err(fail)?;
                let copied = io::copy(&mut (&mut file).take(size), &mut out).map_err(fail)?;
                if copied != size {
                    return Err(Error::config(format!(
                        "{} changed while it was packed.",
                        shown()
                    )));
                }
                let pad = (512 - size % 512) % 512;
                out.write_all(&vec![0; usize::try_from(pad).unwrap_or(0)])
                    .map_err(fail)?;
                packed.files += 1;
                packed.bytes += size;
                packed.index |= path == "index.html";
            } else {
                return Err(Error::config(format!(
                    "{} isn't a regular file or folder.",
                    shown()
                )));
            }
        }
        open.extend(folders.into_iter().rev());
    }
    if packed.files == 0 {
        return Err(Error::config(format!(
            "{} has no files to deploy.",
            safe(&folder.display().to_string())
        )));
    }
    // The end of the archive: two empty blocks.
    out.write_all(&[0; 1024]).map_err(fail)?;
    out.into_inner()
        .map_err(|e| fail(e.into_error()))?
        .finish()
        .and_then(|mut file| file.flush())
        .map_err(fail)?;
    Ok(packed)
}

/// A ustar header. Owner and time are left out (zero), so the archive says
/// nothing about this machine.
fn header(path: &str, size: u64, folder: bool) -> Result<[u8; 512]> {
    let mut block = [0u8; 512];
    let (prefix, name) = split(path).ok_or_else(|| {
        Error::config(format!(
            "The path {} is too long for the archive.",
            safe(path)
        ))
    })?;
    // 11 octal digits hold up to 8 GiB.
    if size >= 8 * 1024 * 1024 * 1024 {
        return Err(Error::config(format!("{} is too large.", safe(path))));
    }
    let mut field = |at: usize, value: &[u8]| block[at..at + value.len()].copy_from_slice(value);
    field(0, name.as_bytes());
    field(100, if folder { b"0000755\0" } else { b"0000644\0" });
    field(108, b"0000000\0");
    field(116, b"0000000\0");
    field(124, format!("{size:011o}\0").as_bytes());
    field(136, b"00000000000\0");
    field(148, b"        ");
    field(156, if folder { b"5" } else { b"0" });
    field(257, b"ustar\0");
    field(263, b"00");
    field(345, prefix.as_bytes());
    let sum: u32 = block.iter().map(|&b| u32::from(b)).sum();
    block[148..156].copy_from_slice(format!("{sum:06o}\0 ").as_bytes());
    Ok(block)
}

/// Splits a path into the prefix (up to 155 bytes) and name (up to 100
/// bytes) of a ustar header, at a slash.
fn split(path: &str) -> Option<(&str, &str)> {
    if path.len() <= 100 {
        return Some(("", path));
    }
    // A folder path ends with a slash, which stays with its name.
    let body = path.strip_suffix('/').unwrap_or(path);
    body.char_indices()
        .filter(|&(_, c)| c == '/')
        .map(|(at, _)| (&path[..at], &path[at + 1..]))
        .find(|(prefix, name)| prefix.len() <= 155 && name.len() <= 100 && !name.is_empty())
}

/// A byte count with binary units: 14365 is 14.0 KiB.
fn size(bytes: u64) -> String {
    let mut unit = 0;
    let mut scale = 1u128;
    while unit < 4 && u128::from(bytes) >= scale * 1024 {
        scale *= 1024;
        unit += 1;
    }
    if unit == 0 {
        return format!("{bytes} B");
    }
    let tenths = (u128::from(bytes) * 10 + scale / 2) / scale;
    format!(
        "{}.{} {}iB",
        tenths / 10,
        tenths % 10,
        ["", "K", "M", "G", "T"][unit]
    )
}

#[cfg(test)]
mod tests {
    use super::{header, pack, split};
    use std::{fs, process::Command};

    #[test]
    fn long_paths_split_at_a_slash() {
        assert_eq!(split("index.html"), Some(("", "index.html")));
        let long = format!("{}/{}", "a".repeat(120), "b".repeat(90));
        assert_eq!(split(&long), Some((&long[..120], &long[121..])));
        assert_eq!(split(&"c".repeat(101)), None);
        let folder = format!("{}/{}/", "a".repeat(120), "b".repeat(99));
        assert_eq!(split(&folder).map(|(p, _)| p.len()), Some(120));
    }

    #[test]
    fn headers_have_a_valid_checksum() {
        let block = header("css/site.css", 1234, false).unwrap();
        let stored = std::str::from_utf8(&block[148..154]).unwrap();
        let mut copy = block;
        copy[148..156].copy_from_slice(b"        ");
        let sum: u32 = copy.iter().map(|&b| u32::from(b)).sum();
        assert_eq!(u32::from_str_radix(stored, 8).unwrap(), sum);
        assert_eq!(&block[124..136], b"00000002322\0");
    }

    /// The archive is what `tar` reads: the files, without hidden ones.
    #[test]
    fn a_folder_packs_into_a_tar_that_tar_reads() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        fs::write(root.join("index.html"), "<h1>hi</h1>").unwrap();
        fs::create_dir_all(root.join("assets/img")).unwrap();
        fs::write(root.join("assets/img/logo.svg"), "<svg/>").unwrap();
        fs::write(root.join(".env"), "SECRET=1").unwrap();
        fs::create_dir(root.join(".git")).unwrap();
        fs::create_dir(root.join(".well-known")).unwrap();
        fs::write(root.join(".well-known/security.txt"), "x").unwrap();
        fs::create_dir(root.join("node_modules")).unwrap();
        let packed = pack(root).unwrap();
        assert_eq!(packed.files, 3);
        assert!(packed.index);
        assert_eq!(packed.skipped, [".env", ".git", "node_modules"]);
        let listing = Command::new("tar")
            .arg("-tf")
            .arg(packed.archive.path())
            .output()
            .unwrap();
        assert!(listing.status.success());
        let mut names: Vec<String> = String::from_utf8(listing.stdout)
            .unwrap()
            .lines()
            .map(str::to_owned)
            .collect();
        names.sort();
        assert_eq!(
            names,
            [
                ".well-known/",
                ".well-known/security.txt",
                "assets/",
                "assets/img/",
                "assets/img/logo.svg",
                "index.html"
            ]
        );
        let content = Command::new("tar")
            .arg("-xOf")
            .arg(packed.archive.path())
            .arg("assets/img/logo.svg")
            .output()
            .unwrap();
        assert_eq!(content.stdout, b"<svg/>");
    }

    #[cfg(unix)]
    #[test]
    fn a_symbolic_link_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("index.html"), "x").unwrap();
        std::os::unix::fs::symlink("/etc/passwd", dir.path().join("passwd")).unwrap();
        let error = pack(dir.path()).err().unwrap();
        assert!(
            error.message().ends_with("is a symbolic link."),
            "{}",
            error.message()
        );
    }
}

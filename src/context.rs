//! `coolify context`: saved Coolify instances.

use crate::{
    api,
    config::{self, Config, Instance},
    error::{Error, Result},
    ui::{
        self, Face, Ui,
        prompt::{Field, Session},
    },
};
use std::{net::IpAddr, path::Path, sync::Arc};
use ureq::http::Uri;

/// The longest token that `--token -` reads from stdin.
const TOKEN_LIMIT: u64 = 4096;
/// The commands to try after adding a context.
const NEXT: &[(&str, &str)] = &[("coolify project list", "See your projects")];
/// What the mascot says when `context add` starts.
const GREETING: &str = "Hey, let's connect a Coolify instance.";

pub struct AddArgs {
    pub url: Option<String>,
    /// `-` reads the token from stdin.
    pub token: Option<String>,
    pub name: Option<String>,
    /// Allows a plain http:// address on a remote host.
    pub insecure: bool,
}

pub fn list(ui: Ui) -> Result<()> {
    let cfg = Config::load(&config::path()?)?;
    let rows: Vec<_> = cfg.instances().iter().map(Into::into).collect();
    if ui.rich() {
        match rows.len() {
            0 => {
                ui.say(Face::Idle, "No contexts yet.");
                ui.note("Add one with coolify context add.");
                return Ok(());
            }
            1 => ui.say(Face::Idle, "You have 1 context."),
            n => ui.say(Face::Idle, &format!("You have {n} contexts.")),
        }
    }
    config::print(ui, &rows, ui.json());
    Ok(())
}

pub fn get(ui: Ui, name: &str) -> Result<()> {
    let cfg = Config::load(&config::path()?)?;
    let row = cfg.select(Some(name))?;
    if ui.rich() {
        ui.say(Face::Idle, &row.name);
        ui.note(&row.fqdn);
        ui.note(if row.default { "Active" } else { "Not active" });
        return Ok(());
    }
    config::print(ui, &[row.into()], ui.json());
    Ok(())
}

/// Makes a context the active one. Without a name, asks which one.
pub fn switch(ui: Ui, name: Option<String>) -> Result<()> {
    let path = config::path()?;
    let name = if let Some(name) = name {
        name
    } else {
        pick(ui, &path)?
    };
    let cfg = Config::switch(&path, &name)?;
    if ui.rich() {
        ui.celebrate(&format!("{name} is active now."));
    } else {
        config::print(ui, &[cfg.select(Some(&name))?.into()], ui.json());
    }
    Ok(())
}

fn pick(ui: Ui, path: &Path) -> Result<String> {
    let cfg = Config::load(path)?;
    if cfg.instances().is_empty() {
        return Err(
            Error::config("There are no contexts yet.").hint("Add one with coolify context add.")
        );
    }
    let items: Vec<(String, String)> = cfg
        .instances()
        .iter()
        .map(|r| (r.name.clone(), r.fqdn.clone()))
        .collect();
    let current = cfg.instances().iter().position(|r| r.default).unwrap_or(0);
    let mut session = Session::start(ui)?;
    let index = session.select("use", "Which one should be active?", &items, current, None)?;
    Ok(items[index].0.clone())
}

/// Saves a new context and makes it active. At a terminal it asks for the
/// missing values one at a time; otherwise `main` makes sure that all of
/// them are given.
pub fn add(ui: Ui, args: AddArgs) -> Result<()> {
    let path = config::path()?;
    let existing = names(&path)?;
    let token = match args.token.as_deref() {
        // At a terminal, reading stdin would show the token as it is typed:
        // the hidden token prompt asks for it instead.
        Some("-") if ui.can_prompt() => None,
        Some("-") => Some(read_stdin_token()?),
        other => other.map(str::to_owned),
    };
    if ui.can_prompt() {
        return add_guided(ui, &path, &existing, args, token);
    }
    let (Some(url), Some(token)) = (args.url, token) else {
        return Err(Error::config("`context add` needs --url and --token here."));
    };
    // Check what needs no network first, so a typo fails fast.
    let url = normalize_url(&url, args.insecure)?;
    check_token_text(&token)?;
    let name = match args.name {
        Some(name) => name.trim().to_owned(),
        None => default_name(&host_name(&url), &existing),
    };
    check_new_name(&name, &existing)?;
    let host = api::host_of(&url);
    ui.banner(Face::Idle, GREETING);
    let check_url = url.clone();
    ui.check(&format!("Looking for {host}…"), move || {
        api::health(&check_url, true)
    })?;
    let (check_url, check_token) = (url.clone(), token.clone());
    let (version, team) = ui.check("Checking the token…", move || {
        verify_token(&check_url, &check_token)
    })?;
    let plain = api::unencrypted(&url);
    let cfg = Config::add(&path, Instance::new(name.clone(), url, token), true)?;
    let version = version.trim_start_matches('v');
    if ui.json() {
        config::print(ui, &[cfg.select(Some(&name))?.into()], true);
    } else if ui.rich() {
        ui.lines(&ui::checklist(
            ui,
            "Connected.",
            &done_items(&host, version, team.as_deref(), &name),
        ));
        ui.lines(&ui::next(ui, NEXT));
        ui.celebrate(&format!("You're all set. {name} is live."));
    } else {
        outln!("{}", added_line(&name, version, team.as_deref()));
    }
    crate::versions::warn_if_too_old(ui, &host, version);
    if plain {
        warn_unencrypted(ui);
    }
    Ok(())
}

/// A reminder after saving a plain-HTTP address for a remote host.
pub fn warn_unencrypted(ui: Ui) {
    ui.warn(
        &Error::config("This context sends its token over plain HTTP, unencrypted.")
            .hint("Put Coolify behind HTTPS when you can."),
    );
}

fn add_guided(
    ui: Ui,
    path: &Path,
    existing: &[String],
    args: AddArgs,
    token: Option<String>,
) -> Result<()> {
    let AddArgs {
        url,
        name,
        insecure,
        ..
    } = args;
    let mut session = Session::start(ui)?;
    session.banner(Face::Idle, GREETING);

    let url = session.ask(&Field {
        label: "url",
        question: "Where does it live?".to_owned(),
        link: None,
        placeholder: None,
        initial: url,
        mask: false,
        checking: Some(Box::new(move |input: &str| {
            let host = normalize_url(input, insecure)
                .map_or_else(|_| input.to_owned(), |u| api::host_of(&u));
            format!("Looking for {host}…")
        })),
        check: Arc::new(move |input: String| {
            let url = normalize_url(&input, insecure)?;
            api::health(&url, insecure)?;
            Ok(url)
        }),
        reaction: Some(Box::new(|_: &String| (Face::Found, "Found it.".to_owned()))),
    })?;
    let host = api::host_of(&url);

    let (token, version, team) = session.ask(&token_field(ui, &url, token))?;

    let names = existing.to_vec();
    let name = session.ask(&Field {
        label: "name",
        question: "What should we call it?".to_owned(),
        link: None,
        placeholder: Some(default_name(&host_name(&url), existing)),
        initial: name,
        mask: false,
        checking: None,
        check: Arc::new(move |input: String| {
            let name = input.trim().to_owned();
            check_new_name(&name, &names)?;
            Ok(name)
        }),
        reaction: None,
    })?;

    let plain = api::unencrypted(&url);
    Config::add(path, Instance::new(name.clone(), url, token), true)?;
    let version = version.trim_start_matches('v');
    session.lines(&ui::checklist(
        ui,
        "Connected.",
        &done_items(&host, version, team.as_deref(), &name),
    ));
    session.lines(&ui::next(ui, NEXT));
    session.celebrate(&format!("You're all set. {name} is live."));
    crate::versions::warn_if_too_old(ui, &host, version);
    if plain {
        warn_unencrypted(ui);
    }
    Ok(())
}

/// A token, its Coolify version, and its team name.
type Checked = (String, String, Option<String>);

/// The hidden token question, with a link to the token page of `url`. The
/// answer is checked against the API before it is accepted.
fn token_field(ui: Ui, url: &str, initial: Option<String>) -> Field<Checked> {
    let host = api::host_of(url);
    let arrow = if ui.unicode() { "↗" } else { "->" };
    let token_url = url.to_owned();
    Field {
        label: "token",
        question: "Paste an API token".to_owned(),
        link: Some((
            format!("{url}/security/api-tokens"),
            format!("{host}/security/api-tokens {arrow}"),
        )),
        placeholder: None,
        initial,
        mask: true,
        checking: Some(Box::new(|_: &str| "Checking the token…".to_owned())),
        check: Arc::new(move |input: String| {
            check_token_text(&input)?;
            let (version, team) = verify_token(&token_url, &input)?;
            Ok((input, version, team))
        }),
        reaction: Some(Box::new(|(_, _, team): &Checked| {
            let message = team.as_ref().map_or_else(
                || "Token works.".to_owned(),
                |team| format!("Token works. You're in {team}."),
            );
            (Face::Happy, message)
        })),
    }
}

/// Deletes a saved context. If it was active, the first one left becomes
/// active.
pub fn delete(ui: Ui, name: &str, yes: bool) -> Result<()> {
    let path = config::path()?;
    // An unknown name is an error before any question.
    Config::load(&path)?.select(Some(name))?;
    let question = format!("Delete context {name}? Its saved token is deleted too.");
    crate::resource::confirm(ui, yes, "context delete", &question)?;
    let active = Config::remove(&path, name)?;
    if ui.json() {
        outln!(
            "{}",
            serde_json::json!({ "deleted": name, "active": active })
        );
    } else if ui.rich() {
        ui.say(Face::Happy, &format!("Deleted {name}."));
        if let Some(active) = &active {
            ui.note(&format!("{active} is active now."));
        }
    } else if let Some(active) = &active {
        outln!("Context {name} deleted; {active} is active now");
    } else {
        outln!("Context {name} deleted");
    }
    Ok(())
}

pub struct UpdateArgs {
    pub name: String,
    pub new_name: Option<String>,
    pub url: Option<String>,
    /// `-` reads the token from stdin, or asks for it at a terminal.
    pub token: Option<String>,
    pub insecure: bool,
}

/// Changes the name, address, or token of a saved context. A new token
/// typed at a terminal is checked; values from flags are saved as given.
pub fn update(ui: Ui, args: UpdateArgs) -> Result<()> {
    let path = config::path()?;
    let cfg = Config::load(&path)?;
    let old = cfg.select(Some(&args.name))?;
    let url = args
        .url
        .map(|url| normalize_url(&url, args.insecure))
        .transpose()?;
    let new_name = args.new_name.map(|name| name.trim().to_owned());
    if let Some(new) = new_name.as_deref().filter(|new| *new != args.name) {
        let taken: Vec<String> = cfg.instances().iter().map(|r| r.name.clone()).collect();
        check_new_name(new, &taken)?;
    }
    let mut checked_at = None;
    let token = match args.token.as_deref() {
        Some("-") if ui.can_prompt() => {
            if url.is_none() {
                checked_at = Some(old.fqdn.clone());
            }
            let url = url.as_deref().unwrap_or(&old.fqdn);
            Some(Session::start(ui)?.ask(&token_field(ui, url, None))?.0)
        }
        Some("-") => Some(read_stdin_token()?),
        other => other.map(str::to_owned),
    };
    if let Some(token) = &token {
        check_token_text(token)?;
    }
    let plain = url.as_deref().is_some_and(api::unencrypted);
    let name = new_name.clone().unwrap_or_else(|| args.name.clone());
    let cfg = Config::edit(
        &path,
        &args.name,
        config::Edit {
            name: new_name,
            url,
            token,
            checked_at,
        },
    )?;
    if ui.rich() {
        ui.say(Face::Happy, &format!("Updated {name}."));
        ui.note("Check it with coolify context verify.");
    } else {
        config::print(ui, &[cfg.select(Some(&name))?.into()], ui.json());
    }
    if plain {
        warn_unencrypted(ui);
    }
    Ok(())
}

/// Replaces the token of a saved context, after checking it against the
/// API. At a terminal it asks for the token, hidden.
pub fn set_token(ui: Ui, name: &str, token: Option<String>) -> Result<()> {
    let path = config::path()?;
    let url = Config::load(&path)?.select(Some(name))?.fqdn.clone();
    let (token, version, team) = match token {
        Some(token) if token != "-" || !ui.can_prompt() => {
            let token = if token == "-" {
                read_stdin_token()?
            } else {
                token
            };
            check_token_text(&token)?;
            let check = (url.clone(), token.clone());
            let (version, team) = ui.check("Checking the token…", move || {
                verify_token(&check.0, &check.1)
            })?;
            (token, version, team)
        }
        _ => Session::start(ui)?.ask(&token_field(ui, &url, None))?,
    };
    let cfg = Config::edit(
        &path,
        name,
        config::Edit {
            name: None,
            url: None,
            token: Some(token),
            checked_at: Some(url),
        },
    )?;
    let version = version.trim_start_matches('v');
    if ui.json() {
        config::print(ui, &[cfg.select(Some(name))?.into()], true);
    } else if ui.rich() {
        ui.celebrate(&format!("{name} has a new token."));
    } else {
        let team = team.map(|team| format!(", {team}")).unwrap_or_default();
        outln!("Token updated for context {name} (Coolify {version}{team})");
    }
    Ok(())
}

/// Checks that a context works: the address answers and the token is
/// accepted.
pub fn verify(client: api::Client, label: &str, ui: Ui) -> Result<()> {
    let (version, team) = ui.check(&format!("Checking {label}…"), move || {
        Ok((client.version()?, client.team()?))
    })?;
    let version = version.trim_start_matches('v');
    crate::versions::warn_if_too_old(ui, label, version);
    if ui.json() {
        outln!(
            "{}",
            serde_json::json!({ "context": label, "version": version, "team": team })
        );
    } else if ui.rich() {
        let token = team.as_deref().map_or_else(
            || "Token works".to_owned(),
            |team| format!("Token works · {team}"),
        );
        ui.lines(&ui::checklist(
            ui,
            "Connected.",
            &[format!("Found Coolify {version} at {label}"), token],
        ));
    } else {
        let team = team.map(|team| format!(", {team}")).unwrap_or_default();
        outln!("{label} works (Coolify {version}{team})");
    }
    Ok(())
}

/// Prints the Coolify version of an instance.
pub fn version(client: api::Client, label: &str, ui: Ui) -> Result<()> {
    let version = ui.check(&format!("Asking {label} for its version…"), move || {
        client.version()
    })?;
    let version = version.trim_start_matches('v');
    if ui.json() {
        outln!("{}", serde_json::json!({ "version": version }));
    } else {
        outln!("{version}");
    }
    Ok(())
}

/// What `context add` did, for the checklist.
fn done_items(host: &str, version: &str, team: Option<&str>, name: &str) -> Vec<String> {
    vec![
        format!("Found Coolify {version} at {host}"),
        team.map_or_else(
            || "Token works".to_owned(),
            |team| format!("Token works · {team}"),
        ),
        format!("Saved as {name} · now active"),
    ]
}

/// The plain-mode result: `Context example added (Coolify 4.0.0, Root Team)`.
fn added_line(name: &str, version: &str, team: Option<&str>) -> String {
    match team {
        Some(team) => format!("Context {name} added (Coolify {version}, {team})"),
        None => format!("Context {name} added (Coolify {version})"),
    }
}

fn names(path: &Path) -> Result<Vec<String>> {
    Ok(match path.try_exists() {
        Ok(true) => Config::load(path)?
            .instances()
            .iter()
            .map(|r| r.name.clone())
            .collect(),
        _ => Vec::new(),
    })
}

/// Accepts a bare host by adding `https://`, and drops a trailing slash
/// and a pasted API path (`/api/v1`): the address is the dashboard's.
pub fn normalize_url(input: &str, insecure: bool) -> Result<String> {
    let input = input.trim();
    if input.is_empty() {
        return Err(Error::config("Type the address of your Coolify dashboard."));
    }
    let url = if input.contains("://") {
        input.to_owned()
    } else {
        format!("https://{input}")
    };
    let url = url.trim_end_matches('/');
    let url = url
        .strip_suffix("/api/v1")
        .or_else(|| url.strip_suffix("/api"))
        .unwrap_or(url);
    let url = url.trim_end_matches('/').to_owned();
    config::check_url(&url)?;
    api::check_transport(&url, insecure)?;
    Ok(url)
}

fn host_name(url: &str) -> String {
    url.parse::<Uri>()
        .ok()
        .and_then(|u| u.host().map(str::to_owned))
        .unwrap_or_default()
}

/// The suggested name: the first label of the host that is not `coolify`,
/// `www`, or `app` (`coolify.example.com` becomes `example`), with `-2`,
/// `-3`, ... when the name is taken.
pub fn default_name(host: &str, taken: &[String]) -> String {
    let host = host.trim_matches(['[', ']']).to_ascii_lowercase();
    let base = if let Ok(ip) = host.parse::<IpAddr>() {
        if ip.is_loopback() {
            "local".to_owned()
        } else {
            // `fd00::1` becomes `fd00--1`; a name never starts with a dash.
            host.replace(['.', ':'], "-").trim_matches('-').to_owned()
        }
    } else {
        host.split('.')
            .find(|label| !label.is_empty() && !matches!(*label, "coolify" | "www" | "app"))
            .unwrap_or("coolify")
            .to_owned()
    };
    if !taken.contains(&base) {
        return base;
    }
    // Among taken.len() + 1 numbers, at least one is free.
    (2..)
        .take(taken.len() + 1)
        .map(|n| format!("{base}-{n}"))
        .find(|name| !taken.contains(name))
        .expect("there is always a free number")
}

fn check_new_name(name: &str, taken: &[String]) -> Result<()> {
    if config::check_name(name).is_err() {
        return Err(Error::config("Give it a name."));
    }
    // `--context -x` and `context use -x` would read the name as a flag.
    if name.starts_with('-') {
        return Err(Error::config("A name can't start with a dash.")
            .hint("Commands would read it as an option."));
    }
    if taken.iter().any(|n| n == name) {
        return Err(
            Error::config(format!("You already have one called {name}."))
                .hint("Pick another name."),
        );
    }
    Ok(())
}

fn check_token_text(token: &str) -> Result<()> {
    if token.is_empty() {
        return Err(Error::config("The token is empty.")
            .hint("Give it with --token -, from stdin, or type it at the prompt."));
    }
    if !token.bytes().all(|b| b.is_ascii_graphic()) {
        return Err(Error::config("That doesn't look like an API token."));
    }
    Ok(())
}

/// Checks the token and reads the Coolify version and, if the token may
/// read it, the team name. `url` comes from [`normalize_url`], which
/// already checked the transport.
fn verify_token(url: &str, token: &str) -> Result<(String, Option<String>)> {
    let client = api::Client::new(url, Some(token), true)?;
    let version = client.version()?;
    let team = client.team()?;
    Ok((version, team))
}

fn read_stdin_token() -> Result<String> {
    Ok(crate::resource::read_text("-", TOKEN_LIMIT)?
        .trim()
        .to_owned())
}

#[cfg(test)]
mod tests {
    use super::{added_line, default_name, done_items, normalize_url};

    #[test]
    fn names_come_from_the_host() {
        let none: Vec<String> = Vec::new();
        assert_eq!(default_name("coolify.example.com", &none), "example");
        assert_eq!(default_name("www.acme.io", &none), "acme");
        assert_eq!(default_name("app.coolify.example.com", &none), "example");
        assert_eq!(default_name("Panel.Example.COM", &none), "panel");
        assert_eq!(default_name("localhost", &none), "localhost");
        assert_eq!(default_name("10.0.0.5", &none), "10-0-0-5");
        assert_eq!(default_name("[::1]", &none), "local");
        assert_eq!(default_name("127.0.0.1", &none), "local");
        assert_eq!(default_name("[fd00::1]", &none), "fd00--1");
        assert_eq!(default_name("coolify", &none), "coolify");
    }

    #[test]
    fn taken_names_get_a_number() {
        let taken = vec!["example".to_owned(), "example-2".to_owned()];
        assert_eq!(default_name("coolify.example.com", &taken), "example-3");
        assert_eq!(default_name("www.other.com", &taken), "other");
    }

    #[test]
    fn bare_hosts_get_https() {
        assert_eq!(
            normalize_url(" coolify.example.com/ ", false).unwrap(),
            "https://coolify.example.com"
        );
        assert_eq!(
            normalize_url("http://localhost:8000", false).unwrap(),
            "http://localhost:8000"
        );
        assert_eq!(
            normalize_url("http://coolify.example.com", false)
                .unwrap_err()
                .message(),
            "Plain HTTP only works for localhost without --insecure."
        );
        assert_eq!(
            normalize_url("http://203.0.113.7:8000", true).unwrap(),
            "http://203.0.113.7:8000"
        );
        assert!(normalize_url("", true).is_err());
        assert!(normalize_url("https://user@x.example", true).is_err());
    }

    #[test]
    fn result_lines() {
        assert_eq!(
            done_items("coolify.example.com", "4.0.0", Some("Root Team"), "example"),
            [
                "Found Coolify 4.0.0 at coolify.example.com",
                "Token works · Root Team",
                "Saved as example · now active",
            ]
        );
        assert_eq!(done_items("h", "4.0.0", None, "x")[1], "Token works");
        assert_eq!(
            added_line("example", "4.0.0", Some("Root Team")),
            "Context example added (Coolify 4.0.0, Root Team)"
        );
    }
}

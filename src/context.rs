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
use std::{io::Read, net::IpAddr, path::Path, sync::Arc};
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

pub fn list(ui: Ui, json: bool) -> Result<()> {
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
    config::print(ui, &rows, json);
    Ok(())
}

pub fn get(ui: Ui, json: bool, name: &str) -> Result<()> {
    let cfg = Config::load(&config::path()?)?;
    let row = cfg.select(Some(name))?;
    if ui.rich() {
        ui.say(Face::Idle, &row.name);
        ui.note(&row.fqdn);
        ui.note(if row.default { "Active" } else { "Not active" });
        return Ok(());
    }
    config::print(ui, &[row.into()], json);
    Ok(())
}

/// Makes a context the active one. Without a name, asks which one.
pub fn switch(ui: Ui, json: bool, name: Option<String>) -> Result<()> {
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
        config::print(ui, &[cfg.select(Some(&name))?.into()], json);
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
pub fn add(ui: Ui, json: bool, args: AddArgs) -> Result<()> {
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
    let (Some(url), Some(token), Some(name)) = (args.url, token, args.name) else {
        return Err(Error::config(
            "`context add` needs --url, --token, and --name here.",
        ));
    };
    // Check what needs no network first, so a typo fails fast.
    let url = normalize_url(&url, args.insecure)?;
    check_token_text(&token)?;
    let name = name.trim().to_owned();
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
    if json {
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
    if plain {
        warn_unencrypted(ui);
    }
    Ok(())
}

/// A reminder after saving a plain-HTTP address for a remote host.
fn warn_unencrypted(ui: Ui) {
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

    let arrow = if ui.unicode() { "↗" } else { "->" };
    let token_url = url.clone();
    let (token, version, team) = session.ask(&Field {
        label: "token",
        question: "Paste an API token".to_owned(),
        link: Some((
            format!("{url}/security/api-tokens"),
            format!("{host}/security/api-tokens {arrow}"),
        )),
        placeholder: None,
        initial: token,
        mask: true,
        checking: Some(Box::new(|_: &str| "Checking the token…".to_owned())),
        check: Arc::new(move |input: String| {
            check_token_text(&input)?;
            let (version, team) = verify_token(&token_url, &input)?;
            Ok((input, version, team))
        }),
        reaction: Some(Box::new(
            |(_, _, team): &(String, String, Option<String>)| {
                let message = team.as_ref().map_or_else(
                    || "Token works.".to_owned(),
                    |team| format!("Token works. You're in {team}."),
                );
                (Face::Happy, message)
            },
        )),
    })?;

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
    if plain {
        warn_unencrypted(ui);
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

/// Accepts a bare host by adding `https://`, and drops a trailing slash.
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
        return Err(Error::config("Paste a token first."));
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
    let mut token = String::new();
    std::io::stdin()
        .take(TOKEN_LIMIT + 1)
        .read_to_string(&mut token)
        .map_err(|e| Error::config("Couldn't read the token from stdin.").cause(e.to_string()))?;
    if token.len() as u64 > TOKEN_LIMIT {
        return Err(Error::config("The token on stdin is too long."));
    }
    Ok(token.trim().to_owned())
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

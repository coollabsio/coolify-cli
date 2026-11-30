//! `coolify context`: saved Coolify instances.

use crate::{
    api,
    config::{self, Config, Instance},
    error::{Error, Result},
    ui::{self, Ui},
};
use std::{env, io::Read, path::Path};

/// The longest token that `--token-stdin` accepts.
const TOKEN_LIMIT: u64 = 4096;

pub struct AddArgs {
    pub name: Option<String>,
    pub url: Option<String>,
    pub token_stdin: bool,
    pub default: bool,
    pub no_verify: bool,
}

pub fn list(ui: Ui, json: bool) -> Result<()> {
    let cfg = Config::load(&config::path()?)?;
    let rows: Vec<_> = cfg.instances().iter().map(Into::into).collect();
    if ui.rich() {
        ui.header(&format!("{} saved contexts", rows.len()));
    }
    config::print(ui, &rows, json);
    if ui.rich() {
        eprintln!();
    }
    Ok(())
}

pub fn get(ui: Ui, json: bool, name: &str) -> Result<()> {
    let cfg = Config::load(&config::path()?)?;
    let row = cfg.select(Some(name))?;
    if ui.rich() {
        ui.header(&format!("Context {name}"));
        ui.card(
            &row.name,
            &[
                ("URL", row.fqdn.clone()),
                ("Default", if row.default { "yes" } else { "no" }.into()),
            ],
        );
        eprintln!();
        return Ok(());
    }
    config::print(ui, &[row.into()], json);
    Ok(())
}

/// Makes a context the default. Without a name, asks which one.
pub fn switch(ui: Ui, json: bool, name: Option<String>) -> Result<()> {
    let path = config::path()?;
    if ui.rich() || name.is_none() {
        ui.header("Set the default context");
    }
    let name = if let Some(name) = name {
        name
    } else {
        pick(&path)?
    };
    let cfg = Config::switch(&path, &name)?;
    if ui.rich() {
        ui.success(&format!("Default context is now {name}"));
    } else {
        config::print(ui, &[cfg.select(Some(&name))?.into()], json);
    }
    Ok(())
}

fn pick(path: &Path) -> Result<String> {
    let cfg = Config::load(path)?;
    if cfg.instances().is_empty() {
        return Err(
            Error::config("there are no saved contexts").hint("Add one with: coolify context add")
        );
    }
    let mut select = cliclack::select(ui::ask("use", "Which context should be the default?"));
    for row in cfg.instances() {
        select = select.item(row.name.clone(), &row.name, &row.fqdn);
    }
    if let Some(current) = cfg.instances().iter().find(|r| r.default) {
        select = select.initial_value(current.name.clone());
    }
    ui::answer(select.interact())
}

/// Saves a new context. Values that are not given as arguments are asked
/// for at a terminal; `main` makes sure that they are given otherwise.
pub fn add(ui: Ui, json: bool, args: AddArgs) -> Result<()> {
    let path = config::path()?;
    let existing = match path.try_exists() {
        Ok(true) => Some(Config::load(&path)?),
        _ => None,
    };
    let rows = existing.as_ref().map_or(&[][..], Config::instances);
    let names: Vec<String> = rows.iter().map(|r| r.name.clone()).collect();
    let has_default = rows.iter().any(|r| r.default);
    let env_token = env::var("COOLIFY_TOKEN")
        .ok()
        .filter(|t| !t.trim().is_empty());
    let token_given = args.token_stdin || env_token.is_some();
    let guided = ui.interactive() && (args.name.is_none() || args.url.is_none() || !token_given);
    if guided || ui.rich() {
        ui.header(&format!("v{} · Add a context", env!("CARGO_PKG_VERSION")));
    }

    let name = match args.name {
        Some(name) => name,
        None => ask_name(names)?,
    };
    let name = name.trim().to_owned();
    let url = match args.url {
        Some(url) => url,
        None => ask_url()?,
    };
    let url = url.trim().trim_end_matches('/').to_owned();
    config::check_url(&url)?;
    api::check_transport(&url)?;
    let token = read_token(args.token_stdin, env_token, guided)?;
    let make_default = args.default
        || (guided
            && has_default
            && ui::answer(
                cliclack::confirm(ui::ask("default", "Make it the default context?"))
                    .initial_value(false)
                    .interact(),
            )?);
    let version = if args.no_verify {
        None
    } else {
        Some(verify(ui.rich() || guided, &url, &token)?)
    };

    let cfg = Config::add(&path, Instance::new(name.clone(), url, token), make_default)?;
    let row = cfg.select(Some(&name))?;
    if !ui.rich() {
        config::print(ui, &[row.into()], json);
        return Ok(());
    }
    eprintln!();
    let mut rows = vec![("URL", row.fqdn.clone())];
    rows.push((
        "Coolify",
        version.unwrap_or_else(|| "not checked (--no-verify)".into()),
    ));
    rows.push(("Default", if row.default { "yes" } else { "no" }.into()));
    ui.card(&format!("Saved {name}"), &rows);
    ui.next(
        if row.default {
            "coolify project list".into()
        } else {
            format!("coolify project list --context {name}")
        }
        .as_str(),
    );
    Ok(())
}

fn ask_name(taken: Vec<String>) -> Result<String> {
    ui::answer(
        cliclack::input(ui::ask("name", "What should we call this instance?"))
            .placeholder("production")
            .validate(move |name: &String| {
                let name = name.trim();
                if config::check_name(name).is_err() {
                    Err("Enter a name.")
                } else if taken.iter().any(|n| n == name) {
                    Err("A context with this name already exists.")
                } else {
                    Ok(())
                }
            })
            .interact(),
    )
}

fn ask_url() -> Result<String> {
    ui::answer(
        cliclack::input(ui::ask("url", "Where does Coolify run?"))
            .placeholder("https://coolify.example.com")
            .validate(|url: &String| {
                let url = url.trim().trim_end_matches('/');
                config::check_url(url)
                    .and_then(|()| api::check_transport(url))
                    .map(|_| ())
                    .map_err(|e| e.next_step().unwrap_or(e.message()).to_owned())
            })
            .interact(),
    )
}

/// Order: `--token-stdin`, then `COOLIFY_TOKEN`, then a hidden prompt.
fn read_token(stdin: bool, env_token: Option<String>, guided: bool) -> Result<String> {
    let token = if stdin {
        let mut token = String::new();
        std::io::stdin()
            .take(TOKEN_LIMIT + 1)
            .read_to_string(&mut token)
            .map_err(|e| Error::config(format!("cannot read the token from stdin: {e}")))?;
        if token.len() as u64 > TOKEN_LIMIT {
            return Err(Error::config("the token on stdin is too long"));
        }
        token
    } else if let Some(token) = env_token {
        if guided {
            ui::answer(cliclack::log::info("Using the token from COOLIFY_TOKEN."))?;
        }
        token
    } else {
        ui::answer(
            cliclack::password(ui::ask(
                "token",
                "Paste an API token from Keys & Tokens in Coolify",
            ))
            .mask('•')
            .validate(|token: &String| {
                if token.trim().is_empty() {
                    Err("Paste a token from Keys & Tokens in Coolify.")
                } else {
                    Ok(())
                }
            })
            .interact(),
        )?
    };
    let token = token.trim().to_owned();
    if token.is_empty() || !token.bytes().all(|b| b.is_ascii_graphic()) {
        return Err(Error::config(
            "the API token is empty or has invalid characters",
        ));
    }
    Ok(token)
}

/// Checks the token with `GET /version` and returns the Coolify version.
/// At a terminal, a spinner turns into a check line.
fn verify(styled: bool, url: &str, token: &str) -> Result<String> {
    let client = api::Client::new(url, Some(token))?;
    let check = || {
        api::health(url)?;
        let version = client.version()?;
        client.team()?;
        Ok(version)
    };
    if !styled {
        return check();
    }
    let spinner = cliclack::spinner();
    spinner.start("Checking the token");
    match check() {
        Ok(version) => {
            spinner.stop(format!("Connected to Coolify {version}"));
            Ok(version)
        }
        Err(error) => {
            // The error badge below shows the message.
            spinner.clear();
            Err(error)
        }
    }
}

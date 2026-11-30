//! `coolify context`: saved Coolify instances.

use crate::{
    api,
    config::{self, Config, Instance},
    error::{Error, Result},
    ui::{self, Ui},
};
use console::style;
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
    config::print(ui, &rows, json);
    Ok(())
}

pub fn get(ui: Ui, json: bool, name: &str) -> Result<()> {
    let cfg = Config::load(&config::path()?)?;
    config::print(ui, &[cfg.select(Some(name))?.into()], json);
    Ok(())
}

/// Makes a context the default. Without a name, asks which one.
pub fn switch(ui: Ui, json: bool, name: Option<String>) -> Result<()> {
    let path = config::path()?;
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
    let mut select = cliclack::select("Default context");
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
    if guided {
        ui::answer(cliclack::intro(
            style(" Add a Coolify context ").black().on_cyan(),
        ))?;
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
                cliclack::confirm("Make it the default context?")
                    .initial_value(false)
                    .interact(),
            )?);
    let version = if args.no_verify {
        None
    } else {
        Some(verify(ui, guided, &url, &token)?)
    };

    let cfg = Config::add(&path, Instance::new(name.clone(), url, token), make_default)?;
    let row = cfg.select(Some(&name))?;
    let mut done = format!("Added context {name}");
    if row.default {
        done.push_str(" (default)");
    }
    match (version, guided) {
        (_, true) => ui::answer(cliclack::outro(done))?,
        (Some(version), false) if ui.rich() => ui.success(&format!("{done}, Coolify {version}")),
        (None, false) if ui.rich() => ui.success(&done),
        _ => config::print(ui, &[row.into()], json),
    }
    Ok(())
}

fn ask_name(taken: Vec<String>) -> Result<String> {
    ui::answer(
        cliclack::input("Name")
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
        cliclack::input("Coolify URL")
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
            cliclack::password("API token")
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
fn verify(ui: Ui, guided: bool, url: &str, token: &str) -> Result<String> {
    let client = api::Client::new(url, Some(token))?;
    if !guided {
        return ui.spin("Checking the token", || client.version());
    }
    let spinner = cliclack::spinner();
    spinner.start("Checking the token");
    match client.version() {
        Ok(version) => {
            spinner.stop(format!("Connected to Coolify {version}"));
            Ok(version)
        }
        Err(error) => {
            spinner.error(error.message());
            Err(error)
        }
    }
}

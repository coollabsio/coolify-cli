mod config;
mod project;

use std::{env, process::ExitCode};

const VERSION: &str = env!("CARGO_PKG_VERSION");
const HELP: &str = "\
Usage: coolify <command>

Commands:
  context list|get|use       Manage local Coolify contexts
  project list               List projects on a Coolify instance
  version [--format json]    Print the CLI version
  help                       Show this help

Options:
  -h, --help                 Show help
  -V, --version              Print the CLI version";

fn main() -> ExitCode {
    let Ok(args) = env::args_os()
        .skip(1)
        .map(|arg| arg.into_string())
        .collect::<Result<Vec<_>, _>>()
    else {
        eprintln!("error: command arguments must be valid Unicode");
        return ExitCode::from(2);
    };
    let mut positional = Vec::new();
    let mut args = args.iter().map(String::as_str);
    let mut format = None;
    let mut context = None;
    while let Some(word) = args.next() {
        match word {
            "--format" if format.is_none() => match args.next() {
                Some(value @ ("json" | "table")) => format = Some(value),
                _ => return usage(),
            },
            "--context" if context.is_none() => match args.next() {
                Some(name) if !name.starts_with('-') => context = Some(name),
                _ => return usage(),
            },
            "--format" | "--context" => return usage(),
            other => positional.push(other),
        }
    }
    let json = format == Some("json");
    let words = positional.as_slice();
    if let [group @ ("context" | "project"), command, "-h" | "--help"] = words {
        return basic(&["help", group, command], false);
    }
    if context.is_some() && words != ["project", "list"] {
        return usage();
    }
    let result = match words {
        ["context", "list"] => config::path()
            .and_then(|p| config::Config::load(&p))
            .map(|cfg| {
                let rows: Vec<_> = cfg.rows().iter().map(config::summary).collect();
                config::print_rows(&rows, json);
            }),
        ["context", "get", name] => config::path()
            .and_then(|p| config::Config::load(&p))
            .and_then(|cfg| {
                let row = config::summary(cfg.select(Some(name))?);
                config::print_rows(&[row], json);
                Ok(())
            }),
        ["context", "use", name] => config::path()
            .and_then(|p| config::Config::switch(&p, name))
            .map(|row| config::print_rows(&[row], json)),
        ["project", "list"] => config::path()
            .and_then(|p| config::Config::load(&p))
            .and_then(|cfg| project::list(&cfg, context, json)),
        _ => return basic(words, json),
    };
    if let Err(error) = result {
        eprintln!("error: {error}");
        return ExitCode::FAILURE;
    }
    ExitCode::SUCCESS
}

fn usage() -> ExitCode {
    eprintln!("error: invalid command or arguments. Run 'coolify help' for usage.");
    ExitCode::from(2)
}

fn basic(words: &[&str], json: bool) -> ExitCode {
    match words {
        ["help", "context", "list"] => {
            println!("Usage: coolify context list [--format table|json]")
        }
        ["help", "context", cmd @ ("get" | "use")] => {
            println!("Usage: coolify context {cmd} <name> [--format table|json]")
        }
        ["help", "context"] | ["context"] | ["context", "--help" | "-h"] => {
            println!("Usage: coolify context list | get <name> | use <name> [--format table|json]")
        }
        ["help", "project", "list"]
        | ["help", "project"]
        | ["project"]
        | ["project", "--help" | "-h"] => {
            println!("Usage: coolify project list [--context <name>] [--format table|json]")
        }
        ["version" | "-V" | "--version"] if json => println!(r#"{{"version":"{VERSION}"}}"#),
        [] | ["help" | "-h" | "--help"] => println!("{HELP}"),
        ["version" | "-V" | "--version"] => println!("{VERSION}"),
        ["help", "version"] | ["version", "--help" | "-h"] => {
            println!("Usage: coolify version [--format json]")
        }
        _ => return usage(),
    }
    ExitCode::SUCCESS
}

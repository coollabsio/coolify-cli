mod api;
mod config;
mod error;
mod project;
mod ui;

use clap::{Args, CommandFactory, Parser, Subcommand, ValueEnum};
use std::{env, io, process::ExitCode};

const VERSION: &str = env!("CARGO_PKG_VERSION");

/// Command-line interface for Coolify.
#[derive(Parser)]
#[command(name = "coolify", version, propagate_version = true)]
struct Cli {
    /// Output format.
    #[arg(long, global = true, value_enum, default_value_t = Format::Table)]
    format: Format,
    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(Clone, Copy, PartialEq, Eq, ValueEnum)]
enum Format {
    Table,
    Json,
}

#[derive(Subcommand)]
enum Command {
    /// Manage local Coolify contexts.
    #[command(subcommand)]
    Context(ContextCommand),
    /// Manage projects on a Coolify instance.
    #[command(subcommand)]
    Project(ProjectCommand),
    /// Print the CLI version.
    Version,
    /// Print a shell completion script.
    Completion {
        /// Shell to generate the script for.
        shell: clap_complete::Shell,
    },
}

#[derive(Subcommand)]
enum ContextCommand {
    /// List saved contexts.
    List,
    /// Show one context.
    Get {
        /// Context name.
        name: String,
    },
    /// Make a context the default.
    Use {
        /// Context name.
        name: String,
    },
}

#[derive(Subcommand)]
enum ProjectCommand {
    /// List projects.
    List(ApiArgs),
}

#[derive(Args)]
struct ApiArgs {
    /// Use this saved context instead of `COOLIFY_URL` and `COOLIFY_TOKEN` or
    /// the default context.
    #[arg(long)]
    context: Option<String>,
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    let json = cli.format == Format::Json;
    let ui = ui::Ui::new(json);
    let Some(command) = cli.command else {
        // A bare `coolify` shows help and succeeds, like `coolify --help`.
        Cli::command().print_help().ok();
        return ExitCode::SUCCESS;
    };
    let result = match command {
        Command::Version if json => {
            println!(r#"{{"version":"{VERSION}"}}"#);
            Ok(())
        }
        Command::Version => {
            println!("{VERSION}");
            Ok(())
        }
        Command::Completion { shell } => {
            clap_complete::generate(shell, &mut Cli::command(), "coolify", &mut io::stdout());
            Ok(())
        }
        Command::Context(command) => context(command, ui, json),
        Command::Project(ProjectCommand::List(api)) => {
            client(&api, ui).and_then(|client| project::list(&client, ui, json))
        }
    };
    if let Err(error) = result {
        ui.error(&error);
        return ExitCode::from(error.exit_code());
    }
    ExitCode::SUCCESS
}

/// Builds an API client and names its instance. Precedence: `--context`,
/// then `COOLIFY_URL` with `COOLIFY_TOKEN`, then the default context.
fn client(args: &ApiArgs, ui: ui::Ui) -> error::Result<api::Client> {
    if args.context.is_none() {
        let var = |name| env::var(name).ok().filter(|v: &String| !v.is_empty());
        match (var("COOLIFY_URL"), var("COOLIFY_TOKEN")) {
            (Some(url), Some(token)) => {
                config::check_url(&url)?;
                let client = api::Client::new(&url, Some(&token))?;
                ui.instance("COOLIFY_URL", &url);
                return Ok(client);
            }
            (None, None) => {}
            _ => {
                return Err(error::Error::config(
                    "set both COOLIFY_URL and COOLIFY_TOKEN, or neither",
                ));
            }
        }
    }
    let cfg = config::Config::load(&config::path()?)?;
    let row = cfg.select(args.context.as_deref())?;
    let client = api::Client::new(&row.fqdn, row.token.as_deref())?;
    ui.instance(&row.name, &row.fqdn);
    Ok(client)
}

fn context(command: ContextCommand, ui: ui::Ui, json: bool) -> error::Result<()> {
    let path = config::path()?;
    match command {
        ContextCommand::List => {
            let cfg = config::Config::load(&path)?;
            let rows: Vec<_> = cfg.instances().iter().map(Into::into).collect();
            config::print(ui, &rows, json);
        }
        ContextCommand::Get { name } => {
            let cfg = config::Config::load(&path)?;
            config::print(ui, &[cfg.select(Some(&name))?.into()], json);
        }
        ContextCommand::Use { name } => {
            let cfg = config::Config::switch(&path, &name)?;
            if ui.rich() {
                ui.success(&format!("Default context is now {name}"));
            } else {
                config::print(ui, &[cfg.select(Some(&name))?.into()], json);
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    #[test]
    fn command_definition_is_valid() {
        use clap::CommandFactory;
        super::Cli::command().debug_assert();
    }
}

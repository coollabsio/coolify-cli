mod api;
mod config;
mod error;
mod project;

use clap::{Args, CommandFactory, Parser, Subcommand, ValueEnum};
use std::{io, process::ExitCode};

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
    /// Use this context instead of the default context.
    #[arg(long)]
    context: Option<String>,
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    let json = cli.format == Format::Json;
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
        Command::Context(ContextCommand::List) => config::path()
            .and_then(|p| config::Config::load(&p))
            .map(|cfg| {
                let rows: Vec<_> = cfg.rows().iter().map(config::summary).collect();
                config::print_rows(&rows, json);
            }),
        Command::Context(ContextCommand::Get { name }) => config::path()
            .and_then(|p| config::Config::load(&p))
            .and_then(|cfg| {
                let row = config::summary(cfg.select(Some(&name))?);
                config::print_rows(&[row], json);
                Ok(())
            }),
        Command::Context(ContextCommand::Use { name }) => config::path()
            .and_then(|p| config::Config::switch(&p, &name))
            .map(|row| config::print_rows(&[row], json)),
        Command::Project(ProjectCommand::List(api)) => {
            client(&api).and_then(|client| project::list(&client, json))
        }
    };
    if let Err(error) = result {
        if json {
            eprintln!("{}", error.to_json());
        } else {
            eprintln!("error: {error}");
        }
        return ExitCode::from(error.exit_code());
    }
    ExitCode::SUCCESS
}

/// Builds an API client for the selected or default context.
fn client(args: &ApiArgs) -> error::Result<api::Client> {
    let cfg = config::Config::load(&config::path()?)?;
    let row = cfg.select(args.context.as_deref())?;
    let url = row["fqdn"].as_str().expect("validated on load");
    api::Client::new(url, row["token"].as_str())
}

#[cfg(test)]
mod tests {
    #[test]
    fn command_definition_is_valid() {
        use clap::CommandFactory;
        super::Cli::command().debug_assert();
    }
}

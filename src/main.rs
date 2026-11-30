mod api;
mod config;
mod context;
mod error;
mod project;
mod theme;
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
    /// Show the raw cause of errors.
    #[arg(long, short, global = true)]
    verbose: bool,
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
    /// Make a context the default. Without a name, choose from a list.
    Use {
        /// Context name.
        name: Option<String>,
    },
    /// Save a Coolify instance as a context. Asks for missing values at a
    /// terminal.
    #[command(after_help = "\
The token is never a command-line argument, so it stays out of shell
history and process lists. Without --token-stdin, the CLI reads
COOLIFY_TOKEN, or asks for it at a terminal.

Examples:
  coolify context add
  coolify context add production --url https://coolify.example.com
  printf '%s' \"$TOKEN\" | coolify context add ci --url https://coolify.example.com --token-stdin")]
    Add {
        /// Context name.
        name: Option<String>,
        /// Coolify URL, for example `https://coolify.example.com`.
        #[arg(long)]
        url: Option<String>,
        /// Read the API token from stdin.
        #[arg(long)]
        token_stdin: bool,
        /// Make the new context the default.
        #[arg(long)]
        default: bool,
        /// Save without checking the token against the API.
        #[arg(long)]
        no_verify: bool,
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
    let ui = ui::Ui::new(json, cli.verbose);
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
        Command::Version if ui.rich() => {
            ui.header(&format!(
                "v{VERSION} · {}/{}",
                std::env::consts::OS,
                std::env::consts::ARCH
            ));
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
                ui.header(&format!("COOLIFY_URL · {url}"));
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
    ui.header(&format!("{} · {}", row.name, row.fqdn));
    Ok(client)
}

fn context(command: ContextCommand, ui: ui::Ui, json: bool) -> error::Result<()> {
    match command {
        ContextCommand::List => context::list(ui, json),
        ContextCommand::Get { name } => context::get(ui, json, &name),
        ContextCommand::Use { name } => {
            if name.is_none() && !ui.interactive() {
                missing("context use", "<NAME>", "a context name");
            }
            context::switch(ui, json, name)
        }
        ContextCommand::Add {
            name,
            url,
            token_stdin,
            default,
            no_verify,
        } => {
            if !ui.interactive() {
                if name.is_none() {
                    missing("context add", "<NAME>", "a context name");
                }
                if url.is_none() {
                    missing("context add", "--url <URL>", "the Coolify URL");
                }
                let env_token = env::var("COOLIFY_TOKEN").is_ok_and(|t| !t.trim().is_empty());
                if !token_stdin && !env_token {
                    missing(
                        "context add",
                        "--token-stdin",
                        "a token (pipe it to --token-stdin or set COOLIFY_TOKEN)",
                    );
                }
            }
            context::add(
                ui,
                json,
                context::AddArgs {
                    name,
                    url,
                    token_stdin,
                    default,
                    no_verify,
                },
            )
        }
    }
}

/// Without a terminal there is nobody to ask, so a missing value is a usage
/// error (exit code 2) instead of a prompt that waits forever.
fn missing(command: &str, arg: &str, what: &str) -> ! {
    Cli::command()
        .error(
            clap::error::ErrorKind::MissingRequiredArgument,
            format!("`coolify {command}` needs {what} ({arg}) when it cannot ask for it"),
        )
        .exit()
}

#[cfg(test)]
mod tests {
    #[test]
    fn command_definition_is_valid() {
        use clap::CommandFactory;
        super::Cli::command().debug_assert();
    }
}

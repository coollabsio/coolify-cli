use std::{env, process::ExitCode};

const VERSION: &str = env!("CARGO_PKG_VERSION");
const HELP: &str = "\
Usage: coolify <command>

Commands:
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
    let words: Vec<_> = args.iter().map(String::as_str).collect();
    match words.as_slice() {
        [] | ["help" | "-h" | "--help"] => println!("{HELP}"),
        ["version" | "-V" | "--version"] => println!("{VERSION}"),
        ["version", "--format", "json"] => println!(r#"{{"version":"{VERSION}"}}"#),
        ["help", "version"] | ["version", "--help" | "-h"] => {
            println!("Usage: coolify version [--format json]")
        }
        _ => {
            eprintln!("error: invalid command or arguments. Run 'coolify help' for usage.");
            return ExitCode::from(2);
        }
    }
    ExitCode::SUCCESS
}

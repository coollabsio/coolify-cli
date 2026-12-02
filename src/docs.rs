//! `coolify docs`: man pages, Markdown pages, and `llms.txt` for AI agents,
//! all made from the command definitions, so they can't go out of date.

use crate::error::{Error, Result};
use clap::{Arg, Command, Subcommand};
use std::{fmt::Write as _, fs, path::Path};

#[derive(Subcommand)]
pub enum Docs {
    /// Write a man page for every command.
    Man {
        #[arg(long, default_value = "man")]
        output_dir: String,
    },
    /// Write a Markdown page for every command.
    #[command(alias = "md")]
    Markdown {
        #[arg(long, default_value = "docs")]
        output_dir: String,
    },
    /// Write llms.txt (rules and an overview) and llms-full.txt (every
    /// command and flag) for AI agents.
    Llms {
        #[arg(long, default_value = "llms.txt")]
        output: String,
        #[arg(long, default_value = "llms-full.txt")]
        full_output: String,
    },
}

/// One command of the tree, with its full name (`coolify app create`).
struct Page<'a> {
    name: String,
    command: &'a Command,
}

/// Every visible command, parents before children.
fn pages(root: &Command) -> Vec<Page<'_>> {
    fn walk<'a>(name: &str, command: &'a Command, out: &mut Vec<Page<'a>>) {
        out.push(Page {
            name: name.to_owned(),
            command,
        });
        for sub in subcommands(command) {
            walk(&format!("{name} {}", sub.get_name()), sub, out);
        }
    }
    let mut out = Vec::new();
    walk("coolify", root, &mut out);
    out
}

/// The visible subcommands of a command, without `help`.
fn subcommands(command: &Command) -> impl Iterator<Item = &Command> {
    command
        .get_subcommands()
        .filter(|s| !s.is_hide_set() && s.get_name() != "help")
}

/// The visible flags and arguments of a command. Global flags show only
/// on the root page.
fn args<'a>(page: &Page<'a>) -> Vec<&'a Arg> {
    let root = page.name == "coolify";
    page.command
        .get_arguments()
        .filter(|a| {
            !a.is_hide_set()
                && (root || !a.is_global_set())
                && !matches!(a.get_id().as_str(), "help" | "version")
        })
        .collect()
}

/// `--name <NAME>`, `-y, --yes`, or `<UUID>`.
fn arg_name(arg: &Arg) -> String {
    let value = arg.get_value_names().map_or_else(
        || format!("<{}>", arg.get_id().as_str().to_uppercase()),
        |names| {
            names
                .iter()
                .map(|n| format!("<{n}>"))
                .collect::<Vec<_>>()
                .join(" ")
        },
    );
    let takes_value = arg.get_num_args().is_some_and(|n| n.takes_values());
    match (arg.get_long(), arg.get_short()) {
        (None, None) => value,
        (long, short) => {
            let mut name = String::new();
            if let Some(short) = short {
                let _ = write!(name, "-{short}");
                if long.is_some() {
                    name.push_str(", ");
                }
            }
            if let Some(long) = long {
                let _ = write!(name, "--{long}");
            }
            // A value that must follow `=` and may be left out, as clap's
            // own help shows it: `--automatic-dns[=<BOOL>]`.
            let optional = arg.is_require_equals_set()
                && arg.get_num_args().is_some_and(|n| n.min_values() == 0);
            if optional {
                let _ = write!(name, "[={value}]");
            } else if takes_value {
                let _ = write!(name, " {value}");
            }
            name
        }
    }
}

/// The help of an argument, with its required, default, and possible
/// values.
fn arg_help(arg: &Arg) -> String {
    let mut help = arg.get_help().map(ToString::to_string).unwrap_or_default();
    let mut notes = Vec::new();
    if arg.is_required_set() {
        notes.push("required".to_owned());
    }
    let defaults: Vec<String> = arg
        .get_default_values()
        .iter()
        .map(|v| v.to_string_lossy().into_owned())
        .collect();
    let flag = !arg.get_num_args().is_some_and(|n| n.takes_values());
    if !defaults.is_empty() && !flag {
        notes.push(format!("default: {}", defaults.join(", ")));
    }
    let values: Vec<String> = arg
        .get_possible_values()
        .iter()
        .filter(|v| !v.is_hide_set())
        .map(|v| v.get_name().to_owned())
        .collect();
    if !values.is_empty() && values != ["true", "false"] {
        notes.push(format!("values: {}", values.join(", ")));
    }
    if !notes.is_empty() {
        let _ = write!(help, " ({})", notes.join("; "));
    }
    help.trim().to_owned()
}

fn usage(command: &Command, name: &str) -> String {
    let usage = command.clone().render_usage().to_string();
    let usage = usage.trim_start_matches("Usage: ").trim();
    // A subcommand's usage starts with its own name; show the full path.
    let own = command.get_name();
    match usage.strip_prefix(own) {
        Some(rest) => format!("{name}{rest}"),
        None => usage.to_owned(),
    }
}

fn about(command: &Command) -> String {
    command
        .get_long_about()
        .or_else(|| command.get_about())
        .map(ToString::to_string)
        .unwrap_or_default()
}

/// The Markdown page of a command.
fn markdown(page: &Page) -> String {
    let command = page.command;
    let mut out = format!(
        "## {}\n\n{}\n\n```\n{}\n```\n",
        page.name,
        about(command),
        usage(command, &page.name)
    );
    let args = args(page);
    if !args.is_empty() {
        out.push_str("\n### Options\n\n");
        for arg in args {
            let _ = writeln!(out, "- `{}`: {}", arg_name(arg), arg_help(arg));
        }
    }
    let subs: Vec<&Command> = subcommands(command).collect();
    if !subs.is_empty() {
        out.push_str("\n### Commands\n\n");
        for sub in subs {
            let name = format!("{} {}", page.name, sub.get_name());
            let about = sub.get_about().map(ToString::to_string).unwrap_or_default();
            let _ = writeln!(out, "- [{name}]({}.md): {about}", name.replace(' ', "_"));
        }
    }
    if let Some(after) = command.get_after_help() {
        let _ = write!(out, "\n```\n{}\n```\n", after.to_string().trim());
    }
    out
}

/// Escapes text for roff.
fn roff(text: &str) -> String {
    text.lines()
        .map(|line| {
            let line = line.replace('\\', "\\e").replace('-', "\\-");
            if line.starts_with(['.', '\'']) {
                format!("\\&{line}")
            } else {
                line
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// The man page of a command.
fn man(page: &Page) -> String {
    let command = page.command;
    let title = page.name.replace(' ', "-").to_uppercase();
    let summary = command
        .get_about()
        .map(ToString::to_string)
        .unwrap_or_default();
    let mut out = format!(
        ".TH {title} 1 \"\" \"Coolify CLI {}\" \"Coolify CLI\"\n.SH NAME\n{} \\- {}\n.SH SYNOPSIS\n\\fB{}\\fR\n.SH DESCRIPTION\n{}\n",
        env!("CARGO_PKG_VERSION"),
        roff(&page.name.replace(' ', "-")),
        roff(&summary),
        roff(&usage(command, &page.name)),
        roff(&about(command)),
    );
    let args = args(page);
    if !args.is_empty() {
        out.push_str(".SH OPTIONS\n");
        for arg in args {
            let _ = write!(
                out,
                ".TP\n\\fB{}\\fR\n{}\n",
                roff(&arg_name(arg)),
                roff(&arg_help(arg))
            );
        }
    }
    let subs: Vec<&Command> = subcommands(command).collect();
    if !subs.is_empty() {
        out.push_str(".SH COMMANDS\n");
        for sub in &subs {
            let about = sub.get_about().map(ToString::to_string).unwrap_or_default();
            let _ = write!(
                out,
                ".TP\n\\fB{}\\fR\n{}\n",
                roff(sub.get_name()),
                roff(&about)
            );
        }
    }
    if let Some(after) = command.get_after_help() {
        let _ = write!(
            out,
            ".SH EXAMPLES\n.nf\n{}\n.fi\n",
            roff(after.to_string().trim())
        );
    }
    out
}

/// llms.txt: the rules for agents, and the top-level commands.
pub fn llms(root: &Command) -> String {
    let mut out = String::from(LLMS_HEAD);
    out.push_str("\n## Commands\n\n");
    for sub in subcommands(root) {
        let about = sub.get_about().map(ToString::to_string).unwrap_or_default();
        let _ = writeln!(out, "- `coolify {}`: {about}", sub.get_name());
    }
    out.push_str("\nEvery command and flag: llms-full.txt.\n");
    out
}

/// llms-full.txt: every command with its usage and flags.
pub fn llms_full(root: &Command) -> String {
    let mut out = String::from(
        "# Coolify CLI: every command\n\n> Made by `coolify docs llms` from the command definitions.\n",
    );
    let pages = pages(root);
    // The connection flags are on most commands, so only the root lists
    // them, with the global flags.
    let connection = |a: &&Arg| matches!(a.get_id().as_str(), "context" | "insecure" | "api_token");
    let connection_flags: Vec<&Arg> = pages
        .iter()
        .map(|page| {
            args(page)
                .into_iter()
                .filter(connection)
                .collect::<Vec<_>>()
        })
        .find(|flags| !flags.is_empty())
        .unwrap_or_default();
    for page in &pages {
        let _ = write!(
            out,
            "\n## {}\n\n{}\n\nUsage: {}\n",
            page.name,
            about(page.command),
            usage(page.command, &page.name)
        );
        let mut args: Vec<&Arg> = args(page).into_iter().filter(|a| !connection(a)).collect();
        if page.name == "coolify" {
            args.extend(&connection_flags);
        }
        if !args.is_empty() {
            out.push('\n');
            for arg in args {
                let _ = writeln!(out, "  {}  {}", arg_name(arg), arg_help(arg));
            }
        }
    }
    out
}

const LLMS_HEAD: &str = "# Coolify CLI

> The command-line interface of Coolify, a self-hostable platform for
> applications, databases, and services. This is v2, written in Rust.
> Source: https://github.com/ShadowsWorkshop/coolify-cli-v2

## Rules for agents

- Use `--format json` to read output. Data goes to stdout; errors go to
  stderr as `{\"error\":{\"kind\":\"…\",\"message\":\"…\",\"hint\":\"…\"}}`.
  Argument errors (exit 2) use kind `usage`. A warning is
  `{\"warning\":{…}}` on stderr; the command still worked.
- Exit codes: 0 success, 1 API error, 2 usage, 3 config, 4 token rejected,
  5 not found, 6 network, 130 stopped.
- Resources are named by UUID or by name (`app get shop`); deployments
  by UUID only. Two resources with one name: exit 3 with their UUIDs.
  Teams and Git apps also take numeric IDs.
- A deployment command exits when the deployment is queued. Add `--wait`
  to exit when it ends: 0 finished, 1 failed or cancelled (`--timeout
  SECONDS` caps the wait).
- Without a terminal, nothing asks: a missing value is a usage error, and
  anything that can't be undone needs `--yes`.
- Pass secrets on stdin (`--token -`, `--value -`, `--password-stdin`),
  not as arguments. Secrets in output show as `********` unless `-s`.
- `coolify api PATH` sends any request to the API (like `gh api`), for
  endpoints that have no command.
- A flag shown as `--flag[=<BOOL>]` takes its value only after `=`:
  `--flag` means true, `--flag=false` turns it off.

## Install

- Linux and macOS: `curl -fsSL https://raw.githubusercontent.com/ShadowsWorkshop/coolify-cli-v2/main/scripts/install.sh | sh`
- Windows: `irm https://raw.githubusercontent.com/ShadowsWorkshop/coolify-cli-v2/main/scripts/install.ps1 | iex`

## Connect

- `coolify context add --url URL --token - --name NAME` (token on stdin),
  or set `COOLIFY_URL` and `COOLIFY_TOKEN`.
- `coolify context verify` checks the address and the token.
- Commands that talk to Coolify take `--context NAME` to use another saved
  context, `--token -` to use another token for this command only (first
  line of stdin), and `--insecure` to allow a plain http:// `COOLIFY_URL`.
- Tokens are made in Coolify at `/security/api-tokens`.
";

pub fn run(command: Docs, root: &Command) -> Result<()> {
    let write = |path: &Path, text: &str| {
        if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
            fs::create_dir_all(dir).map_err(|e| {
                Error::config(format!("Couldn't create {}.", dir.display())).cause(e.to_string())
            })?;
        }
        fs::write(path, text).map_err(|e| {
            Error::config(format!("Couldn't write {}.", path.display())).cause(e.to_string())
        })
    };
    match command {
        Docs::Man { output_dir } => {
            let pages = pages(root);
            for page in &pages {
                write(
                    &Path::new(&output_dir).join(format!("{}.1", page.name.replace(' ', "-"))),
                    &man(page),
                )?;
            }
            outln!("Wrote {} man pages to {output_dir}.", pages.len());
        }
        Docs::Markdown { output_dir } => {
            let pages = pages(root);
            for page in &pages {
                write(
                    &Path::new(&output_dir).join(format!("{}.md", page.name.replace(' ', "_"))),
                    &markdown(page),
                )?;
            }
            outln!("Wrote {} Markdown pages to {output_dir}.", pages.len());
        }
        Docs::Llms {
            output,
            full_output,
        } => {
            write(Path::new(&output), &llms(root))?;
            write(Path::new(&full_output), &llms_full(root))?;
            outln!("Wrote {output} and {full_output}.");
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{llms, llms_full, man, markdown, pages, roff};
    use clap::CommandFactory;

    fn root() -> clap::Command {
        let mut root = crate::Cli::command();
        root.build();
        root
    }

    #[test]
    fn every_command_gets_a_page() {
        let root = root();
        let pages = pages(&root);
        assert!(pages.iter().any(|p| p.name == "coolify app create public"));
        assert!(pages.iter().all(|p| !p.name.ends_with(" help")));
        let page = pages
            .iter()
            .find(|p| p.name == "coolify server remove")
            .unwrap();
        let md = markdown(page);
        assert!(md.contains("- `-y, --yes`: Don't ask."), "{md}");
        let man = man(page);
        assert!(man.starts_with(".TH COOLIFY-SERVER-REMOVE 1"), "{man}");
        assert!(man.contains("\\fB\\-y, \\-\\-yes\\fR"), "{man}");
        // A flag whose value must follow `=` shows it that way.
        let page = pages
            .iter()
            .find(|p| p.name == "coolify app update")
            .unwrap();
        let md = markdown(page);
        assert!(md.contains("- `--health-check-enabled[=<BOOL>]`:"), "{md}");
    }

    #[test]
    fn roff_escapes_control_lines() {
        assert_eq!(
            roff(".dot\n'quote\n-flag \\x"),
            "\\&.dot\n\\&'quote\n\\-flag \\ex"
        );
    }

    /// The llms files in the repository match the commands. After a change,
    /// run the tests with `UPDATE_SNAPSHOTS=1` and review the diff.
    #[test]
    fn llms_files_are_current() {
        let root = root();
        for (file, text) in [
            ("llms.txt", llms(&root)),
            ("llms-full.txt", llms_full(&root)),
        ] {
            let path = format!("{}/{file}", env!("CARGO_MANIFEST_DIR"));
            if std::env::var_os("UPDATE_SNAPSHOTS").is_some() {
                std::fs::write(&path, &text).unwrap();
            }
            let saved = std::fs::read_to_string(&path).unwrap_or_default();
            assert!(
                saved == text,
                "{file} is out of date; run with UPDATE_SNAPSHOTS=1"
            );
        }
    }
}

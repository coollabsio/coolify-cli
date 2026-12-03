// `print!` and `eprint!` panic when the reader of a pipe is gone. The
// `out!`, `outln!`, and `errln!` macros don't.
#![warn(clippy::print_stdout, clippy::print_stderr)]

/// `print!` for output: a closed pipe (`coolify … | head`) ends the program
/// quietly instead of panicking.
macro_rules! out {
    ($($arg:tt)*) => {
        $crate::ui::write_out(format_args!($($arg)*))
    };
}

/// `outln!` for output, with the same closed-pipe handling as `out!`.
macro_rules! outln {
    () => {
        $crate::ui::write_out(format_args!("\n"))
    };
    ($($arg:tt)*) => {
        $crate::ui::write_out(format_args!("{}\n", format_args!($($arg)*)))
    };
}

/// Writes a line to stderr. Unlike `eprintln!`, a closed stderr (a reader
/// that is gone) is not a panic, which would abort the program.
macro_rules! errln {
    ($($arg:tt)*) => {{
        let _ = std::io::Write::write_fmt(
            &mut std::io::stderr(),
            format_args!("{}\n", format_args!($($arg)*)),
        );
    }};
}

mod api;
mod app;
mod call;
mod config;
mod context;
mod database;
mod deploy;
mod destination;
mod docs;
mod envs;
mod error;
mod exec;
mod git_apps;
mod keys;
mod metrics;
mod misc;
mod prefs;
mod project;
mod project_config;
mod relocate;
mod resource;
mod s3;
mod secrets;
mod server;
mod service;
mod shared_env;
mod site;
mod storage;
mod styles;
mod tags;
mod tasks;
mod teams;
mod ui;
mod update;
mod upload;
mod versions;

use clap::{Args, CommandFactory, Parser, Subcommand, ValueEnum};
use std::{env, process::ExitCode};

const VERSION: &str = env!("CARGO_PKG_VERSION");

/// Command-line interface for Coolify. Connect your first instance with `coolify context add`.
#[derive(Parser)]
#[command(
    name = "coolify",
    version,
    propagate_version = true,
    args_override_self = true
)]
struct Cli {
    /// Output format.
    #[arg(long, global = true, value_enum, ignore_case = true, default_value_t = Format::Table)]
    format: Format,
    /// Show the raw cause of errors.
    #[arg(long, short, global = true, visible_alias = "debug")]
    verbose: bool,
    /// Plain output: no mascot, animation, or colors.
    #[arg(long, short, global = true)]
    quiet: bool,
    /// Show secrets such as tokens, passwords, and keys. They are hidden
    /// by default.
    #[arg(long, short = 's', global = true)]
    show_sensitive: bool,
    /// How the CLI looks at a terminal, for this run only. `coolify style
    /// --list` shows the styles, and `coolify style` keeps one.
    #[arg(long, global = true, value_enum, hide_possible_values = true)]
    style: Option<ui::Style>,
    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(Clone, Copy, PartialEq, Eq, ValueEnum)]
enum Format {
    Table,
    Json,
    /// JSON, indented by two spaces.
    Pretty,
}

#[derive(Subcommand)]
enum Command {
    /// Manage local Coolify contexts.
    #[command(subcommand)]
    Context(ContextCommand),
    /// Manage projects and their environments.
    #[command(subcommand, alias = "projects")]
    Project(project::Command),
    /// Manage coolify.json, the file that defines the resources of an
    /// environment: export, plan, link, and apply it. Without a
    /// sub-command, print the path of the CLI's config file.
    Config(project_config::Command),
    /// Manage applications.
    #[command(subcommand, aliases = ["apps", "application", "applications"])]
    App(app::Command),
    /// Deploy a folder as a static site, or resources by UUID, name, or
    /// tag, and follow deployments.
    #[command(alias = "deployment")]
    Deploy(deploy::Command),
    /// Manage services: one-click services and Docker Compose services.
    #[command(subcommand, aliases = ["services", "svc"])]
    Service(service::Command),
    /// Manage standalone databases.
    #[command(subcommand, aliases = ["databases", "db", "dbs"])]
    Database(database::Command),
    /// List every resource: applications, services, and databases.
    #[command(subcommand, alias = "resources")]
    Resource(teams::Resource),
    /// Show teams and their members.
    #[command(subcommand, alias = "team")]
    Teams(teams::Teams),
    /// Manage the private keys that Coolify connects to servers and Git
    /// with.
    #[command(subcommand, aliases = ["private-keys", "key", "keys"])]
    PrivateKey(keys::PrivateKey),
    /// Manage the API tokens of cloud providers, such as Hetzner and Vultr.
    #[command(subcommand, alias = "cloud-tokens")]
    CloudToken(keys::CloudToken),
    /// Manage integration tokens: Cloudflare for DNS, and Doppler,
    /// Infisical, or Vault for secrets.
    #[command(subcommand, alias = "integration-tokens")]
    IntegrationToken(keys::IntegrationToken),
    /// Manage S3 and other backup storages (SFTP, FTPS).
    #[command(subcommand, aliases = ["s3-storage", "s3-storages"])]
    S3(s3::S3),
    /// Manage cloud-init scripts for new cloud servers.
    #[command(subcommand, aliases = ["cloud-init-scripts", "cloud-init-script", "cloudinit"])]
    CloudInit(s3::CloudInit),
    /// Manage the GitHub Apps that read private repositories.
    #[command(subcommand, aliases = ["gh", "github-app", "github-apps"])]
    Github(git_apps::Github),
    /// Manage the GitLab apps that read private repositories.
    #[command(subcommand, aliases = ["gl", "gitlab-app", "gitlab-apps"])]
    Gitlab(git_apps::Gitlab),
    /// List the Gitea apps that read private repositories.
    #[command(subcommand, aliases = ["gitea-app", "gitea-apps"])]
    Gitea(git_apps::Gitea),
    /// Manage the team's tags.
    #[command(subcommand, alias = "tags")]
    Tag(git_apps::Tag),
    /// Manage shared variables of the team, a project, an environment, or
    /// a server.
    #[command(subcommand, aliases = ["shared-envs", "sharedenv"])]
    SharedEnv(shared_env::SharedEnv),
    /// Manage notification channels: email, Discord, Slack, Telegram,
    /// Pushover, and webhooks.
    #[command(subcommand, alias = "notifications")]
    Notification(misc::Notification),
    /// Manage instance settings.
    #[command(subcommand)]
    Settings(misc::Settings),
    /// Show the team's audit log.
    #[command(subcommand, aliases = ["audit-events", "audit-log"])]
    Audit(misc::Audit),
    /// Turn the MCP server of the instance on or off.
    #[command(subcommand)]
    Mcp(misc::Mcp),
    /// Show vulnerabilities that image scanning found.
    #[command(subcommand, alias = "vulnerability")]
    Vulnerabilities(misc::Vulnerabilities),
    /// Manage DNS records at Cloudflare for the domains of resources.
    #[command(subcommand)]
    Dns(misc::Dns),
    /// Manage the servers that Coolify deploys to.
    #[command(subcommand, alias = "servers")]
    Server(server::Command),
    /// Manage destinations: the Docker networks that resources deploy into.
    #[command(subcommand, alias = "destinations")]
    Destination(destination::Command),
    /// Send a request to any Coolify API endpoint and print the answer.
    #[command(after_help = "\
The path is the part after /api/v1. The API reference lists every
endpoint: https://coolify.io/docs/api/overview

Examples:
  coolify api /servers
  coolify api /projects -F name=shop -f description='Web shop'
  coolify api /applications/UUID -X DELETE
  coolify api /applications/UUID/envs/bulk -X PATCH --input envs.json")]
    Api(ApiRequest),
    /// Choose how the CLI looks at a terminal. Without a name, pick one
    /// from a list with a preview.
    #[command(after_help = "\
Styles: coolify (default), minimal, clack, retro, cloud, boxed, emoji,
chat, receipt, tree. COOLIFY_STYLE and --style override the saved style.
Scripts, pipes, and CI always get plain output.

Examples:
  coolify style
  coolify style minimal
  coolify style --list")]
    Style {
        /// The style to save.
        name: Option<ui::Style>,
        /// List the styles.
        #[arg(long)]
        list: bool,
    },
    /// Write man pages, Markdown pages, or llms.txt for AI agents.
    #[command(subcommand, hide = true)]
    Docs(docs::Docs),
    /// Update the CLI to the latest release, or to VERSION. It checks the
    /// download against the release's SHA-256 checksums first.
    #[command(alias = "upgrade")]
    Update(update::Update),
    /// Print the CLI version.
    Version,
    /// Print a shell completion script.
    #[command(after_help = "\
Load it when your shell starts:
  bash:  eval \"$(coolify completion bash)\"   in ~/.bashrc
  zsh:   coolify completion zsh > ~/.zfunc/_coolify   (with ~/.zfunc in fpath, before compinit)
  fish:  coolify completion fish > ~/.config/fish/completions/coolify.fish")]
    Completion {
        /// Shell to generate the script for.
        shell: clap_complete::Shell,
    },
}

#[derive(Subcommand)]
enum ContextCommand {
    /// List saved contexts.
    List,
    /// Show the effective target and its selection source without connecting.
    Current(ApiArgs),
    /// Show one context.
    Get {
        /// Context name.
        name: String,
    },
    /// Make a context the active one. Without a name, choose from a list.
    #[command(alias = "set-default")]
    Use {
        /// Context name.
        name: Option<String>,
    },
    /// Connect a Coolify instance and make it the active context. At a
    /// terminal it asks for the values that are not given.
    #[command(after_help = "\
Create an API token in Coolify under Keys & Tokens (/security/api-tokens).
A token passed as --token VALUE shows up in shell history and process
lists. Prefer --token - and pipe it in.

Examples:
  coolify context add
  coolify context add --url coolify.example.com
  printf '%s' \"$TOKEN\" | coolify context add --url coolify.example.com --token - --name prod")]
    Add {
        /// Coolify address, for example `coolify.example.com`. Without a
        /// scheme, https:// is used.
        #[arg(long)]
        url: Option<String>,
        /// API token, or `-` to read it from stdin.
        #[arg(long)]
        token: Option<String>,
        /// Context name. The default comes from the address.
        #[arg(long)]
        name: Option<String>,
        /// Allow a plain http:// address on a remote host. The token is then
        /// sent unencrypted, so use it only on a network you trust.
        #[arg(long)]
        insecure: bool,
    },
    /// Change the name, address, or token of a context.
    #[command(after_help = "\
Examples:
  coolify context update prod --name production
  coolify context update prod --url coolify.example.com
  printf '%s' \"$TOKEN\" | coolify context update prod --token -")]
    #[command(group(clap::ArgGroup::new("change").required(true).multiple(true)
        .args(["new_name", "url", "token"])))]
    Update {
        /// Context name.
        name: String,
        /// The new name.
        #[arg(long = "name")]
        new_name: Option<String>,
        /// The new address. A new host needs its own token too (--token)
        #[arg(long)]
        url: Option<String>,
        /// The new API token, or `-` to read it from stdin (at a terminal,
        /// to type it hidden).
        #[arg(long)]
        token: Option<String>,
        /// Allow a plain http:// address on a remote host.
        #[arg(long)]
        insecure: bool,
    },
    /// Replace the API token of a context. The new token is checked first.
    #[command(after_help = "\
At a terminal it asks for the token, hidden. Elsewhere, pipe it in:
  printf '%s' \"$TOKEN\" | coolify context set-token prod --token -")]
    SetToken {
        /// Context name.
        name: String,
        /// The new API token, or `-` to read it from stdin.
        #[arg(long)]
        token: Option<String>,
    },
    /// Delete a context and its saved token. If it was active, the first
    /// one left becomes active. It asks first; --yes skips the question.
    Delete {
        /// Context name.
        name: String,
        /// Don't ask. Needed without a terminal.
        #[arg(long, short)]
        yes: bool,
    },
    /// Check that a context works: the address answers and the token is
    /// accepted.
    Verify(ApiArgs),
    /// Print the Coolify version of an instance.
    Version(ApiArgs),
}

#[derive(Args)]
struct ApiRequest {
    /// The endpoint after /api/v1, for example /servers.
    #[arg(value_parser = call::parse_path)]
    path: String,
    /// The HTTP method. The default is GET, or POST when there is a body.
    #[arg(long, short = 'X', value_enum, ignore_case = true)]
    method: Option<HttpMethod>,
    /// A body field. true, false, null, and numbers keep their JSON type.
    #[arg(long, short = 'F', value_name = "KEY=VALUE", value_parser = call::typed_field)]
    field: Vec<(String, serde_json::Value)>,
    /// A body field that is always a string.
    #[arg(long, short = 'f', value_name = "KEY=VALUE", value_parser = call::raw_field)]
    raw_field: Vec<(String, serde_json::Value)>,
    /// The body as JSON, from a file or `-` for stdin.
    #[arg(long, value_name = "FILE", conflicts_with_all = ["field", "raw_field"])]
    input: Option<String>,
    #[command(flatten)]
    api: ApiArgs,
}

#[derive(Clone, Copy, PartialEq, Eq, ValueEnum)]
enum HttpMethod {
    Get,
    Post,
    Put,
    Patch,
    Delete,
}

#[derive(Args, Clone)]
struct ApiArgs {
    /// Use this saved context instead of `COOLIFY_URL` and `COOLIFY_TOKEN`,
    /// the context of a `.coolify.json` file, or the default context.
    #[arg(long, value_parser = resource::text)]
    context: Option<String>,
    /// Allow a plain http:// `COOLIFY_URL` on a remote host. The token is
    /// then sent unencrypted.
    #[arg(long)]
    insecure: bool,
    /// Use this API token instead of the token of the context or
    /// `COOLIFY_TOKEN`. `-` reads it from the first line of stdin, or asks
    /// for it hidden at a terminal. A token as a value shows up in shell
    /// history and process lists.
    #[arg(id = "api_token", long = "token", value_name = "TOKEN")]
    token: Option<String>,
}

/// The arguments, with `--context NAME`, `--token TOKEN`, and `--insecure`
/// moved behind the command when they stand before it. They are options of each command
/// that talks to Coolify, but `coolify --context prod server list` is what
/// people type after `kubectl` and `docker`.
fn arguments(args: impl Iterator<Item = std::ffi::OsString>) -> Vec<std::ffi::OsString> {
    let mut args: Vec<_> = args.collect();
    let mut moved = Vec::new();
    let mut i = 1;
    while i < args.len() {
        let text = args[i].to_string_lossy().into_owned();
        if !text.starts_with('-') || text == "--" {
            break;
        }
        if matches!(text.as_str(), "--context" | "--token") && i + 1 < args.len() {
            moved.extend(args.drain(i..i + 2));
        } else if text == "--insecure"
            || text.starts_with("--context=")
            || text.starts_with("--token=")
        {
            moved.push(args.remove(i));
        } else {
            // `--format json` and `--style retro` take the next argument.
            i += if matches!(text.as_str(), "--format" | "--style") {
                2
            } else {
                1
            };
        }
    }
    if args.get(i).is_some_and(|word| word == "login") {
        args.splice(i..=i, ["context".into(), "add".into()]);
    }
    if !moved.is_empty() {
        // Right after the words of the sub-command, where every command
        // takes them: at the end, the words of `exec` would take them in.
        let end = subcommand_end(&args, i);
        args.splice(end..end, moved);
    }
    args
}

/// The index after the sub-command words that start at `start`
/// (`app exec`), by the names and aliases of the commands.
fn subcommand_end(args: &[std::ffi::OsString], start: usize) -> usize {
    let mut command = Cli::command();
    let mut end = start;
    while let Some(word) = args.get(end).and_then(|a| a.to_str()) {
        let Some(sub) = command.find_subcommand(word).cloned() else {
            break;
        };
        command = sub;
        end += 1;
    }
    end
}

// A failed clap parse has no matches from which to read the global format.
fn json_requested() -> bool {
    let mut args = env::args_os().skip(1).take_while(|arg| arg != "--");
    let mut json = false;
    while let Some(arg) = args.next() {
        let arg = arg.to_string_lossy();
        let value = if arg == "--format" {
            args.next().and_then(|v| v.into_string().ok())
        } else {
            arg.strip_prefix("--format=").map(str::to_owned)
        };
        if let Some(value) = value {
            json = value.eq_ignore_ascii_case("json") || value.eq_ignore_ascii_case("pretty");
        }
    }
    json
}

/// Prints an argument error of clap and ends. clap repeats a wrong value in
/// its message as it is. A message with control characters is printed
/// escaped and without color, so an argument (text from a script, for
/// example) can't steer the terminal.
/// clap suggests a flag only when it is spelled almost the same, and else
/// says to pass the word as a value after `--`, which a typo never needs.
/// This suggests the nearest flag of the command instead (`--yse`: `--yes`),
/// or nothing.
fn nearest_flag(mut error: clap::Error) -> clap::Error {
    use clap::error::{ContextKind, ContextValue, ErrorKind};
    if error.kind() == ErrorKind::InvalidSubcommand {
        return same_meaning(error);
    }
    if error.kind() != ErrorKind::UnknownArgument || error.get(ContextKind::SuggestedArg).is_some()
    {
        return error;
    }
    if let Some(ContextValue::StyledStrs(tips)) = error.get(ContextKind::Suggested) {
        let tips: Vec<_> = tips
            .iter()
            .filter(|tip| !tip.to_string().contains("as a value, use '--"))
            .cloned()
            .collect();
        error.remove(ContextKind::Suggested);
        if !tips.is_empty() {
            error.insert(ContextKind::Suggested, ContextValue::StyledStrs(tips));
        }
    }
    let Some(ContextValue::String(given)) = error.get(ContextKind::InvalidArg) else {
        return error;
    };
    let Some(given) = given.strip_prefix("--") else {
        return error;
    };
    let given = given.split('=').next().unwrap_or(given).to_owned();
    let mut root = Cli::command();
    root.build();
    let nearest = invoked(&root)
        .get_arguments()
        .filter(|arg| !arg.is_hide_set())
        .filter_map(|arg| {
            let long = arg.get_long()?;
            let names = std::iter::once(long).chain(arg.get_all_aliases().unwrap_or_default());
            names.map(|name| (distance(&given, name), long)).min()
        })
        .min();
    if let Some((far, long)) = nearest
        && (far == 1 || (far == 2 && given.len() >= 5))
    {
        error.insert(
            ContextKind::SuggestedArg,
            ContextValue::String(format!("--{long}")),
        );
    }
    error
}

/// The deepest command that the arguments name.
fn invoked(root: &clap::Command) -> &clap::Command {
    let mut command = root;
    for word in env::args_os().skip(1) {
        if let Some(sub) = word.to_str().and_then(|w| command.find_subcommand(w)) {
            command = sub;
        }
    }
    command
}

/// Words that mean the same as a subcommand of this CLI.
const SAME_MEANING: &[&[&str]] = &[
    &["delete", "remove", "rm", "del", "destroy"],
    &["list", "ls"],
    &["get", "show", "view", "describe", "info"],
    &["create", "add", "new"],
    &["update", "edit", "change", "modify"],
];

/// clap suggests only a subcommand that is spelled almost the same. This
/// also suggests one with the same meaning (`context remove`: `delete`).
fn same_meaning(mut error: clap::Error) -> clap::Error {
    use clap::error::{ContextKind, ContextValue};
    if error.get(ContextKind::SuggestedSubcommand).is_some() {
        return error;
    }
    let Some(ContextValue::String(given)) = error.get(ContextKind::InvalidSubcommand) else {
        return error;
    };
    let given = given.to_lowercase();
    let mut root = Cli::command();
    root.build();
    let found = invoked(&root).get_subcommands().find_map(|sub| {
        let name = sub.get_name();
        SAME_MEANING
            .iter()
            .any(|words| words.contains(&given.as_str()) && words.contains(&name))
            .then(|| name.to_owned())
    });
    if let Some(name) = found {
        error.insert(
            ContextKind::SuggestedSubcommand,
            ContextValue::Strings(vec![name]),
        );
    }
    error
}

/// The edits from `a` to `b`: a letter added, removed, changed, or two
/// letters side by side swapped.
fn distance(a: &str, b: &str) -> usize {
    let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    let mut d = vec![vec![0; b.len() + 1]; a.len() + 1];
    for (i, row) in d.iter_mut().enumerate() {
        row[0] = i;
    }
    d[0] = (0..=b.len()).collect();
    for i in 1..=a.len() {
        for j in 1..=b.len() {
            let change = usize::from(a[i - 1] != b[j - 1]);
            d[i][j] = (d[i - 1][j] + 1)
                .min(d[i][j - 1] + 1)
                .min(d[i - 1][j - 1] + change);
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                d[i][j] = d[i][j].min(d[i - 2][j - 2] + 1);
            }
        }
    }
    d[a.len()][b.len()]
}

fn parse_error(error: &clap::Error) -> ! {
    let text = error.render().to_string();
    let safe: Vec<String> = text.split('\n').map(ui::safe).collect();
    let safe = safe.join("\n");
    if error.use_stderr() && error.exit_code() == 2 && json_requested() {
        let detail = safe.trim().strip_prefix("error: ").unwrap_or(safe.trim());
        let (message, guidance) = detail.split_once("\n\n").unwrap_or((detail, ""));
        let mut failure = error::Error::new(error::Kind::Usage, message);
        if !guidance.is_empty() {
            failure = failure.hint(guidance.trim());
        }
        errln!("{}", failure.to_json(false));
        std::process::exit(2);
    }
    if !error.use_stderr() || safe == text {
        error.exit();
    }
    let _ = std::io::Write::write_all(&mut std::io::stderr(), safe.as_bytes());
    std::process::exit(error.exit_code());
}

fn main() -> ExitCode {
    let cli = Cli::try_parse_from(arguments(env::args_os()))
        .unwrap_or_else(|error| parse_error(&nearest_flag(error)));
    let json = cli.format != Format::Table;
    if cli.format == Format::Pretty {
        ui::set_pretty();
    }
    let (current, style_warning) = styles::resolve(cli.style);
    let ui =
        ui::Ui::new(json, cli.quiet, cli.verbose, current.style).with_sensitive(cli.show_sensitive);
    ui::set_current(ui);
    if json && std::io::IsTerminal::is_terminal(&std::io::stdout()) {
        ui::set_json_terminal();
    }
    if let (Some(warning), true) = (&style_warning, ui.rich()) {
        ui.warn(warning);
    }
    let Some(command) = cli.command else {
        // A bare `coolify` shows help and succeeds, like `coolify --help`.
        Cli::command().print_help().ok();
        return ExitCode::SUCCESS;
    };
    let result = match token_first() {
        Err(error) => Err(error),
        Ok(()) => run(command, ui, json, current, style_warning.as_ref()),
    };
    if let Err(error) = result {
        // A command that the Coolify is too old for says so.
        let error = versions::explain(error, arguments(env::args_os()), |api| {
            let (client, host) = client(api).ok()?;
            Some((host, client.version().ok()?))
        });
        let error = list_hint(error);
        ui.error(&error);
        return ExitCode::from(error.exit_code());
    }
    ExitCode::SUCCESS
}

/// A 404 says where to find the UUID that the command needs: a name, a
/// part of a UUID, or a deleted resource all end here.
fn list_hint(error: error::Error) -> error::Error {
    if error.kind() != error::Kind::NotFound || error.next_step().is_some() {
        return error;
    }
    let Some((path, _)) = versions::leaf(arguments(env::args_os())) else {
        return error;
    };
    let [group, verb, ..] = path.as_slice() else {
        return error;
    };
    let listed = Cli::command()
        .find_subcommand(group)
        .is_some_and(|c| c.find_subcommand("list").is_some());
    // `deploy list` shows only the deployments that run now.
    if !listed || verb == "list" || group == "deploy" {
        return error;
    }
    error.hint(format!("Find the UUID with: coolify {group} list"))
}

/// Reads `--token -` before the command runs: a command can read stdin too
/// (`--value -`, `--json -`), and then gets what comes after the first line.
fn token_first() -> error::Result<()> {
    let Some((_, matches)) = versions::leaf(arguments(env::args_os())) else {
        return Ok(());
    };
    let token = matches.try_get_one::<String>("api_token").ok().flatten();
    if token.is_some_and(|token| token == "-") {
        flag_token(&ApiArgs {
            context: None,
            insecure: false,
            token: token.cloned(),
        })?;
    }
    Ok(())
}

fn run(
    command: Command,
    ui: ui::Ui,
    json: bool,
    current: styles::Current,
    style_warning: Option<&error::Error>,
) -> error::Result<()> {
    match command {
        Command::Version if json => {
            outln!(r#"{{"version":"{VERSION}"}}"#);
            Ok(())
        }
        Command::Version => {
            outln!("{VERSION}");
            Ok(())
        }
        Command::Completion { shell } => {
            // clap_complete panics on a write error, so render into memory first.
            let mut script = Vec::new();
            clap_complete::generate(shell, &mut Cli::command(), "coolify", &mut script);
            out!("{}", String::from_utf8_lossy(&script));
            Ok(())
        }
        Command::Docs(command) => {
            let mut root = Cli::command();
            root.build();
            docs::run(command, &root)
        }
        Command::Update(args) => update::run(args, ui),
        Command::Context(command) => context(command, ui),
        Command::Style { name, list } => styles::run(ui, name, list, current, style_warning),
        Command::Api(request) => api_request(request, ui),
        Command::App(command) => app::run(command, ui),
        Command::Deploy(command) => deploy::run_command(command, ui),
        Command::Database(command) => database::run(command, ui),
        Command::Resource(command) => teams::resources(command, ui),
        Command::Teams(command) => teams::teams(command, ui),
        Command::PrivateKey(command) => keys::private_key(command, ui),
        Command::CloudToken(command) => keys::cloud_token(command, ui),
        Command::IntegrationToken(command) => keys::integration_token(command, ui),
        Command::S3(command) => s3::run(command, ui),
        Command::CloudInit(command) => s3::cloud_init(command, ui),
        Command::Github(command) => git_apps::github(command, ui),
        Command::Gitlab(command) => git_apps::gitlab(command, ui),
        Command::Gitea(command) => git_apps::gitea(command, ui),
        Command::Tag(command) => git_apps::tag(command, ui),
        Command::SharedEnv(command) => shared_env::run(command, ui),
        Command::Notification(command) => misc::notification(command, ui),
        Command::Settings(command) => misc::settings(command, ui),
        Command::Audit(command) => misc::audit(command, ui),
        Command::Mcp(command) => misc::mcp(command, ui),
        Command::Vulnerabilities(command) => misc::vulnerabilities(command, ui),
        Command::Dns(command) => misc::dns(command, ui),
        Command::Server(command) => server::run(command, ui),
        Command::Service(command) => service::run(command, ui),
        Command::Destination(command) => destination::run(command, ui),
        Command::Project(command) => project::run(command, ui),
        Command::Config(command) => project_config::run(command, ui),
    }
}

/// Builds an API client and a label for its instance. Precedence:
/// `--context`, then `COOLIFY_URL` with `COOLIFY_TOKEN`, then the active
/// context. `--token` replaces the token of each, as in v1.
fn client(args: &ApiArgs) -> error::Result<(api::Client, String)> {
    let (client, label, _) = connect(args)?;
    Ok((client, label))
}

/// `client`, and where the target came from: "explicit", "environment",
/// "folder", or "default".
fn connect(args: &ApiArgs) -> error::Result<(api::Client, String, &'static str)> {
    let (row, source) = target(args)?;
    let saved = source != "environment";
    if saved
        && api::unencrypted(&row.fqdn)
        && let Some(ui) = ui::current()
    {
        context::warn_unencrypted(ui);
    }
    let client = api::Client::new(&row.fqdn, row.token.as_deref(), saved || args.insecure)?;
    Ok((client, row.name, source))
}

fn target(args: &ApiArgs) -> error::Result<(config::Instance, &'static str)> {
    let flag = flag_token(args)?;
    if args.context.is_none() {
        let var = |name| env::var(name).ok().filter(|v: &String| !v.is_empty());
        match (
            var("COOLIFY_URL"),
            flag.clone().or_else(|| var("COOLIFY_TOKEN")),
        ) {
            (Some(url), Some(token)) => {
                // The same rules as `context add --url`: a bare host gets
                // https://, and a pasted /api/v1 is dropped.
                let url = context::normalize_url(&url, args.insecure)?;
                return Ok((
                    config::Instance::new(api::host_of(&url), url, token),
                    "environment",
                ));
            }
            (None, None) => {}
            (None, _) if flag.is_some() && var("COOLIFY_TOKEN").is_none() => {}
            _ => {
                return Err(error::Error::config(
                    "Set both COOLIFY_URL and COOLIFY_TOKEN, or neither.",
                ));
            }
        }
    }
    let cfg = config::Config::load(&config::path()?)?;
    // Then the context that `.coolify.json` of this folder, or of a folder
    // above it, names.
    let folder = match &args.context {
        Some(_) => None,
        None => env::current_dir()
            .ok()
            .map(|dir| config::folder_context(&dir))
            .transpose()?
            .flatten(),
    };
    let (mut row, source) = match (&args.context, &folder) {
        (Some(name), _) => (cfg.select(Some(name))?.clone(), "explicit"),
        (None, Some((path, name))) => {
            let row = cfg.select(Some(name)).map_err(|_| {
                error::Error::config(format!(
                    "{} names the context {name}, but there's no context called that.",
                    path.display()
                ))
                .hint("Add it with coolify context add, choose another with --context, or remove the file.")
            })?;
            (row.clone(), "folder")
        }
        (None, None) => (cfg.select(None)?.clone(), "default"),
    };
    if flag.is_some() {
        row.token = flag;
    }
    Ok((row, source))
}

/// The token of `--token`. For `-`, the first line of stdin, so the rest
/// of stdin stays for the command (`--value -`, `--json -`), or typed
/// hidden at a terminal. Read once: a second lookup in the same run gets
/// the same token.
fn flag_token(args: &ApiArgs) -> error::Result<Option<String>> {
    static FROM_STDIN: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    match args.token.as_deref() {
        None => Ok(None),
        Some("-") => {
            if let Some(token) = FROM_STDIN.get() {
                return Ok(Some(token.clone()));
            }
            let token = if std::io::IsTerminal::is_terminal(&std::io::stdin())
                && let Some(ui) = ui::current()
            {
                resource::secret(ui, false, "--token", "--token", "Paste the API token")?
            } else {
                use std::io::{BufRead, Read};
                let mut line = String::new();
                std::io::stdin()
                    .lock()
                    .take(4096)
                    .read_line(&mut line)
                    .map_err(|e| {
                        error::Error::config("Couldn't read stdin.").cause(e.to_string())
                    })?;
                line.trim().to_owned()
            };
            if token.is_empty() {
                return Err(
                    error::Error::config("--token - got an empty line on stdin.")
                        .hint("Pipe the token in: printf '%s\\n' \"$TOKEN\" | coolify … --token -"),
                );
            }
            Ok(Some(FROM_STDIN.get_or_init(|| token).clone()))
        }
        Some(token) => Ok(Some(token.to_owned())),
    }
}

fn api_request(request: ApiRequest, ui: ui::Ui) -> error::Result<()> {
    use ureq::http::Method;
    let has_body =
        request.input.is_some() || !request.field.is_empty() || !request.raw_field.is_empty();
    let method = match request.method {
        None if has_body => Method::POST,
        None | Some(HttpMethod::Get) => Method::GET,
        Some(HttpMethod::Post) => Method::POST,
        Some(HttpMethod::Put) => Method::PUT,
        Some(HttpMethod::Patch) => Method::PATCH,
        Some(HttpMethod::Delete) => Method::DELETE,
    };
    if has_body && matches!(method, Method::GET | Method::DELETE) {
        conflict(
            "api",
            &format!("a {method} request has no body; put parameters in the path"),
        );
    }
    let mut fields = request.field;
    fields.extend(request.raw_field);
    let body = call::body(fields, request.input.as_deref())?;
    let (client, label) = client(&request.api)?;
    call::run(client, &label, ui, method, request.path, body)
}

fn context(command: ContextCommand, ui: ui::Ui) -> error::Result<()> {
    match command {
        ContextCommand::Current(args) => {
            let (row, source) = target(&args)?;
            // The file that chose the context.
            let file = (source == "folder")
                .then(|| env::current_dir().ok())
                .flatten()
                .and_then(|dir| config::folder_context(&dir).ok().flatten())
                .map(|(path, _)| path.display().to_string());
            if ui.json() {
                let mut value =
                    serde_json::json!({"name":row.name,"fqdn":row.fqdn,"source":source});
                if let Some(file) = file {
                    value["file"] = file.into();
                }
                outln!("{value}");
            } else {
                ui.table(
                    &["NAME", "URL", "SOURCE"],
                    &[vec![
                        row.name,
                        row.fqdn,
                        file.unwrap_or_else(|| source.into()),
                    ]],
                );
            }
            Ok(())
        }
        ContextCommand::List => context::list(ui),
        ContextCommand::Get { name } => context::get(ui, &name),
        ContextCommand::Use { name } => {
            if name.is_none() && !ui.can_prompt() {
                missing("context use", "a context name");
            }
            context::switch(ui, name)
        }
        ContextCommand::Add {
            url,
            token,
            name,
            insecure,
        } => {
            if !ui.can_prompt() {
                for (value, flag) in [(&url, "--url"), (&token, "--token")] {
                    if value.is_none() {
                        missing("context add", flag);
                    }
                }
            }
            context::add(
                ui,
                context::AddArgs {
                    url,
                    token,
                    name,
                    insecure,
                },
            )
        }
        ContextCommand::Update {
            name,
            new_name,
            url,
            token,
            insecure,
        } => context::update(
            ui,
            context::UpdateArgs {
                name,
                new_name,
                url,
                token,
                insecure,
            },
        ),
        ContextCommand::SetToken { name, token } => {
            if token.is_none() && !ui.can_prompt() {
                missing("context set-token", "--token");
            }
            context::set_token(ui, &name, token)
        }
        ContextCommand::Delete { name, yes } => context::delete(ui, &name, yes),
        ContextCommand::Verify(api) => {
            let (client, label) = client(&api)?;
            context::verify(client, &label, ui)
        }
        ContextCommand::Version(api) => {
            let (client, label) = client(&api)?;
            context::version(client, &label, ui)
        }
    }
}

/// Without a terminal there is nobody to ask, so a missing value is a usage
/// error (exit code 2) instead of a prompt that waits forever.
/// Ends with a usage error (exit 2) that shows the usage of `command`
/// (for example `app env delete`), not of `coolify` itself.
fn usage_error(command: &str, kind: clap::error::ErrorKind, message: &str) -> ! {
    let mut root = Cli::command();
    root.build();
    let mut at = &mut root;
    for word in command.split_whitespace() {
        if at.find_subcommand(word).is_none() {
            break;
        }
        at = at
            .find_subcommand_mut(word)
            .expect("the subcommand was just found");
    }
    parse_error(&at.error(kind, message))
}

/// A usage error for flags that don't go together.
fn conflict(command: &str, message: &str) -> ! {
    usage_error(command, clap::error::ErrorKind::ArgumentConflict, message)
}

/// A usage error for a value that the command needs.
fn needs(command: &str, what: &str) -> ! {
    let message = format!("`coolify {command}` needs {what}");
    usage_error(
        command,
        clap::error::ErrorKind::MissingRequiredArgument,
        &message,
    )
}

/// A usage error for a value that the CLI asks for at a terminal, when it
/// can't ask (no terminal, or `--format json`).
fn missing(command: &str, what: &str) -> ! {
    needs(command, &format!("{what} when it can't ask for it"))
}

/// A `T` with every one of its flags given, for the tests that check which
/// API fields a set of flags really sends. A flag that reads a file (its
/// value is named FILE) gets `file`.
#[cfg(test)]
fn with_every_flag<T: clap::Args>(file: &std::path::Path) -> T {
    let command = T::augment_args(clap::Command::new("test").no_binary_name(true));
    let mut argv = Vec::new();
    for arg in command.get_arguments() {
        let Some(long) = arg.get_long() else { continue };
        let takes_value = arg.get_action().takes_values();
        let reads_file = arg
            .get_value_names()
            .is_some_and(|names| names.iter().any(|name| name == "FILE"));
        if !takes_value {
            argv.push(format!("--{long}"));
        } else if arg.is_require_equals_set() {
            argv.push(format!("--{long}=true"));
        } else {
            let value = match arg.get_possible_values().first() {
                Some(choice) => choice.get_name().to_owned(),
                None if reads_file => file.display().to_string(),
                None => "1".to_owned(),
            };
            argv.extend([format!("--{long}"), value]);
        }
    }
    let matches = command
        .try_get_matches_from(&argv)
        .unwrap_or_else(|e| panic!("{argv:?}: {e}"));
    T::from_arg_matches(&matches).expect("every flag has a valid value")
}

/// A list of field names, sorted, to compare with `body_keys`.
#[cfg(test)]
fn sorted(keys: &[&'static str]) -> Vec<&'static str> {
    let mut keys = keys.to_vec();
    keys.sort_unstable();
    keys
}

/// The keys of a request body, sorted.
#[cfg(test)]
fn body_keys(body: &serde_json::Map<String, serde_json::Value>) -> Vec<&str> {
    let mut keys: Vec<&str> = body.keys().map(String::as_str).collect();
    keys.sort_unstable();
    keys
}

/// The pinned API schema, for the tests that check the CLI's fields and
/// columns against it.
#[cfg(test)]
fn openapi() -> serde_json::Value {
    let text =
        std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/openapi/coolify.json"))
            .expect("the schema is in the repository");
    serde_json::from_str(&text).expect("the schema is JSON")
}

#[cfg(test)]
mod tests {
    /// Every visible argument and flag says what it is: the help, the docs,
    /// and the command reference of the Coolify docs show this text.
    #[test]
    fn every_argument_has_help() {
        use clap::CommandFactory;
        fn check(command: &clap::Command, path: &str, missing: &mut Vec<String>) {
            let path = format!("{path} {}", command.get_name());
            for arg in command.get_arguments() {
                let id = arg.get_id().as_str();
                let shown = !arg.is_hide_set() && !matches!(id, "help" | "version");
                if shown
                    && arg
                        .get_help()
                        .is_none_or(|help| help.to_string().trim().is_empty())
                {
                    missing.push(format!("{path}: {id}"));
                }
            }
            for sub in command.get_subcommands().filter(|s| !s.is_hide_set()) {
                check(sub, &path, missing);
            }
        }
        let mut missing = Vec::new();
        check(&super::Cli::command(), "", &mut missing);
        assert!(missing.is_empty(), "no help:\n{}", missing.join("\n"));
    }

    /// A command with a "change" group needs at least one of the group's
    /// flags. A new flag that is missing from the group would be refused
    /// when it is given alone, so every flag of such a command must be in
    /// its group.
    #[test]
    fn change_groups_have_every_flag() {
        use clap::CommandFactory;
        fn check(command: &clap::Command, path: &str) {
            let path = format!("{path} {}", command.get_name());
            if let Some(group) = command.get_groups().find(|g| g.get_id() == "change") {
                let members: Vec<&str> = group.get_args().map(clap::Id::as_str).collect();
                for arg in command.get_arguments() {
                    let id = arg.get_id().as_str();
                    // Not changes: where to find Coolify, and the global flags.
                    let other = arg.is_positional()
                        || arg.is_global_set()
                        || matches!(
                            id,
                            "context" | "insecure" | "api_token" | "help" | "version"
                        );
                    assert!(
                        other || members.contains(&id),
                        "{path}: --{id} is not in the change group"
                    );
                }
            }
            for sub in command.get_subcommands() {
                check(sub, &path);
            }
        }
        let mut root = super::Cli::command();
        root.build();
        check(&root, "");
    }

    #[test]
    fn context_can_stand_before_the_command() {
        let run = |line: &str| -> String {
            let args = line.split(' ').map(std::ffi::OsString::from);
            let moved: Vec<String> = super::arguments(args)
                .iter()
                .map(|a| a.to_string_lossy().into_owned())
                .collect();
            moved.join(" ")
        };
        assert_eq!(
            run("coolify --context prod server list"),
            "coolify server list --context prod"
        );
        assert_eq!(
            run("coolify --format json --context=prod --insecure -q app get a1"),
            "coolify --format json -q app get --context=prod --insecure a1"
        );
        assert_eq!(
            run("coolify --context prod private-key add k -- --weird"),
            "coolify private-key add --context prod k -- --weird"
        );
        // Not at the end, where the words of a command take them.
        assert_eq!(
            run("coolify --context prod app exec a1 ls -la"),
            "coolify app exec --context prod a1 ls -la"
        );
        // An alias is a command word too.
        assert_eq!(
            run("coolify --context prod apps exec a1 ls"),
            "coolify apps exec --context prod a1 ls"
        );
        // Behind the command, nothing moves.
        assert_eq!(
            run("coolify server list --context prod"),
            "coolify server list --context prod"
        );
        assert_eq!(run("coolify --context"), "coolify --context");
    }

    /// clap checks a command only when it is built, so every subcommand is
    /// built and checked here, not only the top.
    #[test]
    fn command_definition_is_valid() {
        use clap::CommandFactory;
        fn check(command: &clap::Command) {
            command.clone().debug_assert();
            for sub in command.get_subcommands() {
                check(sub);
            }
        }
        let mut cli = super::Cli::command();
        cli.build();
        check(&cli);
    }
}

//! The Coolify versions that the CLI works with (docs/internal/releasing.md),
//! and the explanation for a command that the Coolify of the user is too old
//! for.
//!
//! The CLI does not read the version before each command: that would be one
//! more request each time. Only when a command of the table fails does it
//! read the version, once, and say which version the command needs.

use crate::{
    ApiArgs, Cli,
    error::{Error, Kind},
};
use clap::{ArgMatches, CommandFactory, parser::ValueSource};
use std::ffi::OsString;

/// A Coolify version: major, minor, patch.
pub type Version = (u32, u32, u32);

/// The oldest Coolify that the CLI supports: the oldest version that the
/// live tests run on. v4.5.1 and v4.5.2 have another API for applications,
/// databases, and token abilities, and security bugs that v4.5.3 fixed.
pub const MINIMUM: Version = (4, 5, 3);

/// A command, or one flag of a command, that needs a Coolify newer than
/// `MINIMUM`. From the routes and controllers of Coolify v4.5.3, v4.6.0,
/// and v4.7.0.
struct Need {
    /// The words of the command; `*` is any one word. The commands under
    /// it need the version too.
    command: &'static str,
    /// The flag (its clap ID), when only that flag needs the version.
    flag: Option<&'static str>,
    /// The value of the flag or argument, when only that value needs it.
    value: Option<&'static str>,
    version: Version,
}

const fn command(command: &'static str, version: Version) -> Need {
    Need {
        command,
        flag: None,
        value: None,
        version,
    }
}

const fn flag(command: &'static str, flag: &'static str, version: Version) -> Need {
    Need {
        command,
        flag: Some(flag),
        value: None,
        version,
    }
}

const fn value(
    command: &'static str,
    id: &'static str,
    value: &'static str,
    version: Version,
) -> Need {
    Need {
        command,
        flag: Some(id),
        value: Some(value),
        version,
    }
}

const NEEDS: &[Need] = &[
    // Integrations (Cloudflare DNS, secret managers): v4.6.
    command("integration-token", (4, 6, 0)),
    command("dns", (4, 6, 0)),
    command("* secret-manager", (4, 6, 0)),
    // Gitea apps, image scanning, and the trusted host key: v4.7.
    command("gitea", (4, 7, 0)),
    command("app create gitea", (4, 7, 0)),
    command("vulnerabilities", (4, 7, 0)),
    command("server image-scanning", (4, 7, 0)),
    command("server host-key", (4, 7, 0)),
    // Sentinel metrics and traffic analytics: v4.8.
    command("* metrics", (4, 8, 0)),
    command("* traffic", (4, 8, 0)),
    // One command in a container or on a server: v4.8.
    command("* exec", (4, 8, 0)),
    command("app previews approve", (4, 8, 0)),
    command("app destinations deploy", (4, 8, 0)),
    value("database create", "engine", "influxdb", (4, 8, 0)),
    value("notification", "channel", "ntfy", (4, 8, 0)),
    command("* storage get-backup", (4, 8, 0)),
    command("service activity", (4, 8, 0)),
    // coolify.json: v4.8.
    command("config", (4, 8, 0)),
    flag("deploy", "folder", (4, 8, 0)),
    // Fields that an older Coolify refuses ("This field is not allowed.").
    flag("teams update", "scan_images_on_new_servers", (4, 7, 0)),
    flag("s3", "kind", (4, 7, 0)),
    flag("s3", "skip_tls_verification", (4, 7, 0)),
    flag("s3", "private_key_uuid", (4, 7, 0)),
    flag("* task", "use_shell", (4, 7, 0)),
];

/// Reads `4.7.10`, `v4.6.0`, and `4.0.0-beta.460` (the part before `-`).
pub fn parse(text: &str) -> Option<Version> {
    let core = text
        .trim()
        .trim_start_matches('v')
        .split(['-', '+'])
        .next()?;
    let mut parts = core.split('.').map(str::parse::<u32>);
    let version = (
        parts.next()?.ok()?,
        parts.next()?.ok()?,
        parts.next()?.ok()?,
    );
    parts.next().is_none().then_some(version)
}

pub fn show(version: Version) -> String {
    format!("v{}.{}.{}", version.0, version.1, version.2)
}

/// Says so when a Coolify is older than the oldest that the CLI supports.
/// The commands that read the version anyway call it: `context add` and
/// `context verify`.
pub fn warn_if_too_old(ui: crate::ui::Ui, host: &str, version: &str) {
    if parse(version).is_some_and(|running| running < MINIMUM) {
        let warning = Error::api(format!(
            "{host} runs Coolify {}. This CLI supports Coolify {} and newer.",
            version.trim_start_matches('v'),
            show(MINIMUM)
        ))
        .hint("Some commands may not work. Update Coolify when you can.");
        ui.warn(&warning);
    }
}

/// True if the words of `path` start with the words of `pattern`.
fn under(path: &[String], pattern: &str) -> bool {
    let words: Vec<&str> = pattern.split(' ').collect();
    path.len() >= words.len()
        && words
            .iter()
            .zip(path)
            .all(|(word, part)| *word == "*" || word == part)
}

/// The command of these arguments as words (`["server", "list"]`, with the
/// real names for aliases), and the arguments of that command.
pub fn leaf(arguments: Vec<OsString>) -> Option<(Vec<String>, ArgMatches)> {
    let root = Cli::command();
    let mut matches = root.clone().try_get_matches_from(arguments).ok()?;
    let mut command = &root;
    let mut path = Vec::new();
    while let Some((name, _)) = matches.subcommand() {
        command = command.find_subcommand(name)?;
        path.push(command.get_name().to_owned());
        matches = matches.remove_subcommand()?.1;
    }
    Some((path, matches))
}

/// What a failed command line needs, when the table has it: the text for
/// the message (the command or the flag) and the version.
fn need(path: &[String], matches: &ArgMatches) -> Option<(String, Version)> {
    NEEDS
        .iter()
        .filter(|need| under(path, need.command))
        .filter(|need| {
            need.flag.is_none_or(|id| {
                matches.try_contains_id(id).unwrap_or(false)
                    && matches.value_source(id) == Some(ValueSource::CommandLine)
                    && need.value.is_none_or(|value| {
                        matches
                            .get_raw(id)
                            .into_iter()
                            .flatten()
                            .any(|raw| raw == value)
                    })
            })
        })
        .max_by_key(|need| need.version)
        .map(|need| {
            let what = match (need.flag, need.value) {
                (_, Some(value)) => format!("`coolify {} {value}`", path.join(" ")),
                (Some(id), None) => format!("--{}", id.replace('_', "-")),
                (None, None) => format!("`coolify {}`", path.join(" ")),
            };
            (what, need.version)
        })
}

/// Explains a failed command when the Coolify is too old for it: "`coolify
/// gitea list` needs Coolify v4.7.0 or newer." Any other error comes back
/// as it is. `arguments` are those of the process, and `version` reads the
/// version of the instance of an `ApiArgs`.
pub fn explain(
    error: Error,
    arguments: Vec<OsString>,
    version: impl FnOnce(&ApiArgs) -> Option<(String, String)>,
) -> Error {
    // "Not found" for a route that is not there, "refused" for a field.
    if !matches!(error.kind(), Kind::NotFound | Kind::Api) {
        return error;
    }
    let Some((path, matches)) = leaf(arguments) else {
        return error;
    };
    let Some((what, needed)) = need(&path, &matches) else {
        return error;
    };
    let api = ApiArgs {
        context: matches
            .try_get_one::<String>("context")
            .ok()
            .flatten()
            .cloned(),
        insecure: matches
            .try_get_one::<bool>("insecure")
            .ok()
            .flatten()
            .copied()
            .unwrap_or(false),
        // `-` was read on the first lookup; that token comes back.
        token: matches
            .try_get_one::<String>("api_token")
            .ok()
            .flatten()
            .cloned(),
    };
    let Some((host, text)) = version(&api) else {
        return error;
    };
    match parse(&text) {
        Some(running) if running < needed => Error::api(format!(
            "{what} needs Coolify {} or newer; {host} runs {}.",
            show(needed),
            show(running)
        ))
        .hint("Update Coolify to use it."),
        _ => error,
    }
}

#[cfg(test)]
mod tests {
    use super::{MINIMUM, NEEDS, leaf, need, parse, under};
    use clap::CommandFactory;

    fn words(text: &str) -> Vec<String> {
        text.split(' ').map(str::to_owned).collect()
    }

    #[test]
    fn versions_parse() {
        assert_eq!(parse("4.7.10"), Some((4, 7, 10)));
        assert_eq!(parse("v4.6.0\n"), Some((4, 6, 0)));
        assert_eq!(parse("4.0.0-beta.460"), Some((4, 0, 0)));
        for bad in ["", "4.7", "4.7.x", "4.7.10.1", "latest"] {
            assert_eq!(parse(bad), None, "{bad}");
        }
        assert!((4, 10, 0) > (4, 9, 9) && (4, 5, 1) < (4, 5, 3));
    }

    /// Each line of the table names a command that the CLI has, a flag
    /// that this command has, and a version above the minimum.
    #[test]
    fn the_table_names_real_commands_and_flags() {
        let mut root = crate::Cli::command();
        root.build();
        let mut all = Vec::new();
        let mut open = vec![(Vec::<String>::new(), &root)];
        while let Some((path, command)) = open.pop() {
            for child in command.get_subcommands() {
                let mut path = path.clone();
                path.push(child.get_name().to_owned());
                open.push((path.clone(), child));
                all.push((path, child));
            }
        }
        for line in NEEDS {
            assert!(line.version > MINIMUM, "{}", line.command);
            let commands: Vec<_> = all
                .iter()
                .filter(|(path, _)| under(path, line.command))
                .collect();
            assert!(!commands.is_empty(), "no command {}", line.command);
            if let Some(id) = line.flag {
                let has = commands
                    .iter()
                    .any(|(_, command)| command.get_arguments().any(|arg| arg.get_id() == id));
                assert!(has, "no flag {id} under {}", line.command);
            }
        }
    }

    #[test]
    fn a_command_line_finds_its_line_of_the_table() {
        let find = |line: &str| {
            let arguments = std::iter::once("coolify")
                .chain(line.split(' '))
                .map(Into::into)
                .collect();
            let (path, matches) = leaf(arguments).unwrap();
            need(&path, &matches)
        };
        assert_eq!(
            find("gitea list"),
            Some(("`coolify gitea list`".to_owned(), (4, 7, 0)))
        );
        // An alias gives the real name.
        assert_eq!(find("apps secret-manager get a1").unwrap().1, (4, 6, 0));
        assert_eq!(
            find("database secret-manager keys d1").unwrap().1,
            (4, 6, 0)
        );
        assert_eq!(
            find("teams update --scan-images-on-new-servers"),
            Some(("--scan-images-on-new-servers".to_owned(), (4, 7, 0)))
        );
        // The same command without the flag needs nothing newer.
        assert_eq!(find("teams update --build-server-fallback"), None);
        assert_eq!(find("project list"), None);
        assert_eq!(
            find("app task update a1 t1 --use-shell=false").unwrap().1,
            (4, 7, 0)
        );
        assert_eq!(find("app task update a1 t1 --enabled"), None);
        // One value of an argument.
        let create = "database create ENGINE --server-uuid s1 --project-uuid p1 --environment-name production";
        assert_eq!(
            find(&create.replace("ENGINE", "influxdb")),
            Some(("`coolify database create influxdb`".to_owned(), (4, 8, 0)))
        );
        assert_eq!(find(&create.replace("ENGINE", "redis")), None);
        assert_eq!(find("notification get ntfy").unwrap().1, (4, 8, 0));
        assert_eq!(words("server list"), ["server", "list"]);
    }
}

//! The shared part of the tests against a real Coolify (`tests/live_*.rs`).
//!
//! They run only with `COOLIFY_LIVE=1`, on the instance of `COOLIFY_URL`
//! with the token of `COOLIFY_TOKEN` (a token with the `root` ability). CI
//! starts a throwaway Coolify for each group
//! (`.github/scripts/coolify-up.sh`) and also sets
//! `COOLIFY_LIVE_THROWAWAY=1`, which turns on the tests that change the
//! settings of the whole instance.
//!
//! Every test makes its own `clitest-…` resources and deletes them, also
//! when it fails. Run one test at a time, because they share the Coolify:
//! `COOLIFY_LIVE=1 cargo test --test 'live_*' -- --test-threads=1`.
#![allow(dead_code)]
// Each test crate uses a different part of this module.
// The commands take their arguments by value, so a test can pass `format!(…)`.
#![allow(clippy::needless_pass_by_value)]

use serde_json::Value;
use std::{
    cell::RefCell,
    env,
    io::{Read, Write},
    process::{Command, Output, Stdio},
    thread::sleep,
    time::{Duration, Instant},
};
use tempfile::{TempDir, tempdir};

/// The arguments of one command: `"project get UUID"` is split at spaces;
/// an array or a slice is used as it is, for values with spaces.
pub trait Args {
    fn args(&self) -> Vec<String>;
}

impl Args for &str {
    fn args(&self) -> Vec<String> {
        self.split_whitespace().map(str::to_owned).collect()
    }
}

impl Args for String {
    fn args(&self) -> Vec<String> {
        self.as_str().args()
    }
}

impl<const N: usize> Args for [&str; N] {
    fn args(&self) -> Vec<String> {
        self.iter().map(|&arg| arg.to_owned()).collect()
    }
}

impl Args for &[&str] {
    fn args(&self) -> Vec<String> {
        self.iter().map(|&arg| arg.to_owned()).collect()
    }
}

impl Args for Vec<String> {
    fn args(&self) -> Vec<String> {
        self.clone()
    }
}

/// One test's connection to the Coolify, and what it must delete at the end.
pub struct Live {
    pub url: String,
    pub token: String,
    pub home: TempDir,
    cleanup: RefCell<Vec<Vec<String>>>,
}

impl Live {
    /// `None` without `COOLIFY_LIVE=1`: the test then ends without a check.
    pub fn start() -> Option<Self> {
        if env::var("COOLIFY_LIVE").as_deref() != Ok("1") {
            eprintln!("Skipped: set COOLIFY_LIVE=1, COOLIFY_URL, and COOLIFY_TOKEN to run it.");
            return None;
        }
        Some(Self {
            url: env::var("COOLIFY_URL").expect("COOLIFY_URL"),
            token: env::var("COOLIFY_TOKEN").expect("COOLIFY_TOKEN"),
            home: tempdir().unwrap(),
            cleanup: RefCell::default(),
        })
    }

    /// Like `start`, for a test that changes the settings of the whole
    /// instance: it runs only on a Coolify that was started for the tests.
    pub fn start_throwaway() -> Option<Self> {
        if env::var("COOLIFY_LIVE_THROWAWAY").as_deref() != Ok("1") {
            eprintln!(
                "Skipped: it changes instance settings. Set COOLIFY_LIVE_THROWAWAY=1 to run it."
            );
            return None;
        }
        Self::start()
    }

    /// The same Coolify with another token: one that the CI script made
    /// for the tests of permissions and teams (`COOLIFY_TOKEN_READ`, …).
    /// `None` on a Coolify that has no such token.
    pub fn with_token(&self, variable: &str) -> Option<Self> {
        let token = env::var(variable).ok().filter(|token| !token.is_empty())?;
        Some(Self {
            url: self.url.clone(),
            token,
            home: tempdir().unwrap(),
            cleanup: RefCell::default(),
        })
    }

    /// A name that no other run uses.
    pub fn name(what: &str) -> String {
        let nanos = std::time::UNIX_EPOCH.elapsed().unwrap().subsec_nanos();
        format!(
            "clitest-{what}-{:x}",
            u64::from(nanos) ^ u64::from(std::process::id()) << 8
        )
    }

    /// Runs the CLI with `stdin`. An instance that is in use limits the
    /// requests per minute: after that answer (429), the command runs
    /// again when the minute is over.
    pub fn run_in(&self, args: impl Args, stdin: &str) -> Output {
        let args = args.args();
        for _ in 0..10 {
            let out = self.run_once(&args, stdin);
            // No command prints the API token.
            for text in [&out.stdout, &out.stderr] {
                assert!(
                    !String::from_utf8_lossy(text).contains(&self.token),
                    "coolify {args:?} printed the API token"
                );
            }
            if !String::from_utf8_lossy(&out.stderr).contains("answered with 429") {
                return out;
            }
            sleep(Duration::from_secs(15));
        }
        panic!("coolify {args:?}: too many requests, also after a wait");
    }

    /// Runs the CLI once.
    fn run_once(&self, args: &[String], stdin: &str) -> Output {
        run_cli(&self.url, &self.token, self.home.path(), args, stdin)
    }

    /// Runs these commands at the same time, each as its own process, and
    /// returns what each did, in the same order. For the tests of what
    /// happens when more than one client works on one thing.
    pub fn at_once(&self, commands: &[Vec<String>]) -> Vec<Output> {
        let (url, token, home) = (self.url.as_str(), self.token.as_str(), self.home.path());
        std::thread::scope(|scope| {
            let running: Vec<_> = commands
                .iter()
                .map(|args| {
                    scope.spawn(move || {
                        // An instance that is in use limits the requests per
                        // minute (429): then the command runs again later.
                        for _ in 0..20 {
                            let out = run_cli(url, token, home, args, "");
                            if !String::from_utf8_lossy(&out.stderr).contains("answered with 429") {
                                return out;
                            }
                            sleep(Duration::from_secs(10));
                        }
                        panic!("coolify {args:?}: too many requests, also after a wait");
                    })
                })
                .collect();
            running
                .into_iter()
                .map(|thread| thread.join().unwrap())
                .collect()
        })
    }

    pub fn run(&self, args: impl Args) -> Output {
        self.run_in(args, "")
    }

    /// Runs a command that must work, and returns what it printed.
    pub fn ok_in(&self, args: impl Args, stdin: &str) -> String {
        let args = args.args();
        let out = self.run_in(args.clone(), stdin);
        assert!(
            out.status.success(),
            "coolify {args:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8(out.stdout).unwrap()
    }

    pub fn ok(&self, args: impl Args) -> String {
        self.ok_in(args, "")
    }

    /// Runs a command that must work, and returns its JSON output.
    pub fn json_in(&self, args: impl Args, stdin: &str) -> Value {
        let mut args = args.args();
        args.extend(["--format".to_owned(), "json".to_owned()]);
        let text = self.ok_in(args.clone(), stdin);
        serde_json::from_str(&text).unwrap_or_else(|e| panic!("coolify {args:?}: {e}: {text}"))
    }

    pub fn json(&self, args: impl Args) -> Value {
        self.json_in(args, "")
    }

    /// Runs a command that makes something, and returns the new UUID.
    pub fn create_in(&self, args: impl Args, stdin: &str) -> String {
        let args = args.args();
        let answer = self.json_in(args.clone(), stdin);
        answer["uuid"]
            .as_str()
            .unwrap_or_else(|| panic!("coolify {args:?} gave no uuid: {answer}"))
            .to_owned()
    }

    pub fn create(&self, args: impl Args) -> String {
        self.create_in(args, "")
    }

    /// Runs a command that must fail with this exit code, and returns the
    /// error text.
    pub fn fails(&self, args: impl Args, code: i32) -> String {
        let args = args.args();
        let out = self.run(args.clone());
        let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
        assert_eq!(out.status.code(), Some(code), "coolify {args:?}: {stderr}");
        stderr
    }

    /// Runs this command when the test ends, also after a failure. The
    /// newest one runs first.
    pub fn later(&self, args: impl Args) {
        self.cleanup.borrow_mut().push(args.args());
    }

    /// The version of the Coolify: `(4, 7, 10)`.
    pub fn version(&self) -> (u32, u32, u32) {
        let text = self.ok("api /version");
        let mut parts = text
            .trim()
            .trim_start_matches('v')
            .split(['.', '-'])
            .map(|part| part.parse().unwrap_or(0));
        (
            parts.next().unwrap_or(0),
            parts.next().unwrap_or(0),
            parts.next().unwrap_or(0),
        )
    }

    /// True if the Coolify is older than `major.minor`.
    pub fn older_than(&self, major: u32, minor: u32) -> bool {
        self.version() < (major, minor, 0)
    }

    /// For a command that needs Coolify `major.minor` or newer: true if
    /// the Coolify has it. On an older Coolify the command must fail with
    /// the explanation of the CLI, and the test goes on without it.
    pub fn has(&self, command: impl Args, major: u32, minor: u32) -> bool {
        if !self.older_than(major, minor) {
            return true;
        }
        let args = command.args();
        let said = self.fails(args.clone(), 1);
        assert!(
            said.contains(&format!("needs Coolify v{major}.{minor}.0 or newer")),
            "coolify {args:?} on an older Coolify: {said}"
        );
        false
    }

    /// The first server of the instance: the one Coolify runs on.
    pub fn server(&self) -> String {
        self.json("server list")[0]["uuid"]
            .as_str()
            .expect("the instance has a server")
            .to_owned()
    }

    /// The first server, ready for deployments. On a new instance Coolify
    /// did not check its server yet, so this starts the check and waits.
    pub fn usable_server(&self) -> String {
        let server = self.server();
        let usable = || self.json(format!("server get {server}"))["settings"]["is_usable"] == true;
        if !usable() {
            self.ok(format!("server validate {server}"));
            wait_for("usable server", 5, || usable().then_some(()));
        }
        server
    }

    /// A new project. It has the environment `production`.
    pub fn project(&self, what: &str) -> String {
        let project = self.create(["project", "create", "--name", &Self::name(what)]);
        self.later(format!("project delete {project} --yes"));
        project
    }

    /// The flags that put a new resource on the first server, in the
    /// `production` environment of a new project.
    pub fn place(&self, what: &str) -> String {
        format!(
            "--server-uuid {} --project-uuid {} --environment-name production",
            self.server(),
            self.project(what)
        )
    }

    /// The exit code of a command: `gone` is true when the resource is not
    /// there any more.
    pub fn gone(&self, args: impl Args) -> bool {
        self.run(args).status.code() == Some(5)
    }
}

impl Drop for Live {
    /// Coolify deletes resources in the background, so a project can still
    /// have one for a moment: each command gets some tries.
    fn drop(&mut self) {
        for args in self.cleanup.take().iter().rev() {
            for _ in 0..20 {
                let out = self.run(args.clone());
                // 5: it is gone already.
                if out.status.success() || out.status.code() == Some(5) {
                    break;
                }
                sleep(Duration::from_secs(3));
            }
        }
    }
}

/// Runs the CLI once. A command that does not end in 15 minutes is
/// stopped and fails the test, so a hang shows as a failure with the
/// command, not as a job that runs out of time.
pub fn run_cli(
    url: &str,
    token: &str,
    home: &std::path::Path,
    args: &[String],
    stdin: &str,
) -> Output {
    let mut child = Command::new(env!("CARGO_BIN_EXE_coolify"))
        .args(args)
        .env("HOME", home)
        .env("APPDATA", home)
        .env("COOLIFY_URL", url)
        .env("COOLIFY_TOKEN", token)
        .env_remove("COOLIFY_STYLE")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    // A command that fails early can close stdin before it is written.
    let _ = child.stdin.take().unwrap().write_all(stdin.as_bytes());
    let read = |mut pipe: Box<dyn Read + Send>| {
        std::thread::spawn(move || {
            let mut bytes = Vec::new();
            let _ = pipe.read_to_end(&mut bytes);
            bytes
        })
    };
    let stdout = read(Box::new(child.stdout.take().unwrap()));
    let stderr = read(Box::new(child.stderr.take().unwrap()));
    let start = Instant::now();
    let status = loop {
        if let Some(status) = child.try_wait().unwrap() {
            break status;
        }
        if start.elapsed() > Duration::from_mins(15) {
            child.kill().unwrap();
            panic!("coolify {args:?} did not end in 15 minutes");
        }
        sleep(Duration::from_millis(5));
    };
    Output {
        status,
        stdout: stdout.join().unwrap(),
        stderr: stderr.join().unwrap(),
    }
}

/// Calls `check` every 3 seconds until it gives a value.
pub fn wait_for<T>(what: &str, minutes: u64, mut check: impl FnMut() -> Option<T>) -> T {
    let start = Instant::now();
    loop {
        if let Some(value) = check() {
            return value;
        }
        assert!(
            start.elapsed() < Duration::from_secs(60 * minutes),
            "No {what} after {minutes} minutes."
        );
        sleep(Duration::from_secs(3));
    }
}

/// The item of a list (an array of objects) with this field value.
pub fn find<'a>(list: &'a Value, key: &str, value: &str) -> Option<&'a Value> {
    list.as_array()
        .unwrap_or_else(|| panic!("not a list: {list}"))
        .iter()
        .find(|item| item[key] == value)
}

/// True if the list (an array of objects) has an item with this field value.
pub fn has(list: &Value, key: &str, value: &str) -> bool {
    find(list, key, value).is_some()
}

/// A small random number generator (xorshift), so a failed run can be
/// repeated: the seed comes from `FUZZ_SEED`, or from the clock.
pub struct Random(u64);

impl Random {
    /// Prints the seed, so the log of a failed run has it.
    pub fn new() -> Self {
        let seed = env::var("FUZZ_SEED")
            .ok()
            .and_then(|seed| seed.parse().ok())
            .unwrap_or_else(|| {
                let now = std::time::UNIX_EPOCH.elapsed().unwrap();
                now.as_secs() ^ u64::from(now.subsec_nanos()) << 20
            });
        eprintln!("FUZZ_SEED={seed}");
        Self(seed | 1)
    }

    pub fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    /// A number below `limit`.
    pub fn below(&mut self, limit: usize) -> usize {
        usize::try_from(self.next() % limit as u64).unwrap()
    }

    pub fn pick<'a, T>(&mut self, items: &'a [T]) -> &'a T {
        &items[self.below(items.len())]
    }

    /// Text of up to `longest` characters from every part of Unicode that
    /// causes trouble somewhere: control characters, quotes, shell and URL
    /// characters, combining marks, right-to-left text, and emoji.
    pub fn text(&mut self, longest: usize) -> String {
        const RANGES: &[(u32, u32)] = &[
            (0x20, 0x7e),
            (0x20, 0x7e),
            (0x20, 0x7e),
            (0x01, 0x1f),
            (0x7f, 0xff),
            (0x300, 0x36f),
            (0x400, 0x4ff),
            (0x5d0, 0x5ea),
            (0x2000, 0x206f),
            (0x4e00, 0x4eff),
            (0x1f600, 0x1f64f),
            (0xfe00, 0xfe0f),
        ];
        let length = self.below(longest + 1);
        (0..length)
            .filter_map(|_| {
                let (low, high) = *self.pick(RANGES);
                char::from_u32(low + u32::try_from(self.below((high - low + 1) as usize)).unwrap())
            })
            .collect()
    }
}

/// Text that breaks careless code: for names, values, and arguments.
pub const STRANGE: &[&str] = &[
    "two words",
    " lead and trail ",
    "tab\there",
    "line\nbreak",
    "carriage\r\nreturn",
    "ünï 日本 🚀",
    "e\u{301}\u{200d}\u{202e}rtl",
    "esc\u{1b}[31mred\u{1b}[0m\u{7}",
    "<script>alert(1)</script>",
    "a&b=c&amp;d",
    "quote\"'`",
    "semi; rm -rf x",
    "$(id) `id` ${HOME} $HOME",
    "../../etc/passwd",
    "a/b\\c",
    "per%cent %2F %00 %s %d",
    "q?x=1#frag",
    "{\"json\":[1,null]}",
    "' OR 1=1 --",
    "null",
    "true",
    "-1",
    "0",
    "99999999999999999999",
    "--help",
    "-",
    ".",
    "..",
    "*",
    "~",
];

/// What every command must do with any input: end with one of the exit
/// codes of the CLI (never a crash), and print nothing that moves the
/// cursor of a terminal. Returns the exit code.
pub fn check_exit(args: &[String], out: &Output) -> i32 {
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    let code = out
        .status
        .code()
        .unwrap_or_else(|| panic!("coolify {args:?} was killed: {stderr}"));
    assert!(
        (0..=6).contains(&code),
        "coolify {args:?} ended with {code}: {stderr}"
    );
    assert!(!stderr.contains("panicked"), "coolify {args:?}: {stderr}");
    // Text from a server or from the arguments is made safe for a terminal.
    // JSON on a pipe is the data as it is: it escapes the ASCII control
    // characters, and keeps the others. `api` prints an answer that is not
    // JSON as it is, like curl. Log text on a pipe is the log as it is,
    // like `docker logs`: the CLI drops its control characters only at a
    // terminal (tests/terminal.rs).
    let log_text = args.iter().take(3).any(|arg| arg == "logs")
        || args.iter().any(|arg| arg == "--follow" || arg == "-f")
        || args.starts_with(&["database".to_owned(), "import".to_owned()]);
    let json = args
        .windows(2)
        .any(|pair| pair[0] == "--format" && (pair[1] == "json" || pair[1] == "pretty"));
    if args.first().is_none_or(|command| command != "api") {
        for (name, text) in [("stdout", &stdout), ("stderr", &stderr)] {
            // JSON escapes the characters below U+0020 and keeps DEL and
            // the control characters above ASCII.
            let allowed = |c: char| {
                matches!(c, '\n' | '\t' | '\r')
                    || (json && name == "stdout" && c >= '\u{7f}')
                    || (log_text && name == "stdout")
            };
            let unsafe_char = text.chars().find(|&c| c.is_control() && !allowed(c));
            assert!(
                unsafe_char.is_none(),
                "coolify {args:?} printed the control character {unsafe_char:?} on {name}: {text:?}"
            );
        }
    }
    code
}

/// `check_exit`, and with `--format json` among the arguments: JSON on
/// stdout after a success, and one JSON error line on stderr after a
/// failure. Returns the exit code.
pub fn check_output(args: &[String], out: &Output) -> i32 {
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    let code = check_exit(args, out);
    let json = args
        .windows(2)
        .any(|pair| pair[0] == "--format" && pair[1] == "json");
    if json && code == 0 && !stdout.trim().is_empty() {
        for line in stdout.lines() {
            serde_json::from_str::<Value>(line)
                .unwrap_or_else(|e| panic!("coolify {args:?} printed no JSON ({e}): {line}"));
        }
    }
    // Usage errors (2) are plain text; every other error is one JSON line.
    if json && code != 0 && code != 2 {
        let error: Value = serde_json::from_str(stderr.lines().last().unwrap_or_default())
            .unwrap_or_else(|e| panic!("coolify {args:?} printed no JSON error ({e}): {stderr}"));
        assert!(
            error["error"]["kind"].is_string(),
            "coolify {args:?}: {stderr}"
        );
        assert!(
            error["error"]["message"].is_string(),
            "coolify {args:?}: {stderr}"
        );
    }
    code
}

impl Live {
    /// Runs a command with input that may be refused, and checks what
    /// every command must do (`check_output`). Returns the exit code and
    /// stdout.
    pub fn any_in(&self, args: impl Args, stdin: &str) -> (i32, String) {
        let args = args.args();
        let out = self.run_in(args.clone(), stdin);
        let code = check_output(&args, &out);
        (code, String::from_utf8_lossy(&out.stdout).into_owned())
    }

    pub fn any(&self, args: impl Args) -> (i32, String) {
        self.any_in(args, "")
    }
}

/// Every row of a plain table has as many cells as its header.
pub fn check_table(table: &str) {
    let mut lines = table.lines();
    let Some(header) = lines.next() else { return };
    let cells = header.matches('\t').count();
    for line in lines {
        assert_eq!(
            line.matches('\t').count(),
            cells,
            "a broken row: {line:?} in {table:?}"
        );
    }
}

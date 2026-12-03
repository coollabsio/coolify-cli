//! Every command against the API schema of Coolify (`openapi/coolify.json`).
//!
//! The test runs each command of `llms-full.txt` once with every flag, and
//! once with only the flags that it needs. A test server records what the
//! CLI sends and answers from the schema. Each request must be one that
//! the schema has: the method and the path, each query parameter, and each
//! field of the body. So a wrong path or a wrong field name in any command
//! fails here, also for the commands that no other test can run (those
//! that need an account at a cloud provider, for example). And with the
//! answer of the schema, each command must end with success.
mod common;

use common::{Cli, Flag, commands};
use serde_json::{Map, Value, json};
use std::{
    collections::BTreeSet,
    fs,
    io::{BufRead, BufReader, Read, Write},
    net::TcpListener,
    path::Path,
    process::{Command, Stdio},
    sync::{Arc, Mutex},
    thread,
    time::{Duration, Instant},
};
use tempfile::tempdir;

/// The API schema.
struct Schema {
    document: Value,
    /// The method, the parts of the path, and the operation.
    operations: Vec<(String, Vec<String>, Value)>,
}

impl Schema {
    fn load() -> Self {
        let text = fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/openapi/coolify.json"))
            .unwrap();
        let document: Value = serde_json::from_str(&text).unwrap();
        let mut operations = Vec::new();
        for (path, item) in document["paths"].as_object().unwrap() {
            let parts: Vec<String> = path
                .trim_matches('/')
                .split('/')
                .map(str::to_owned)
                .collect();
            for (method, operation) in item.as_object().unwrap() {
                if !operation.is_object() || method == "parameters" {
                    continue;
                }
                let mut operation = operation.clone();
                // The parameters of the path belong to each of its methods.
                if let Some(shared) = item["parameters"].as_array() {
                    let mut all = shared.clone();
                    all.extend(
                        operation["parameters"]
                            .as_array()
                            .cloned()
                            .unwrap_or_default(),
                    );
                    operation["parameters"] = Value::Array(all);
                }
                operations.push((method.to_uppercase(), parts.clone(), operation));
            }
        }
        Self {
            document,
            operations,
        }
    }

    /// The value that a `$ref` points to.
    fn resolve<'a>(&'a self, value: &'a Value) -> &'a Value {
        let mut value = value;
        while let Some(reference) = value["$ref"].as_str() {
            value = reference
                .trim_start_matches("#/")
                .split('/')
                .fold(&self.document, |at, part| &at[part]);
        }
        value
    }

    /// The operation for a request: the path with the most fixed parts
    /// wins (`/servers/hetzner` before `/servers/{uuid}`).
    fn operation(&self, method: &str, path: &str) -> Option<&Value> {
        let parts: Vec<&str> = path.trim_matches('/').split('/').collect();
        self.operations
            .iter()
            .filter(|(m, template, _)| {
                m == method
                    && template.len() == parts.len()
                    && template
                        .iter()
                        .zip(&parts)
                        .all(|(t, p)| t.starts_with('{') || t == p)
            })
            .max_by_key(|(_, template, _)| template.iter().filter(|t| !t.starts_with('{')).count())
            .map(|(_, _, operation)| operation)
    }

    /// Every property of a schema, through `$ref`, `allOf`, `oneOf`, and
    /// `anyOf`. `None` when the schema lists no properties (any field goes).
    fn properties(&self, schema: &Value) -> Option<BTreeSet<String>> {
        let schema = self.resolve(schema);
        let mut names: Option<BTreeSet<String>> = schema["properties"]
            .as_object()
            .map(|properties| properties.keys().cloned().collect());
        for group in ["allOf", "oneOf", "anyOf"] {
            for part in schema[group].as_array().into_iter().flatten() {
                if let Some(more) = self.properties(part) {
                    names.get_or_insert_with(BTreeSet::new).extend(more);
                }
            }
        }
        names
    }

    /// A value that fits a schema: `a1` for text, 1 for a number, and one
    /// item for a list.
    fn example(&self, schema: &Value, depth: usize) -> Value {
        let schema = self.resolve(schema);
        if depth > 6 {
            return Value::Null;
        }
        if let Some(first) = schema["enum"].as_array().and_then(|values| values.first()) {
            return first.clone();
        }
        for group in ["allOf", "oneOf", "anyOf"] {
            if let Some(first) = schema[group].as_array().and_then(|parts| parts.first()) {
                return self.example(first, depth + 1);
            }
        }
        let kind = match &schema["type"] {
            Value::String(kind) => kind.as_str(),
            Value::Array(kinds) => kinds
                .iter()
                .filter_map(Value::as_str)
                .find(|kind| *kind != "null")
                .unwrap_or("null"),
            _ if schema["properties"].is_object() => "object",
            _ => "string",
        };
        match kind {
            "object" => {
                let mut object = Map::new();
                for (name, property) in schema["properties"].as_object().into_iter().flatten() {
                    object.insert(name.clone(), self.example(property, depth + 1));
                }
                Value::Object(object)
            }
            "array" => json!([self.example(&schema["items"], depth + 1)]),
            "integer" | "number" => json!(1),
            "boolean" => json!(true),
            "null" => Value::Null,
            _ => json!("a1"),
        }
    }

    /// The answer of the schema for an operation.
    fn answer(&self, operation: &Value) -> Value {
        ["200", "201", "202"]
            .iter()
            .map(|status| &operation["responses"][status]["content"]["application/json"]["schema"])
            .find(|schema| schema.is_object())
            .map_or_else(
                || json!({"uuid": "a1", "message": "ok"}),
                |schema| self.example(schema, 0),
            )
    }
}

/// One request that the CLI sent.
#[derive(Clone)]
struct Request {
    method: String,
    /// Without `/api/v1` and the query.
    path: String,
    query: Vec<String>,
    body: String,
}

/// A server that records each request and answers it from the schema.
fn server(schema: Arc<Schema>) -> (String, Arc<Mutex<Vec<Request>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let seen = Arc::new(Mutex::new(Vec::new()));
    let shared = Arc::clone(&seen);
    thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(stream) = stream else { continue };
            let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
            let mut reader = BufReader::new(&stream);
            let mut first = String::new();
            let _ = reader.read_line(&mut first);
            let mut length = 0;
            loop {
                let mut line = String::new();
                if reader.read_line(&mut line).unwrap_or(0) == 0 || line.trim_end().is_empty() {
                    break;
                }
                if let Some((name, value)) = line.split_once(':')
                    && name.eq_ignore_ascii_case("content-length")
                {
                    length = value.trim().parse().unwrap_or(0);
                }
            }
            let mut body = vec![0; length];
            let _ = reader.read_exact(&mut body);
            let mut words = first.split(' ');
            let method = words.next().unwrap_or_default().to_owned();
            let target = words.next().unwrap_or_default();
            let (path, query) = target.split_once('?').unwrap_or((target, ""));
            let path = path.strip_prefix("/api/v1").unwrap_or(path).to_owned();
            let request = Request {
                method,
                path,
                query: query
                    .split('&')
                    .filter(|pair| !pair.is_empty())
                    .map(|pair| pair.split('=').next().unwrap_or_default().to_owned())
                    .collect(),
                body: String::from_utf8_lossy(&body).into_owned(),
            };
            let (status, answer) = match schema.operation(&request.method, &request.path) {
                Some(operation) => ("200 OK", schema.answer(operation).to_string()),
                None => (
                    "404 Not Found",
                    json!({"message": "Not in the schema."}).to_string(),
                ),
            };
            shared.lock().unwrap().push(request);
            let head = format!(
                "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                answer.len()
            );
            let _ = (&stream).write_all(head.as_bytes());
            let _ = (&stream).write_all(answer.as_bytes());
        }
    });
    (url, seen)
}

/// Runs the CLI and returns its exit code and what it wrote to stderr, or
/// `None` after 20 seconds.
fn run(home: &Path, url: &str, args: &[String]) -> Option<(i32, String)> {
    let mut child = Command::new(env!("CARGO_BIN_EXE_coolify"))
        .args(args)
        .current_dir(home)
        .env("HOME", home)
        .env("APPDATA", home)
        .env("COOLIFY_URL", url)
        .env("COOLIFY_TOKEN", "1|contract")
        .env_remove("COOLIFY_STYLE")
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    // For the commands that read a secret or a file from stdin.
    let _ = child.stdin.take().unwrap().write_all(b"KEY=value");
    let mut pipe = child.stderr.take().unwrap();
    let stderr = thread::spawn(move || {
        let mut text = String::new();
        let _ = pipe.read_to_string(&mut text);
        text
    });
    let start = Instant::now();
    loop {
        if let Some(status) = child.try_wait().unwrap() {
            return Some((status.code().unwrap_or(-1), stderr.join().unwrap()));
        }
        if start.elapsed() > Duration::from_secs(20) {
            child.kill().unwrap();
            child.wait().unwrap();
            return None;
        }
        thread::sleep(Duration::from_millis(2));
    }
}

/// A value that the CLI takes for a flag. The server takes any value.
fn value(flag: &Flag, file: &str) -> String {
    if let Some(first) = flag.choices.first() {
        return first.clone();
    }
    // A file that the command writes: not the file that others read.
    if flag.name == "--output" {
        let output = Path::new(file).with_file_name("output.json");
        return output.to_str().unwrap_or(file).to_owned();
    }
    if flag.value_name == "FILE" || flag.name.ends_with("-file") {
        return file.to_owned();
    }
    if flag.value_name.contains('=') {
        return "web=https://a.example.com".to_owned();
    }
    match flag.name.as_str() {
        "--domains" | "--url" | "--html-url" | "--api-url" | "--wildcard-domain" | "--endpoint" => {
            "https://a.example.com"
        }
        "--frequency" | "--disk-usage-check-frequency" => "daily",
        "--ports-mappings" => "8080:80",
        "--mount-path" | "--fs-path" | "--base-directory" | "--publish-directory" => "/data",
        "--metadata" => r#"{"a":"b"}"#,
        "--commit" => "0123456789abcdef0123456789abcdef01234567",
        "--public-ipv4" | "--ip" => "203.0.113.7",
        "--public-ipv6" => "2001:db8::1",
        _ => "1",
    }
    .to_owned()
}

/// The flags that every command has, and the ones that send any field or
/// that keep a command running.
const NOT_TESTED: &[&str] = &[
    "--help",
    "--version",
    "--context",
    "--insecure",
    "--format",
    "--quiet",
    "--verbose",
    "--debug",
    "--style",
    "--show-sensitive",
    "--follow",
    "--wait",
    "--json",
    "--set",
    "--input",
    "--field",
    "--raw-field",
];

/// The command line of a command: with every flag, or with only the flags
/// that it needs. `text` is the value of each argument without a list of
/// choices: most take a UUID, some a number, and some a file.
fn arguments(command: &Cli, flags: Flags, text: &str, file: &str) -> Vec<String> {
    let mut args = command.path.clone();
    for (choices, name) in command.positionals.iter().zip(&command.positional_names) {
        let text = match name.as_str() {
            // `api` takes any path: give it one that the schema has.
            "PATH" if command.path == ["api"] => "/version",
            "FILE" => file,
            // The home folder of the test, with a file in it.
            "FOLDER" => Path::new(file)
                .parent()
                .and_then(Path::to_str)
                .unwrap_or(file),
            "REPOSITORY" | "REPO" => "owner/name",
            _ => text,
        };
        args.push(choices.first().cloned().unwrap_or_else(|| text.to_owned()));
    }
    // The words of a command (`exec`) take in all that follows them, so
    // the flags go before it.
    let command_words = command
        .positional_names
        .last()
        .is_some_and(|name| name == "COMMAND")
        .then(|| args.pop())
        .flatten();
    let mut one_more = flags == Flags::NeededAndOne;
    for flag in &command.flags {
        let needed = flag.required || flag.name == "--yes";
        // A command that takes its fields only as JSON gets one field.
        if flag.name == "--json" && flag.required {
            args.extend(["--json".to_owned(), r#"{"clitest":1}"#.to_owned()]);
            continue;
        }
        if NOT_TESTED.contains(&flag.name.as_str()) {
            continue;
        }
        let extra = !needed && one_more;
        if !(needed || flags == Flags::Every || extra) {
            continue;
        }
        one_more &= !extra;
        args.push(flag.name.clone());
        if flag.takes_value && !flag.optional_value {
            args.push(value(flag, file));
        }
    }
    args.extend(command_words);
    args
}

/// Which flags a command line gets.
#[derive(Clone, Copy, PartialEq)]
enum Flags {
    Every,
    /// Only the flags that the command needs.
    Needed,
    /// Those, and the first other flag: for a command that needs "one or
    /// more" flags.
    NeededAndOne,
}

/// What is wrong with a request, by the schema: nothing, or one line for
/// each problem.
fn problems(schema: &Schema, request: &Request, any_fields: bool) -> Vec<String> {
    let name = format!("{} {}", request.method, request.path);
    let Some(operation) = schema.operation(&request.method, &request.path) else {
        return vec![format!("{name}: not in the schema")];
    };
    let mut found = Vec::new();
    let parameters: BTreeSet<&str> = operation["parameters"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|parameter| schema.resolve(parameter))
        .filter(|parameter| parameter["in"] == "query")
        .filter_map(|parameter| parameter["name"].as_str())
        .collect();
    for key in &request.query {
        if !parameters.contains(key.as_str()) {
            found.push(format!(
                "{name}: the query parameter {key} is not in the schema"
            ));
        }
    }
    let body = &operation["requestBody"]["content"]["application/json"]["schema"];
    if any_fields {
        return found;
    }
    if let (Some(properties), Ok(Value::Object(sent))) = (
        schema.properties(body),
        serde_json::from_str::<Value>(&request.body),
    ) {
        for key in sent.keys() {
            if !properties.contains(key) {
                found.push(format!("{name}: the field {key} is not in the schema"));
            }
        }
    }
    found
}

/// The differences between the CLI and the schema that are known, each
/// with its reason. A new line here needs a reason too.
const KNOWN: &[&str] = &[
    // The controller takes these fields of a variable (`is_runtime`,
    // `is_buildtime`, `comment`), and a live test reads them back.
    "app env create: POST /applications/a1/envs: the field comment is not in the schema",
    "app env create: POST /applications/a1/envs: the field is_buildtime is not in the schema",
    "app env create: POST /applications/a1/envs: the field is_runtime is not in the schema",
    "app env update: PATCH /applications/a1/envs: the field comment is not in the schema",
    "app env update: PATCH /applications/a1/envs: the field is_buildtime is not in the schema",
    "app env update: PATCH /applications/a1/envs: the field is_runtime is not in the schema",
    // The controllers of these providers need the token as this query
    // parameter, as Hetzner and DigitalOcean do; the schema lists none.
    "server hostinger catalog: GET /hostinger/catalog: the query parameter cloud_provider_token_uuid is not in the schema",
    "server hostinger data-centers: GET /hostinger/data-centers: the query parameter cloud_provider_token_uuid is not in the schema",
    "server hostinger post-install-scripts: GET /hostinger/post-install-scripts: the query parameter cloud_provider_token_uuid is not in the schema",
    "server hostinger ssh-keys: GET /hostinger/ssh-keys: the query parameter cloud_provider_token_uuid is not in the schema",
    "server hostinger templates: GET /hostinger/templates: the query parameter cloud_provider_token_uuid is not in the schema",
    "server vultr os: GET /vultr/os: the query parameter cloud_provider_token_uuid is not in the schema",
    "server vultr plans: GET /vultr/plans: the query parameter cloud_provider_token_uuid is not in the schema",
    "server vultr regions: GET /vultr/regions: the query parameter cloud_provider_token_uuid is not in the schema",
    "server vultr ssh-keys: GET /vultr/ssh-keys: the query parameter cloud_provider_token_uuid is not in the schema",
    // The controller takes the fields of a git link; the schema of the
    // request lists only those of an api link.
    "config link create: POST /config/links: the field branch is not in the schema",
    "config link create: POST /config/links: the field file_path is not in the schema",
    "config link create: POST /config/links: the field repository is not in the schema",
    "config link create: POST /config/links: the field source_type is not in the schema",
    "config link create: POST /config/links: the field source_uuid is not in the schema",
];

/// The commands that send a request but can't end with success here.
const NO_SUCCESS: &[&str] = &[
    // The schema has no shape for the answer of these (or a wrong one: text
    // for the list of backups), so the test server can't make one. The
    // live tests read the real answers of the first six.
    "app destinations list",
    // The exit code in the answer of the schema isn't 0, and exec ends
    // with the exit code of the command.
    "app exec",
    "server exec",
    // The status in the answer of the schema isn't one that ends well.
    "service activity",
    "cloud-init list",
    "config revisions",
    "database backup list",
    "shared-env environment list",
    "shared-env project list",
    "shared-env server list",
    "shared-env team list",
    "server digitalocean images",
    "server digitalocean regions",
    "server digitalocean sizes",
    "server digitalocean ssh-keys",
    "server hostinger catalog",
    "server hostinger data-centers",
    "server hostinger post-install-scripts",
    "server hostinger ssh-keys",
    "server hostinger templates",
    "server vultr os",
    "server vultr plans",
    "server vultr regions",
    "server vultr ssh-keys",
    // An upload needs answers that count its parts, and `import start`
    // takes a file or an upload, not both.
    "database import start",
    "database import upload",
    "service database import start",
    "service database import upload",
];

/// The commands that send no request in this test.
const NO_REQUEST: &[&str] = &[
    // They work on this machine only.
    "completion",
    "style",
    "version",
    // It prints the path of the config file.
    "config",
    // They read and change the config file, which is empty here.
    "context delete",
    "context get",
    "context current",
    "context list",
    "context use",
];

/// What one command did over all its command lines.
#[derive(Default)]
struct Outcome {
    /// The requests that it sent.
    sent: usize,
    /// One command line ended with success.
    worked: bool,
    /// The command line with every flag ended with success.
    worked_with_every_flag: bool,
    /// What is wrong with its requests, by the schema.
    wrong: Vec<String>,
    /// The first line of its last error.
    said: String,
}

/// The test bench: the schema, its server, and a home folder with a file.
struct Bench {
    schema: Arc<Schema>,
    url: String,
    seen: Arc<Mutex<Vec<Request>>>,
    home: tempfile::TempDir,
    file: String,
}

impl Bench {
    fn new() -> Self {
        let schema = Arc::new(Schema::load());
        let (url, seen) = server(Arc::clone(&schema));
        let home = tempdir().unwrap();
        let file = home.path().join("file.txt");
        fs::write(&file, "KEY=value\n").unwrap();
        let file = file.to_str().unwrap().to_owned();
        Self {
            schema,
            url,
            seen,
            home,
            file,
        }
    }

    /// True for a group of commands (`coolify app`): it has no request of
    /// its own.
    fn is_group(&self, command: &Cli) -> bool {
        let plain = command.positionals.is_empty()
            && command
                .flags
                .iter()
                .all(|flag| NOT_TESTED.contains(&flag.name.as_str()));
        if !plain {
            return false;
        }
        self.seen.lock().unwrap().clear();
        let probe = run(self.home.path(), &self.url, &command.path);
        probe.is_some_and(|(code, _)| code == 2) && self.seen.lock().unwrap().is_empty()
    }

    /// Runs a command with each set of flags, and checks each request.
    fn exercise(&self, command: &Cli) -> Outcome {
        let mut outcome = Outcome::default();
        // Most arguments are a UUID; when the command sends nothing, try a
        // number.
        for text in ["a1", "1"] {
            for flags in [Flags::Every, Flags::Needed, Flags::NeededAndOne] {
                self.seen.lock().unwrap().clear();
                let args = arguments(command, flags, text, &self.file);
                let (code, stderr) = run(self.home.path(), &self.url, &args)
                    .unwrap_or_else(|| panic!("coolify {args:?} did not end"));
                assert!(
                    (0..=6).contains(&code),
                    "coolify {args:?} ended with {code}: {stderr}"
                );
                let recorded = self.seen.lock().unwrap().clone();
                outcome.worked |= code == 0;
                outcome.worked_with_every_flag |= flags == Flags::Every && code == 0;
                outcome.sent += recorded.len();
                let any_fields = args.iter().any(|arg| arg == "--json");
                for request in &recorded {
                    outcome
                        .wrong
                        .extend(problems(&self.schema, request, any_fields));
                }
                outcome.said = stderr
                    .lines()
                    .next()
                    .unwrap_or_default()
                    .chars()
                    .take(110)
                    .collect();
            }
            if outcome.sent > 0 {
                break;
            }
        }
        outcome
    }
}

/// The names of a list, as a set.
fn set(names: &[&str]) -> BTreeSet<String> {
    names.iter().map(|&name| name.to_owned()).collect()
}

#[test]
fn every_request_is_in_the_api_schema() {
    let bench = Bench::new();
    let mut wrong = BTreeSet::new();
    // The commands that sent no request, and those that sent one and never
    // ended with success.
    let (mut silent, mut unread) = (BTreeSet::new(), BTreeSet::new());
    let mut said = Vec::new();
    let (mut tested, mut with_every_flag, mut requests) = (0, 0, 0);
    for command in commands() {
        if bench.is_group(&command) {
            continue;
        }
        let name = command.path.join(" ");
        let outcome = bench.exercise(&command);
        tested += 1;
        requests += outcome.sent;
        with_every_flag += usize::from(outcome.worked_with_every_flag);
        wrong.extend(
            outcome
                .wrong
                .iter()
                .map(|problem| format!("{name}: {problem}")),
        );
        if outcome.sent == 0 {
            silent.insert(name.clone());
        } else if !outcome.worked {
            unread.insert(name.clone());
        }
        if !outcome.worked {
            said.push(format!("{name}: {}", outcome.said));
        }
    }
    eprintln!(
        "{tested} commands, {requests} requests, {with_every_flag} commands ran with every flag, {} sent nothing",
        silent.len()
    );

    let known = set(KNOWN);
    let new: Vec<&String> = wrong.difference(&known).collect();
    assert!(
        new.is_empty(),
        "requests that the API schema does not have: {new:#?}"
    );
    let gone: Vec<&String> = known.difference(&wrong).collect();
    assert!(
        gone.is_empty(),
        "these known differences are gone; take them out of KNOWN: {gone:#?}"
    );
    assert_eq!(
        silent,
        set(NO_REQUEST),
        "the commands that send no request changed. What each said: {said:#?}"
    );
    // With the answer of the schema, every other command ends with success:
    // the CLI can read what the schema promises.
    assert_eq!(
        unread,
        set(NO_SUCCESS),
        "the commands that can't work with the answer of the schema changed. What each said: {said:#?}"
    );
}

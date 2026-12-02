//! Live tests with strange and random input: text that breaks careless
//! code goes through the CLI into a real Coolify and comes back. Coolify
//! may refuse it, with a reason; what it takes must come back as it went
//! in, and no output may break a table or a terminal.
//!
//! `LIVE_RANDOM` sets how many random texts each test adds to the fixed
//! ones (CI uses more than the default). `FUZZ_SEED` repeats a run.
mod live;

use live::{Live, Random, STRANGE, check_table, find};
use serde_json::Value;

fn random_count() -> usize {
    std::env::var("LIVE_RANDOM")
        .ok()
        .and_then(|count| count.parse().ok())
        .unwrap_or(8)
}

/// The fixed strange texts, and random ones of up to `longest` characters.
fn texts(random: &mut Random, longest: usize) -> Vec<String> {
    let mut texts: Vec<String> = STRANGE.iter().map(|&text| text.to_owned()).collect();
    texts.extend((0..random_count()).map(|_| random.text(longest)));
    texts
}

/// What Coolify keeps of a text field: its `TrimStrings` middleware (Laravel's
/// `Str::trim`) takes whitespace and the characters of
/// `Str::INVISIBLE_CHARACTERS` off both ends, such as U+200D and U+206D.
fn coolify_trim(text: &str) -> &str {
    text.trim_matches(|c: char| {
        c.is_whitespace()
            || matches!(c, '\u{ad}' | '\u{34f}' | '\u{61c}' | '\u{115f}' | '\u{1160}' | '\u{17b4}'
                | '\u{17b5}' | '\u{180e}' | '\u{200b}'..='\u{200f}' | '\u{2060}'..='\u{2065}'
                | '\u{206a}'..='\u{206f}' | '\u{2800}' | '\u{3164}' | '\u{feff}' | '\u{ffa0}'
                | '\u{1d159}' | '\u{1d173}'..='\u{1d17a}' | '\u{e0020}')
    })
}

/// Names that Coolify refuses give an error with the reason; names that it
/// takes come back as they were sent, without what `coolify_trim` takes off.
#[test]
fn strange_project_names() {
    let Some(live) = Live::start() else { return };
    let mut random = Random::new();
    let mut names: Vec<String> = texts(&mut random, 40);
    names.push("x".repeat(255));
    names.push("x".repeat(256));
    for name in names {
        let (code, stdout) = live.any([
            "project",
            "create",
            &format!("--name={name}"),
            "--format",
            "json",
        ]);
        assert!(code == 0 || code == 1 || code == 2, "{name:?}: exit {code}");
        if code != 0 {
            continue;
        }
        let project = serde_json::from_str::<Value>(&stdout).unwrap()["uuid"]
            .as_str()
            .unwrap()
            .to_owned();
        live.later(format!("project delete {project} --yes"));
        let saved = live.json(format!("project get {project}"));
        assert_eq!(
            saved["name"].as_str().unwrap(),
            coolify_trim(&name),
            "{name:?}"
        );
        // The name can't break the table or the terminal.
        check_table(&live.any("project list").1);
        live.any(format!("project get {project}"));
        live.ok(format!("project delete {project} --yes"));
    }
}

/// Text that is not a UUID never reaches another endpoint: it is "not
/// found", or refused before a request.
#[test]
fn strange_identifiers_are_not_found() {
    let Some(live) = Live::start() else { return };
    let mut random = Random::new();
    let mut identifiers = texts(&mut random, 30);
    identifiers.extend(
        [
            "../servers",
            "..%2Fservers",
            "x/../../servers",
            "servers?x=1",
            "%2e%2e",
        ]
        .map(str::to_owned),
    );
    for identifier in identifiers {
        for command in [
            "project get",
            "app get",
            "database get",
            "service get",
            "server get",
            "private-key get",
            "deploy get",
        ] {
            let mut args: Vec<&str> = command.split(' ').collect();
            args.extend(["--format", "json", "--", &identifier]);
            let (code, stdout) = live.any(args.as_slice());
            assert!(
                matches!(code, 1 | 2 | 3 | 5),
                "{command} {identifier:?}: exit {code}: {stdout}"
            );
        }
    }
}

/// Checks that Coolify saved the value that was sent. Coolify changes two
/// things itself: an empty value is saved as none, and a value of one line
/// loses the line breaks around it (a paste often adds them). A value of
/// more lines, such as a private key, is kept as it is.
///
/// A Coolify before 4.7 (`trims`) removes more: spaces and invisible
/// characters at the ends of a value, and in a value of more lines also
/// some inside. There the check is that every visible character is still
/// there, in its order, and that no space stayed at an end.
fn same_value(sent: &str, saved: &Value, what: &str, trims: bool) {
    if trims {
        let saved = saved.as_str().unwrap_or_default();
        let invisible = |c: &char| {
            c.is_whitespace()
                || c.is_control()
                || matches!(c, '\u{ad}' | '\u{34f}' | '\u{61c}' | '\u{180e}' | '\u{200b}'..='\u{200f}'
                    | '\u{2060}'..='\u{206f}' | '\u{2800}' | '\u{3164}' | '\u{feff}')
        };
        let visible = |text: &str| text.chars().filter(|c| !invisible(c)).collect::<String>();
        assert_eq!(visible(saved), visible(sent), "{what}");
        assert_eq!(
            saved,
            saved.trim_matches(' '),
            "{what}: a space stayed at an end"
        );
        return;
    }
    let one_line = sent.trim_matches(['\r', '\n']);
    let sent = if one_line.contains('\n') {
        sent
    } else {
        one_line
    };
    if sent.is_empty() {
        assert!(
            saved.is_null() || saved == "",
            "{what}: came back as {saved}"
        );
    } else {
        assert_eq!(saved.as_str(), Some(sent), "{what}");
    }
}

/// A value of a variable comes back as it went in: no shell, no template,
/// and no encoding on the way changes it.
#[test]
fn variable_values_come_back_as_they_went_in() {
    let Some(live) = Live::start() else { return };
    let mut random = Random::new();
    let app = live.create(format!(
        "app create dockerimage {} --name {} --docker-registry-image-name nginx --ports-exposes 80",
        live.place("values"),
        Live::name("values")
    ));
    live.later(format!("app delete {app} --yes --no-docker-cleanup"));
    let trims = live.older_than(4, 7);
    let mut values = texts(&mut random, 300);
    values.extend([
        "x".repeat(20_000),
        "line\n".repeat(200),
        // One line with line breaks around it, and a file of more lines:
        // Coolify cleans the first and keeps the second as it is.
        "\n\nnew lines at both ends\n\n".to_owned(),
        "\n-----BEGIN KEY-----\nabc\n-----END KEY-----\n\n".to_owned(),
        " \t ".to_owned(),
        "=".to_owned(),
        "\\n\\t\\\\".to_owned(),
    ]);
    for (index, value) in values.iter().enumerate() {
        let key = format!("VALUE_{index}");
        let mut args = vec![
            "app",
            "env",
            "create",
            &app,
            "--key",
            &key,
            "--value",
            "-",
            "--is-literal",
        ];
        if value.contains('\n') {
            args.push("--is-multiline");
        }
        live.ok_in(args.as_slice(), value);
        let saved = live.json(format!("app env get {app} {key} --show-sensitive"));
        // A value from stdin loses the one new line at its end, as with `echo`.
        let sent = value
            .strip_suffix("\r\n")
            .or_else(|| value.strip_suffix('\n'))
            .unwrap_or(value);
        same_value(sent, &saved["value"], value, trims);
        // The hidden form shows nothing of it. A value that Coolify saved
        // as none has nothing to hide.
        let hidden = live.json(format!("app env get {app} {key}"));
        if saved["value"].is_null() {
            assert!(hidden["value"].is_null(), "{value:?}");
        } else {
            assert_eq!(hidden["value"], "********", "{value:?}");
        }
    }
    // No value can break the tables, also when it shows.
    check_table(&live.any(format!("app env list {app}")).1);
    check_table(&live.any(format!("app env list {app} --show-sensitive")).1);
    live.any(format!("app env get {app} VALUE_7 --show-sensitive"));
}

/// A `.env` file with random values in quotes: every pair arrives.
#[test]
fn env_files_arrive_complete() {
    let Some(live) = Live::start() else { return };
    let mut random = Random::new();
    let app = live.create(format!(
        "app create dockerimage {} --name {} --docker-registry-image-name nginx --ports-exposes 80",
        live.place("envfile"),
        Live::name("envfile")
    ));
    live.later(format!("app delete {app} --yes --no-docker-cleanup"));
    let trims = live.older_than(4, 7);
    let mut file = String::from("\u{feff}# made by a test\n\n");
    let mut pairs = Vec::new();
    for index in 0..20 + random_count() {
        // Any text without the quote of its line, a new line included.
        let quote = if random.below(2) == 0 { '"' } else { '\'' };
        let value: String = random
            .text(60)
            .chars()
            .filter(|&c| c != quote && c != '\r' && (c == '\n' || !c.is_control()))
            .collect();
        let key = format!("FILE_{index}");
        let export = if random.below(4) == 0 { "export " } else { "" };
        let ending = if value.contains('\n') || random.below(2) == 0 {
            "\n"
        } else {
            "\r\n"
        };
        file += &[
            export,
            &key,
            "=",
            &quote.to_string(),
            &value,
            &quote.to_string(),
            ending,
        ]
        .concat();
        pairs.push((key, value));
    }
    file.push_str("PLAIN=no quotes # with a note\nEMPTY=\n");
    live.ok_in(format!("app env sync {app} --file - --is-literal"), &file);
    let saved = live.json(format!("app env list {app} --show-sensitive"));
    for (key, value) in &pairs {
        let found = find(&saved, "key", key)
            .unwrap_or_else(|| panic!("{key} is not there. The file: {file:?}"));
        same_value(
            value,
            &found["value"],
            &format!("{key} of the file {file:?}"),
            trims,
        );
    }
    // A value without quotes goes to the end of its line, as in the Go
    // CLI: a # can be part of a value (a URL with a fragment).
    assert_eq!(
        find(&saved, "key", "PLAIN").unwrap()["value"],
        "no quotes # with a note"
    );
    // The same file again changes nothing and adds nothing.
    live.ok_in(format!("app env sync {app} --file - --is-literal"), &file);
    let again = live.json(format!("app env list {app} --show-sensitive"));
    assert_eq!(
        again.as_array().unwrap().len(),
        saved.as_array().unwrap().len()
    );
}

/// Names for environments and tags. An environment is found again by the
/// name that Coolify saved, whatever characters it has: the CLI puts the
/// name into the URL path.
#[test]
fn strange_environment_and_tag_names() {
    let Some(live) = Live::start() else { return };
    let mut random = Random::new();
    let project = live.project("names");
    for name in texts(&mut random, 30) {
        let before = live.json(format!("project environments list {project}"));
        let (code, _) = live.any([
            "project",
            "environments",
            "create",
            &project,
            &format!("--name={name}"),
            "--format",
            "json",
        ]);
        assert!(matches!(code, 0..=2), "{name:?}: exit {code}");
        if code != 0 {
            continue;
        }
        let after = live.json(format!("project environments list {project}"));
        let saved: Vec<&Value> = after
            .as_array()
            .unwrap()
            .iter()
            .filter(|item| find(&before, "uuid", item["uuid"].as_str().unwrap()).is_none())
            .collect();
        assert_eq!(saved.len(), 1, "{name:?} made {} environments", saved.len());
        let saved_name = saved[0]["name"].as_str().unwrap().to_owned();
        // Coolify changes some names (lower case, no slashes). What it saved
        // is the name to find the environment by.
        check_table(&live.any(format!("project environments list {project}")).1);
        // A slash can't be in a URL path, also not encoded: Coolify answers
        // "not found". The UUID always works.
        let uuid = saved[0]["uuid"].as_str().unwrap();
        // The web server of Coolify also refuses a path with a part that
        // starts with a dot (403).
        if !saved_name.contains('/') && !saved_name.starts_with('.') {
            let found = live.ok([
                "project",
                "environments",
                "get",
                &project,
                "--format",
                "json",
                "--",
                &saved_name,
            ]);
            let found: Value = serde_json::from_str(&found).unwrap();
            assert_eq!(found["uuid"], uuid, "{name:?}");
        }
        live.ok(format!(
            "project environments delete {project} {uuid} --yes"
        ));
    }

    for name in texts(&mut random, 30) {
        let (code, stdout) = live.any([
            "tag",
            "create",
            &format!("--name={name}"),
            "--format",
            "json",
        ]);
        assert!(matches!(code, 0..=2), "{name:?}: exit {code}");
        if code != 0 {
            continue;
        }
        let tag = serde_json::from_str::<Value>(&stdout).unwrap()["uuid"]
            .as_str()
            .unwrap()
            .to_owned();
        live.later(format!("tag delete {tag} --yes"));
        check_table(&live.any("tag list").1);
        live.ok(format!("tag delete {tag} --yes"));
    }
}

/// Fields with numbers, booleans, and long text: what Coolify refuses
/// gives its reason, and what it takes is what was sent.
#[test]
fn strange_field_values() {
    let Some(live) = Live::start() else { return };
    let mut random = Random::new();
    let project = live.project("fields");
    for description in texts(&mut random, 500) {
        let (code, _) = live.any([
            "project",
            "update",
            &project,
            &format!("--description={description}"),
            "--format",
            "json",
        ]);
        assert!(matches!(code, 0..=2), "{description:?}: exit {code}");
        if code == 0 {
            let saved = live.json(format!("project get {project}"));
            let saved = saved["description"].as_str().unwrap_or_default();
            assert_eq!(saved, coolify_trim(&description), "{description:?}");
        }
    }
    let app = live.create(format!(
        "app create dockerimage --server-uuid {} --project-uuid {project} --environment-name production \
         --name {} --docker-registry-image-name nginx --ports-exposes 80",
        live.server(),
        Live::name("fields")
    ));
    live.later(format!("app delete {app} --yes --no-docker-cleanup"));
    // Each field with values at and over its limits. None may be a crash
    // or an answer that the CLI can't show.
    for (field, values) in [
        (
            "ports_exposes",
            &["0", "65535", "65536", "-1", "80,", "abc", "80,443,8080", ""][..],
        ),
        (
            "limits_memory",
            &["0", "1", "512m", "1g", "-1", "lots", "9999999999g"],
        ),
        ("limits_cpus", &["0", "0.5", "1000", "-1", "abc", "1e9"]),
        (
            "health_check_interval",
            &["0", "1", "-1", "2147483648", "1.5", "abc", "null"],
        ),
        ("is_static", &["true", "false", "1", "yes", "null", "maybe"]),
        (
            "domains",
            &[
                "https://a.example.com",
                "http://b.example.com:8080",
                "no-scheme.example.com",
                "https://",
                "javascript:alert(1)",
            ],
        ),
        ("custom_labels", &["a=b", "traefik.enable=false", "!!", ""]),
        ("clitest_no_such_field", &["1"]),
    ] {
        for value in values {
            let (code, _) = live.any([
                "app",
                "update",
                &app,
                "--set",
                &format!("{field}={value}"),
                "--format",
                "json",
            ]);
            assert!(matches!(code, 0..=3), "{field}={value}: exit {code}");
            let (code, _) = live.any(format!("app get {app} --format json"));
            assert_eq!(code, 0, "after {field}={value}");
        }
    }
    for text in texts(&mut random, 40) {
        let (code, _) = live.any([
            "app",
            "update",
            &app,
            &format!("--name={text}"),
            "--format",
            "json",
        ]);
        assert!(matches!(code, 0..=2), "{text:?}: exit {code}");
        check_table(&live.any(format!("app get {app}")).1);
    }
    check_table(&live.any("app list").1);
    check_table(&live.any("resource list").1);
}

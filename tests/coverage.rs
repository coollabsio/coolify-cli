//! Which commands the live tests reach (`tests/live_*.rs`), and which not.
//!
//! The commands without a live test are the list in
//! `tests/live/not-covered.txt`. This test fails when the list changes, so
//! a new command gets a live test or a line in that file, on purpose.
//! `UPDATE_SNAPSHOTS=1 cargo test --test coverage` writes the file again.
//!
//! A test that builds a command line from parts names its commands in a
//! note: `// covers: server proxy get, server domains;` (the `;` ends it).
use std::{collections::BTreeSet, env, fs, path::Path};

/// Every command that does work: the headings of `llms-full.txt` that are
/// not a group of other commands.
fn commands() -> Vec<String> {
    let text = fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/llms-full.txt")).unwrap();
    let all: Vec<String> = text
        .lines()
        .filter_map(|line| line.strip_prefix("## coolify "))
        .map(str::to_owned)
        .collect();
    all.iter()
        .filter(|name| {
            !all.iter()
                .any(|other| other.starts_with(&format!("{name} ")))
        })
        .cloned()
        .collect()
}

/// The text of the live tests and their harness, with each run of spaces
/// and new lines as one space.
fn live_tests() -> String {
    let folder = Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/tests"));
    let mut files = vec![folder.join("live/mod.rs")];
    for entry in fs::read_dir(folder).unwrap() {
        let path = entry.unwrap().path();
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        if name.starts_with("live_") && path.extension().is_some_and(|extension| extension == "rs")
        {
            files.push(path);
        }
    }
    let text: String = files
        .iter()
        .map(|file| fs::read_to_string(file).unwrap())
        .collect();
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[test]
fn the_list_of_commands_without_a_live_test_is_current() {
    let tests = live_tests();
    let commands = commands();
    // The commands of the `// covers:` notes, for a command line that a
    // test builds from parts.
    let noted: BTreeSet<&str> = tests
        .split("// covers:")
        .skip(1)
        .flat_map(|rest| rest.split(';').next().unwrap_or_default().split(','))
        .map(|name| name.trim().trim_start_matches("//").trim())
        .collect();
    let covered = |command: &str| {
        // As text (`"app get {app}"`, `"app get"`), or as a list of words
        // (`"app", "get", &app`).
        let words = format!("\"{}\"", command.replace(' ', "\", \""));
        tests.contains(&format!("\"{command} "))
            || tests.contains(&format!("\"{command}\""))
            || tests.contains(&words)
            || noted.contains(command)
    };
    let missing: BTreeSet<&str> = commands
        .iter()
        .map(String::as_str)
        .filter(|command| !covered(command))
        .collect();
    eprintln!(
        "The live tests run {} of {} commands.",
        commands.len() - missing.len(),
        commands.len()
    );
    let file = Path::new(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/live/not-covered.txt"
    ));
    let list = missing
        .iter()
        .fold(String::new(), |list, command| list + command + "\n");
    if env::var_os("UPDATE_SNAPSHOTS").is_some() {
        fs::write(file, &list).unwrap();
    }
    let pinned = fs::read_to_string(file).unwrap_or_default();
    let pinned: BTreeSet<&str> = pinned.lines().collect();
    let new: Vec<&&str> = missing.difference(&pinned).collect();
    let gone: Vec<&&str> = pinned.difference(&missing).collect();
    assert!(
        new.is_empty() && gone.is_empty(),
        "tests/live/not-covered.txt is out of date.\nWithout a live test now: {new:?}\nWith a live test now: {gone:?}\n\
         Add a live test, or run UPDATE_SNAPSHOTS=1 cargo test --test coverage."
    );
}

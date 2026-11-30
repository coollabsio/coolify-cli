mod common;

use common::Fixture;
use serde_json::Value;
use std::fs;

fn text(bytes: &[u8]) -> String {
    String::from_utf8(bytes.to_vec()).unwrap()
}

#[test]
fn style_is_saved_in_its_own_file() {
    let f = Fixture::new("https://two.invalid");
    let config = fs::read(&f.path).unwrap();
    assert_eq!(text(&f.run(&["style"]).stdout), "coolify\n");
    let out = f.run(&["style", "minimal"]);
    assert!(out.status.success(), "{}", text(&out.stderr));
    assert_eq!(text(&out.stdout), "Style set to minimal.\n");
    assert_eq!(text(&f.run(&["style"]).stdout), "minimal\n");
    let prefs = f.path.with_file_name("cli.json");
    let saved: Value = serde_json::from_slice(&fs::read(&prefs).unwrap()).unwrap();
    assert_eq!(saved["style"], "minimal");
    // The shared config of the Go CLI is not touched.
    assert_eq!(fs::read(&f.path).unwrap(), config);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            fs::metadata(&prefs).unwrap().permissions().mode() & 0o777,
            0o600
        );
    }
}

#[test]
fn unknown_fields_in_cli_json_are_kept() {
    let f = Fixture::new("https://two.invalid");
    let prefs = f.path.with_file_name("cli.json");
    fs::write(&prefs, r#"{"style":"retro","later":{"x":1}}"#).unwrap();
    assert!(f.run(&["style", "clack"]).status.success());
    let saved: Value = serde_json::from_slice(&fs::read(&prefs).unwrap()).unwrap();
    assert_eq!(saved["style"], "clack");
    assert_eq!(saved["later"]["x"], 1);
}

#[test]
fn flag_then_environment_then_saved() {
    let f = Fixture::new("https://two.invalid");
    assert!(f.run(&["style", "minimal"]).status.success());
    let json =
        |out: std::process::Output| -> Value { serde_json::from_slice(&out.stdout).unwrap() };
    let saved = json(f.run(&["style", "--format", "json"]));
    assert_eq!(
        saved,
        serde_json::json!({"style": "minimal", "source": "saved"})
    );
    let env = json(f.run_with_env(
        &["style", "--format", "json"],
        &[("COOLIFY_STYLE", "retro")],
    ));
    assert_eq!(env, serde_json::json!({"style": "retro", "source": "env"}));
    let flag = json(f.run_with_env(
        &["style", "--format", "json", "--style", "clack"],
        &[("COOLIFY_STYLE", "retro")],
    ));
    assert_eq!(
        flag,
        serde_json::json!({"style": "clack", "source": "flag"})
    );
}

#[test]
fn unknown_styles_never_break_a_command() {
    let f = Fixture::new("https://two.invalid");
    // A typo in COOLIFY_STYLE must not stop work, and scripts get no noise.
    let out = f.run_with_env(&["context", "list"], &[("COOLIFY_STYLE", "fancy")]);
    assert_eq!(out.status.code(), Some(0));
    assert_eq!(text(&out.stderr), "");
    assert!(text(&out.stdout).starts_with("NAME\tURL\tDEFAULT\n"));
    // The style command reports it, so the typo can be found.
    let out = f.run_with_env(&["style"], &[("COOLIFY_STYLE", "fancy")]);
    assert_eq!(out.status.code(), Some(0));
    assert_eq!(text(&out.stdout), "coolify\n");
    assert_eq!(
        text(&out.stderr),
        "COOLIFY_STYLE is set to an unknown style: fancy, so it is ignored.\n\
         hint: Use one of: coolify, minimal, clack, retro, cloud, boxed, emoji, chat, receipt, tree.\n"
    );
    let out = f.run(&["style", "fancy"]);
    assert_eq!(out.status.code(), Some(2));
    assert!(text(&out.stderr).contains(
        "[possible values: coolify, minimal, clack, retro, cloud, boxed, emoji, chat, receipt, tree]"
    ));
}

#[test]
fn list_is_plain_without_a_terminal() {
    let f = Fixture::new("https://two.invalid");
    let out = f.run(&["style", "--list"]);
    assert_eq!(
        text(&out.stdout),
        "NAME\tDESCRIPTION\tCURRENT\n\
         coolify\tMascot, step labels, and a checklist\ttrue\n\
         minimal\tOne quiet line per step\tfalse\n\
         clack\tA connected gutter of steps\tfalse\n\
         retro\tASCII boot log with [ OK ] and [FAIL]\tfalse\n\
         cloud\tVersion header, prompts, and emoji lines\tfalse\n\
         boxed\tRounded boxes around the key moments\tfalse\n\
         emoji\tAn emoji on every line\tfalse\n\
         chat\tSpeech bubbles, like a messaging app\tfalse\n\
         receipt\tA printed receipt with dotted leaders\tfalse\n\
         tree\tA file tree of branches and answers\tfalse\n"
    );
}

/// A field of a newer version with another shape, a link, and a broken
/// file all survive a save.
#[test]
fn saving_keeps_links_shapes_and_broken_files() {
    let f = Fixture::new("http://127.0.0.1:1");
    let prefs = f.path.with_file_name("cli.json");

    fs::write(&prefs, r#"{"style":{"name":"retro"},"future":{"x":1}}"#).unwrap();
    assert!(f.run(&["style", "minimal"]).status.success());
    let saved: serde_json::Value = serde_json::from_slice(&fs::read(&prefs).unwrap()).unwrap();
    assert_eq!(saved["style"], "minimal");
    assert_eq!(saved["future"]["x"], 1);

    fs::write(&prefs, "not json").unwrap();
    let out = f.run(&["style", "retro"]);
    assert_eq!(out.status.code(), Some(3));
    assert_eq!(fs::read_to_string(&prefs).unwrap(), "not json");

    #[cfg(unix)]
    {
        let target = f.home.path().join("dotfiles-cli.json");
        fs::write(&target, r#"{"style":"retro"}"#).unwrap();
        fs::remove_file(&prefs).unwrap();
        std::os::unix::fs::symlink(&target, &prefs).unwrap();
        assert!(f.run(&["style", "minimal"]).status.success());
        assert!(
            fs::symlink_metadata(&prefs)
                .unwrap()
                .file_type()
                .is_symlink()
        );
        assert!(fs::read_to_string(&target).unwrap().contains("minimal"));
    }
}

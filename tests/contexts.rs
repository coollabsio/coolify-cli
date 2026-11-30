use serde_json::{Value, json};
use std::{
    fs,
    io::{BufRead, BufReader, Write},
    net::TcpListener,
    path::PathBuf,
    process::{Command, Output},
    thread,
};
use tempfile::{TempDir, tempdir};

struct Fixture {
    home: TempDir,
    path: PathBuf,
}
impl Fixture {
    fn new(url: &str) -> Self {
        let home = tempdir().unwrap();
        let base = if cfg!(windows) {
            home.path().to_owned()
        } else {
            home.path().join(".config")
        };
        let dir = base.join("coolify");
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("config.json");
        let doc = json!({"lastUpdateCheckTime":"unchanged","future":[1,2],
            "instances":[{"name":"first","fqdn":"https://one.invalid","token":"first-secret","default":true},
            {"name":"second","fqdn":url,"token":"second-secret","extra":{"enabled":true}}]});
        fs::write(&path, doc.to_string()).unwrap();
        Self { home, path }
    }
    fn run(&self, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_coolify"))
            .args(args)
            .env("HOME", self.home.path())
            .env("APPDATA", self.home.path())
            .output()
            .unwrap()
    }
    fn read(&self) -> Value {
        serde_json::from_slice(&fs::read(&self.path).unwrap()).unwrap()
    }
}

#[test]
fn context_round_trip() {
    let f = Fixture::new("https://two.invalid");
    let mut expected = f.read();
    for args in [
        vec!["context", "list"],
        vec!["context", "list", "--format", "json"],
        vec!["context", "get", "second", "--format", "json"],
        vec!["context", "use", "second", "--format", "json"],
    ] {
        let out = f.run(&args);
        assert!(out.status.success(), "{:?}", out.stderr);
        assert!(out.stderr.is_empty());
        let stdout = String::from_utf8(out.stdout).unwrap();
        assert!(
            !stdout.contains("secret") && !stdout.contains("extra") && !stdout.contains("token")
        );
        if args.contains(&"json") {
            let rows: Vec<Value> = serde_json::from_str(&stdout).unwrap();
            assert!(!rows.is_empty());
            assert_eq!(rows.last().unwrap()["name"], "second");
        }
    }
    expected["instances"][0]["default"] = false.into();
    expected["instances"][1]["default"] = true.into();
    assert_eq!(f.read(), expected);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            fs::metadata(&f.path).unwrap().permissions().mode() & 0o077,
            0
        );
    }
    let bytes = fs::read(&f.path).unwrap();
    assert!(f.run(&["context", "use", "second"]).status.success());
    assert!(!f.run(&["context", "use", "missing"]).status.success());
    assert_eq!(fs::read(&f.path).unwrap(), bytes);
}

#[test]
fn invalid_configs_are_unchanged() {
    let f = Fixture::new("https://two.invalid");
    let mut duplicate = f.read();
    duplicate["instances"][1]["name"] = "first".into();
    for data in [duplicate.to_string(), "{first-secret".into()] {
        fs::write(&f.path, &data).unwrap();
        let out = f.run(&["context", "use", "first"]);
        assert_eq!(out.status.code(), Some(3));
        assert!(out.stdout.is_empty());
        assert!(!String::from_utf8(out.stderr).unwrap().contains("secret"));
        assert_eq!(fs::read_to_string(&f.path).unwrap(), data);
    }
}

#[test]
fn project_list_contract() {
    for (status, body, code, kind) in [
        (
            "200 OK",
            r#"[{"uuid":"u","name":"test","description":null}]"#,
            0,
            "",
        ),
        ("401 Unauthorized", "second-secret", 4, "auth"),
        ("404 Not Found", "second-secret", 5, "not_found"),
        ("302 Found", "second-secret", 1, "api"),
        ("200 OK", "{}", 1, "api"),
    ] {
        let server = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = server.local_addr().unwrap();
        let f = Fixture::new(&format!("http://{address}/"));
        let handle = thread::spawn(move || {
            let (mut stream, _) = server.accept().unwrap();
            let headers: Vec<_> = BufReader::new(&stream)
                .lines()
                .map(Result::unwrap)
                .take_while(|s| !s.is_empty())
                .collect();
            assert_eq!(headers[0], "GET /api/v1/projects HTTP/1.1");
            assert!(
                headers
                    .iter()
                    .any(|h| h.eq_ignore_ascii_case("authorization: Bearer second-secret"))
            );
            write!(stream,"HTTP/1.1 {status}\r\nLocation: http://127.0.0.1:1/\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",body.len()).unwrap();
        });
        let out = f.run(&["project", "list", "--context", "second", "--format", "json"]);
        if body.starts_with('[') {
            assert!(out.status.success(), "{:?}", out.stderr);
            assert_eq!(
                serde_json::from_slice::<Value>(&out.stdout).unwrap(),
                serde_json::from_str::<Value>(body).unwrap()
            );
        } else {
            assert_eq!(out.status.code(), Some(code));
            assert!(out.stdout.is_empty());
            let error: Value = serde_json::from_slice(&out.stderr).unwrap();
            assert_eq!(error["error"]["kind"], kind);
            let message = error["error"]["message"].as_str().unwrap();
            assert!(!message.contains("secret"));
            if status != "200 OK" {
                assert!(message.contains(&status[..3]));
            }
        }
        handle.join().unwrap();
    }
}

#[test]
fn remote_http_is_rejected_before_sending_credentials() {
    let f = Fixture::new("http://example.invalid");
    assert!(f.run(&["context", "use", "second"]).status.success());
    let out = f.run(&["project", "list"]);
    assert_eq!(out.status.code(), Some(3));
    assert!(String::from_utf8(out.stderr).unwrap().contains("HTTPS"));
}

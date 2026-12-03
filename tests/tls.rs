//! HTTPS trust: a server with a certificate from a private CA is refused,
//! unless the system trusts that CA. On Linux the test adds the CA with
//! `SSL_CERT_FILE`; on macOS it would have to change the keychain, so only
//! the refusal is tested there.
#![cfg(unix)]
mod common;

use common::Fixture;
use std::{
    io::{BufRead, BufReader},
    path::Path,
    process::{Child, Command, Stdio},
};

const SERVER: &str = r#"
import http.server, ssl, sys
class H(http.server.BaseHTTPRequestHandler):
    def log_message(self, *a): pass
    def do_GET(self):
        self.send_response(200)
        self.send_header("Content-Length", "2")
        self.end_headers()
        self.wfile.write(b"[]")
server = http.server.HTTPServer(("127.0.0.1", 0), H)
context = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
context.load_cert_chain(sys.argv[1], sys.argv[2])
server.socket = context.wrap_socket(server.socket, server_side=True)
print(server.server_address[1], flush=True)
server.serve_forever()
"#;

fn openssl(dir: &Path, args: &[&str]) -> bool {
    Command::new("openssl")
        .args(args)
        .current_dir(dir)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|status| status.success())
}

/// A CA and a certificate for localhost that the CA signed. False when
/// openssl can't make them (then the test has nothing to check).
fn make_certificates(dir: &Path) -> bool {
    std::fs::write(
        dir.join("ext.cnf"),
        "subjectAltName=DNS:localhost,IP:127.0.0.1\nbasicConstraints=CA:FALSE\nextendedKeyUsage=serverAuth\n",
    )
    .unwrap();
    openssl(
        dir,
        &[
            "req",
            "-x509",
            "-newkey",
            "rsa:2048",
            "-nodes",
            "-keyout",
            "ca.key",
            "-out",
            "ca.pem",
            "-subj",
            "/CN=coolify-cli-test-ca",
            "-days",
            "2",
            "-addext",
            "basicConstraints=critical,CA:TRUE",
            "-addext",
            "keyUsage=critical,keyCertSign",
        ],
    ) && openssl(
        dir,
        &[
            "req",
            "-newkey",
            "rsa:2048",
            "-nodes",
            "-keyout",
            "server.key",
            "-out",
            "server.csr",
            "-subj",
            "/CN=localhost",
        ],
    ) && openssl(
        dir,
        &[
            "x509",
            "-req",
            "-in",
            "server.csr",
            "-CA",
            "ca.pem",
            "-CAkey",
            "ca.key",
            "-CAcreateserial",
            "-out",
            "server.pem",
            "-days",
            "2",
            "-extfile",
            "ext.cnf",
        ],
    )
}

struct Server(Child);

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

#[test]
fn a_private_ca_is_trusted_only_through_the_system() {
    let dir = tempfile::tempdir().unwrap();
    if !make_certificates(dir.path()) {
        eprintln!("skipped: openssl couldn't make the test certificates");
        return;
    }
    std::fs::write(dir.path().join("server.py"), SERVER).unwrap();
    let Ok(mut child) = Command::new("python3")
        .args(["server.py", "server.pem", "server.key"])
        .current_dir(dir.path())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
    else {
        eprintln!("skipped: no python3 for the test server");
        return;
    };
    let mut port = String::new();
    BufReader::new(child.stdout.take().unwrap())
        .read_line(&mut port)
        .unwrap();
    let _server = Server(child);
    let url = format!("https://localhost:{}", port.trim());
    let f = Fixture::new("http://127.0.0.1:1");

    // The CA is unknown: the certificate is refused, on every system.
    let out = f.run_with_env(
        &["api", "/servers", "-v"],
        &[
            ("COOLIFY_URL", &url),
            ("COOLIFY_TOKEN", "t"),
            ("SSL_CERT_FILE", ""),
        ],
    );
    let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
    assert_eq!(out.status.code(), Some(6), "{stderr}");
    assert!(stderr.contains("certificate"), "{stderr}");

    // Linux reads the trusted CAs from a file that SSL_CERT_FILE can name.
    if cfg!(target_os = "linux") {
        let ca = dir.path().join("ca.pem");
        let out = f.run_with_env(
            &["api", "/servers"],
            &[
                ("COOLIFY_URL", &url),
                ("COOLIFY_TOKEN", "t"),
                ("SSL_CERT_FILE", ca.to_str().unwrap()),
            ],
        );
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        assert_eq!(String::from_utf8_lossy(&out.stdout), "[]\n");
    }
}

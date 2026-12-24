//! Runs the real program with a fake `curl` that records what it was given and sends canned replies.
#![cfg(unix)]

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::process::Command;

struct Sandbox(PathBuf);

struct Run {
    code: i32,
    stdout: String,
    stderr: String,
}

impl Sandbox {
    /// `replies` are the (status, body) that curl gives, in order.
    fn new(name: &str, replies: &[(u16, &str)]) -> Self {
        let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("bin")).unwrap();
        fs::create_dir_all(dir.join(".plop")).unwrap();
        for (i, (status, body)) in replies.iter().enumerate() {
            fs::write(
                dir.join(format!("reply{}", i + 1)),
                format!("{body}\n{status}"),
            )
            .unwrap();
        }
        let sandbox = Sandbox(dir);
        sandbox.script("curl", "echo x >> calls; n=$(($(wc -l < calls))); echo \"$@\" >> args; cat > sent$n; cat reply$n");
        for browser in ["open", "xdg-open"] {
            sandbox.script(browser, "echo \"$1\" > opened");
        }
        sandbox
    }

    fn signed_in(name: &str, replies: &[(u16, &str)]) -> Self {
        let sandbox = Self::new(name, replies);
        sandbox.save_login(r#"{"access_token": "s3cret", "expires_at": 99999999999999}"#);
        sandbox
    }

    fn save_login(&self, config: &str) {
        fs::write(self.0.join(".plop/config.json"), config).unwrap();
    }

    fn script(&self, name: &str, body: &str) {
        let path = self.0.join("bin").join(name);
        fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
        fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
    }

    fn read(&self, name: &str) -> String {
        fs::read_to_string(self.0.join(name)).unwrap_or_default()
    }

    fn run(&self, args: &[&str]) -> Run {
        let output = Command::new(env!("CARGO_BIN_EXE_plop"))
            .args(args)
            .current_dir(&self.0)
            .env("HOME", &self.0)
            .env(
                "PATH",
                format!("{}:/usr/bin:/bin", self.0.join("bin").display()),
            )
            .output()
            .unwrap();
        Run {
            code: output.status.code().unwrap(),
            stdout: String::from_utf8(output.stdout).unwrap(),
            stderr: String::from_utf8(output.stderr).unwrap(),
        }
    }
}

#[test]
fn uploads_to_an_alias_and_keeps_the_token_out_of_the_arguments() {
    let reply = r#"{"url":"https://a.plop.so/x","alias_url":"https://a.plop.so/walk","version":2}"#;
    let sandbox = Sandbox::signed_in("upload", &[(201, reply)]);
    let name = r#"a "b";type=x.html"#;
    fs::write(sandbox.0.join(name), "hi").unwrap();

    let run = sandbox.run(&["upload", name, "/walk", "--supporting=false"]);
    assert_eq!(run.stdout, "https://a.plop.so/x\nhttps://a.plop.so/walk\n");
    assert_eq!(
        (run.code, run.stderr.as_str()),
        (0, "Updated to version 2\n")
    );
    let sent = sandbox.read("sent1");
    assert!(sent.contains("url = \"https://plop.so/upload\"\nrequest = POST\n"));
    assert!(sent.contains("header = \"Authorization: Bearer s3cret\"\n"));
    assert!(sent.contains("form-string = \"supporting=false\"\n"));
    assert!(sent.contains("form-string = \"alias=/walk\"\n"));
    assert!(!sandbox.read("args").contains("s3cret"));
}

#[test]
fn sends_nothing_without_a_file_or_a_login() {
    let sandbox = Sandbox::signed_in("nothing", &[]);
    for args in [
        ["upload", "missing.html", "--supporting=true"],
        ["upload", "bin", "--supporting=true"],
        ["upload", "", "--supporting=true"],
    ] {
        let run = sandbox.run(&args);
        assert_eq!(
            (run.code, run.stderr),
            (1, format!("File not found: {}\n", args[1]))
        );
    }
    fs::write(sandbox.0.join("a.woff2"), "font").unwrap();
    for args in [
        &["upload", "a.woff2"][..],
        &["upload", "a.woff2", "--supporting"],
        &["upload", "a.woff2", "--supporting", "true"],
        &["upload", "--supporting=true"],
    ] {
        let run = sandbox.run(args);
        assert_eq!(run.code, 1);
        assert!(run.stderr.contains("[alias] --supporting=<true|false>"));
    }
    for config in [r#"{"access_token": "s3cret", "expires_at": 1}"#, "not json"] {
        sandbox.save_login(config);
        let run = sandbox.run(&["domains"]);
        assert_eq!(
            (run.code, run.stderr.as_str()),
            (1, "Not logged in. Run: plop login\n")
        );
    }
    assert_eq!(sandbox.read("calls"), "");
}

#[test]
fn reports_errors_from_the_server_and_from_curl() {
    let replies = [
        (403, r#"{"error":"Pick a username first."}"#),
        (502, "<html>"),
    ];
    let sandbox = Sandbox::signed_in("errors", &replies);
    assert_eq!(
        sandbox.run(&["delete", "abc.html"]).stderr,
        "Pick a username first.\n"
    );
    assert!(
        sandbox
            .read("sent1")
            .contains("url = \"https://plop.so/plop/abc\"\nrequest = DELETE\n")
    );
    assert_eq!(
        sandbox.run(&["delete", "abc"]).stderr,
        "Delete failed (502)\n"
    );

    sandbox.script(
        "curl",
        "echo 'curl: (6) Could not resolve host: plop.so' >&2; exit 6",
    );
    let run = sandbox.run(&["delete", "abc"]);
    assert_eq!(
        (run.code, run.stderr.as_str()),
        (1, "curl: (6) Could not resolve host: plop.so\n")
    );
}

#[test]
fn lists_domains_with_what_each_one_needs() {
    let reply = r#"{"defaultHostname":"b.com","subdomain":{"name":"a","url":"https://a.plop.so"},"customDomains":[
        {"hostname":"b.com","status":"active","errors":[]},
        {"hostname":"c.com","status":"pending","record":{"type":"CNAME","name":"@","value":"plop.so"},"errors":["Slow DNS"]},
        {"hostname":"d.com","status":"inactive","errors":[]}]}"#;
    let sandbox = Sandbox::signed_in("domains", &[(200, reply)]);
    assert_eq!(
        sandbox.run(&["domains"]).stdout,
        "Subdomain: https://a.plop.so

Custom domains:
  b.com [active] (default for new plops)
  c.com [pending]
  Add this DNS record. On Cloudflare, set it to DNS only.
    CNAME  @  plop.so
  Slow DNS
  d.com [inactive]
  Not set up. Run: plop domains add d.com
"
    );
}

#[test]
fn opens_the_checkout_for_an_unpaid_domain() {
    let sandbox = Sandbox::signed_in(
        "checkout",
        &[
            (402, r#"{"error":"no"}"#),
            (200, r#"{"checkout_url":"https://pay"}"#),
        ],
    );
    assert_eq!(sandbox.run(&["domains", "add", "b.com"]).code, 1);
    assert_eq!(sandbox.read("opened"), "");
    assert!(
        sandbox
            .run(&["domains", "add", "b.com"])
            .stdout
            .contains("Pay here to add b.com:\n  https://pay\n")
    );
    assert!(
        sandbox
            .read("sent2")
            .contains(r#"data = "{\"hostname\":\"b.com\"}""#)
    );
}

#[test]
fn login_waits_for_approval_and_saves_a_private_token() {
    let code = r#"{"device_code":"dev","user_code":"ABCD","verification_uri":"https://plop.so/device",
        "verification_uri_complete":"https://plop.so/device?user_code=ABCD","interval":0,"expires_in":60}"#;
    let replies = [
        (200, code),
        (400, r#"{"error":"authorization_pending"}"#),
        (400, r#"{"error":"slow_down"}"#),
        (200, r#"{"access_token":"new","expires_in":3600}"#),
        (200, r#"{"message":"Removed"}"#),
        (200, code),
        (400, r#"{"error":"access_denied"}"#),
    ];
    let sandbox = Sandbox::new("login", &replies);
    sandbox.save_login("old, and readable by everyone");

    let run = sandbox.run(&["login"]);
    assert_eq!(
        run.stdout,
        "\nVisit: https://plop.so/device?user_code=ABCD\nCode:  ABCD\n\nLogged in.\n"
    );
    let mode = fs::metadata(sandbox.0.join(".plop/config.json"))
        .unwrap()
        .permissions()
        .mode();
    assert_eq!(mode & 0o777, 0o600);
    assert_eq!(
        sandbox.run(&["domains", "remove", "b.com"]).stdout,
        "Removed\n"
    );
    assert!(sandbox.read("sent5").contains("Bearer new"));

    let denied = sandbox.run(&["login"]);
    assert_eq!(
        (denied.code, denied.stderr.as_str()),
        (1, "Auth failed: access_denied\n")
    );
}

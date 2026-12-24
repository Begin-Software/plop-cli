mod json;

use json::{Json, quote};
use std::fs::{self, OpenOptions};
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode, Stdio};
use std::time::{Duration, Instant, SystemTime};
use std::{env, thread};

const API: &str = "https://plop.so";
const USAGE: &str = "Usage: plop <login|upload|delete|claim|domains|version>";
const UPLOAD_USAGE: &str = "Usage: plop upload <file> [alias] --supporting=<true|false>

Use true if the file is only there for another one, like a font or image a page loads, or the data
behind a report. Use false if people will open it themselves.";

/// What to print: Ok goes to stdout, and Err goes to stderr with exit code 1.
type Output = Result<String, String>;

fn main() -> ExitCode {
    let args: Vec<String> = env::args_os()
        .skip(1)
        .map(|a| a.to_string_lossy().into_owned())
        .collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();

    let output = match args[..] {
        ["login", ..] => login(),
        ["upload", ref rest @ ..] => {
            let (flags, rest): (Vec<&str>, Vec<&str>) =
                rest.iter().partition(|arg| arg.starts_with("--supporting"));
            match (&flags[..], &rest[..]) {
                (["--supporting=true"], [file, rest @ ..]) => upload(file, rest.first(), true),
                (["--supporting=false"], [file, rest @ ..]) => upload(file, rest.first(), false),
                _ => Err(UPLOAD_USAGE.into()),
            }
        }
        ["delete", id, ..] => delete(id),
        ["delete"] => Err("Usage: plop delete <id|id.ext>".into()),
        ["claim", username, ..] => claim(username),
        ["claim"] => Err("Usage: plop claim <username>".into()),
        ["domains"] | ["domains", "list", ..] => list_domains(),
        ["domains", "add", hostname, ..] => add_domain(hostname),
        ["domains", "default", hostname, ..] => set_default_domain(hostname),
        ["domains", "remove", hostname, ..] => remove_domain(hostname),
        ["domains", ..] => Err(
            "Usage: plop domains [list|add <hostname>|default <hostname>|remove <hostname>]".into(),
        ),
        ["version", ..] => Ok(concat!("plop ", env!("CARGO_PKG_VERSION")).into()),
        [] => Ok(USAGE.into()),
        _ => Err(USAGE.into()),
    };
    match output {
        Ok(text) => {
            say(&text);
            ExitCode::SUCCESS
        }
        Err(text) => {
            eprintln!("{text}");
            ExitCode::FAILURE
        }
    }
}

/// Like println!, but doesn't panic when the reader has gone away, as in `plop domains | head -1`.
fn say(text: &str) {
    let _ = writeln!(std::io::stdout(), "{text}");
}

// Commands

fn upload(file: &str, alias: Option<&&str>, supporting: bool) -> Output {
    let token = saved_token()?;
    if !Path::new(file).metadata().is_ok_and(|m| !m.is_dir()) {
        return Err(format!("File not found: {file}"));
    }
    // The inner quotes let the path hold characters that mean something to curl.
    let mut options = vec![
        ("form", format!("file=@{}", quote(file))),
        ("form-string", format!("supporting={supporting}")),
    ];
    if let Some(alias) = alias {
        options.push(("form-string", format!("alias={alias}")));
    }
    let plop = call("Upload", &token, "POST", "/upload", &options)?;

    let mut out = field(&plop, "url")?.to_string();
    if let Some(alias_url) = plop["alias_url"].str() {
        out += &format!("\n{alias_url}");
    }
    if let Some(version) = plop["version"].number().filter(|v| *v > 1.0) {
        eprintln!("Updated to version {version}");
    }
    Ok(out)
}

fn delete(input: &str) -> Output {
    let id = input.split('.').next().unwrap_or(input);
    call(
        "Delete",
        &saved_token()?,
        "DELETE",
        &format!("/plop/{}", encode(id)),
        &[],
    )?;
    Ok(format!("Deleted {id}"))
}

fn claim(username: &str) -> Output {
    let claimed = call(
        "Claim",
        &saved_token()?,
        "POST",
        "/api/claim",
        &json_body(&[("username", username)]),
    )?;
    Ok(format!("Claimed {}", field(&claimed, "url")?))
}

fn list_domains() -> Output {
    let data = call("List domains", &saved_token()?, "GET", "/api/domains", &[])?;
    let mark = |hostname: &str| {
        if data["defaultHostname"].str() == Some(hostname) {
            " (default for new plops)"
        } else {
            ""
        }
    };

    let mut out = match data["subdomain"]["url"].str() {
        Some(url) => format!(
            "Subdomain: {url}{}",
            mark(url.trim_start_matches("https://"))
        ),
        None => "Subdomain: none. Run: plop claim <username>".into(),
    };
    let domains = data["customDomains"].items();
    out += if domains.is_empty() {
        "\n\nCustom domains: none"
    } else {
        "\n\nCustom domains:"
    };
    for domain in domains {
        let hostname = field(domain, "hostname")?;
        out += &format!(
            "\n  {hostname} [{}]{}{}",
            field(domain, "status")?,
            mark(hostname),
            setup(domain)?
        );
    }
    Ok(out)
}

fn add_domain(hostname: &str) -> Output {
    let domain = call(
        "Add domain",
        &saved_token()?,
        "POST",
        "/api/domains",
        &json_body(&[("hostname", hostname)]),
    )?;
    if let Some(checkout_url) = domain["checkout_url"].str() {
        open_browser(checkout_url);
        return Ok(format!(
            "Custom domains are $5/month each. Pay here to add {hostname}:\n  {checkout_url}\n\n\
             Then run plop domains to see the DNS record it needs."
        ));
    }
    let status = field(&domain, "status")?;
    let mut out = format!(
        "{} [{status}]{}",
        field(&domain, "hostname")?,
        setup(&domain)?
    );
    if status != "active" {
        out += "\n\nIt goes live by itself once the record is visible. Check with: plop domains";
    }
    Ok(out)
}

fn set_default_domain(hostname: &str) -> Output {
    let body = json_body(&[("hostname", hostname)]);
    let data = call(
        "Set default domain",
        &saved_token()?,
        "POST",
        "/api/domains/default",
        &body,
    )?;
    Ok(format!(
        "New plops will use https://{}",
        field(&data, "defaultHostname")?
    ))
}

fn remove_domain(hostname: &str) -> Output {
    let body = json_body(&[("hostname", hostname)]);
    let data = call(
        "Remove domain",
        &saved_token()?,
        "DELETE",
        "/api/domains",
        &body,
    )?;
    Ok(field(&data, "message")?.into())
}

/// What a domain still needs before it works, as indented lines.
fn setup(domain: &Json) -> Output {
    let mut out = String::new();
    match domain["status"].str() {
        Some("pending") => {
            let record = &domain["record"];
            out += &format!(
                "\n  Add this DNS record. On Cloudflare, set it to DNS only.\n    {}  {}  {}",
                field(record, "type")?,
                field(record, "name")?,
                field(record, "value")?
            );
        }
        Some("inactive") => {
            out += &format!(
                "\n  Not set up. Run: plop domains add {}",
                field(domain, "hostname")?
            );
        }
        _ => {}
    }
    for error in domain["errors"].items().iter().filter_map(Json::str) {
        out += &format!("\n  {error}");
    }
    Ok(out)
}

// Login

fn login() -> Output {
    let request = json_body(&[("client_id", "plop-cli"), ("scope", "openid")]);
    let (status, body) = curl("POST", "/api/auth/device/code", &request)?;
    let code = match Json::parse(&body) {
        Some(code) if is_ok(status) => code,
        _ => return Err(format!("Failed to request device code ({status}): {body}")),
    };

    let url = code["verification_uri_complete"]
        .str()
        .map_or_else(|| field(&code, "verification_uri"), Ok)?;
    say(&format!(
        "\nVisit: {url}\nCode:  {}\n",
        field(&code, "user_code")?
    ));
    open_browser(url);

    let poll = json_body(&[
        ("client_id", "plop-cli"),
        ("device_code", field(&code, "device_code")?),
        ("grant_type", "urn:ietf:params:oauth:grant-type:device_code"),
    ]);
    let started = Instant::now();
    let expires_in = seconds(&code["expires_in"], 1800);
    let mut interval = seconds(&code["interval"], 5);
    while started.elapsed() < expires_in {
        thread::sleep(interval);
        let (status, body) = curl("POST", "/api/auth/device/token", &poll)?;
        let reply = Json::parse(&body).unwrap_or(Json::Null);
        if let Some(token) = reply["access_token"].str().or(reply["token"].str()) {
            save_token(token, seconds(&reply["expires_in"], 86400)).map_err(|e| {
                format!(
                    "Could not save the login to {}: {e}",
                    config_path().display()
                )
            })?;
            return Ok("Logged in.".into());
        }
        match reply["error"].str() {
            Some("authorization_pending") => {}
            Some("slow_down") => interval += Duration::from_secs(1),
            Some(error) => return Err(format!("Auth failed: {error}")),
            None => return Err(format!("Auth failed ({status})")),
        }
    }
    Err("Device code expired. Please try again.".into())
}

fn seconds(value: &Json, default: u64) -> Duration {
    Duration::from_secs(value.number().map_or(default, |n| n as u64))
}

fn config_path() -> PathBuf {
    env::home_dir()
        .unwrap_or_default()
        .join(".plop")
        .join("config.json")
}

fn now_ms() -> f64 {
    SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as f64
}

fn saved_token() -> Output {
    let config = fs::read_to_string(config_path())
        .ok()
        .and_then(|text| Json::parse(&text));
    config
        .filter(|config| {
            config["expires_at"]
                .number()
                .is_some_and(|expires_at| now_ms() <= expires_at)
        })
        .and_then(|config| config["access_token"].str().map(String::from))
        .ok_or_else(|| "Not logged in. Run: plop login".into())
}

fn save_token(token: &str, expires_in: Duration) -> std::io::Result<()> {
    let path = config_path();
    fs::create_dir_all(path.parent().expect("path ends in .plop/config.json"))?;
    // The permissions below only apply to a new file.
    match fs::remove_file(&path) {
        Err(e) if e.kind() != ErrorKind::NotFound => return Err(e),
        _ => {}
    }
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let expires_at = now_ms() + expires_in.as_millis() as f64;
    writeln!(
        options.open(path)?,
        "{{\n  \"access_token\": {},\n  \"expires_at\": {expires_at}\n}}",
        quote(token)
    )
}

fn open_browser(url: &str) {
    let (program, args): (_, &[&str]) = if cfg!(windows) {
        ("cmd", &["/c", "start", url])
    } else if cfg!(target_os = "macos") {
        ("open", &[url])
    } else {
        ("xdg-open", &[url])
    };
    // If there is no browser, the URL is on screen.
    let _ = Command::new(program)
        .args(args)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();
}

// HTTP

/// A curl option and its value.
type CurlOption = (&'static str, String);

fn json_body(fields: &[(&str, &str)]) -> Vec<CurlOption> {
    let fields: Vec<String> = fields
        .iter()
        .map(|(k, v)| format!("{}:{}", quote(k), quote(v)))
        .collect();
    vec![
        ("header", "Content-Type: application/json".into()),
        ("data", format!("{{{}}}", fields.join(","))),
    ]
}

/// Makes a signed-in request. `action` names it in the error if plop.so doesn't send one.
fn call(
    action: &str,
    token: &str,
    method: &str,
    path: &str,
    options: &[CurlOption],
) -> Result<Json, String> {
    let mut signed = vec![("header", format!("Authorization: Bearer {token}"))];
    signed.extend_from_slice(options);
    let (status, body) = curl(method, path, &signed)?;
    let reply = Json::parse(&body).unwrap_or(Json::Null);
    if is_ok(status) {
        return Ok(reply);
    }
    Err(reply["error"]
        .str()
        .map_or_else(|| format!("{action} failed ({status})"), String::from))
}

/// Returns the status and body. curl reads its options from stdin, because other users on the
/// computer can see a program's arguments, and the options include the token.
fn curl(method: &str, path: &str, options: &[CurlOption]) -> Result<(u16, String), String> {
    let mut config = format!(
        "url = {}\nrequest = {method}\n",
        quote(&format!("{API}{path}"))
    );
    config += "proto = \"=https\"\nwrite-out = \"\\n%{http_code}\"\n";
    for (name, value) in options {
        config += &format!("{name} = {}\n", quote(value));
    }

    let failed = |e: std::io::Error| match e.kind() {
        ErrorKind::NotFound => "plop needs curl. Install it and try again.".to_string(),
        _ => format!("Could not run curl: {e}"),
    };
    // -q ignores ~/.curlrc.
    let mut child = Command::new("curl")
        .args([
            "-q",
            "--silent",
            "--show-error",
            "--globoff",
            "--config",
            "-",
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(failed)?;
    // Taking stdin closes it after the write, which is when curl starts. If the write fails, curl
    // has already quit, and its own error below says why.
    let _ = child
        .stdin
        .take()
        .expect("stdin is piped")
        .write_all(config.as_bytes());
    let output = child.wait_with_output().map_err(failed)?;
    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr).trim().into());
    }
    let reply = String::from_utf8_lossy(&output.stdout);
    let (body, status) = reply.rsplit_once('\n').unwrap_or_default();
    Ok((status.parse().unwrap_or(0), body.into()))
}

fn is_ok(status: u16) -> bool {
    (200..300).contains(&status)
}

fn field<'a>(json: &'a Json, key: &str) -> Result<&'a str, String> {
    json[key]
        .str()
        .ok_or_else(|| format!("plop.so sent a reply without \"{key}\""))
}

/// Percent-encodes everything but letters, digits, - and _.
fn encode(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'-' | b'_' => (b as char).to_string(),
            _ => format!("%{b:02X}"),
        })
        .collect()
}

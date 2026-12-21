//! `lair login`, `install`, `list` and `remove`: the Add-ons routes of the
//! web panel of a CGS1, called the way its page calls them. The session
//! cookie of `lair login` is kept in a file only the user can read.
use serde_json::{json, Value};
use std::{
    fs,
    io::{self, BufRead, Read, Write},
    net::{Ipv4Addr, SocketAddrV4, TcpStream},
    path::{Path, PathBuf},
    time::Duration,
};

const COOKIE: &str = "cgs1=";
/// A first login waits for a tap on the CGS1 screen.
const WAIT: Duration = Duration::from_secs(150);
const MAX_REPLY: u64 = 1 << 20;

/// The web panel at an IPv4 address, written as the panel writes its own
/// Host header: without the port when it is 80.
#[derive(Debug, PartialEq)]
pub struct Device {
    pub host: String,
    pub addr: SocketAddrV4,
}

impl Device {
    pub fn parse(text: &str) -> Result<Self, String> {
        let text = text
            .trim()
            .trim_start_matches("http://")
            .trim_end_matches('/');
        let addr = match text.parse::<SocketAddrV4>() {
            Ok(addr) => addr,
            Err(_) => SocketAddrV4::new(
                text.parse::<Ipv4Addr>()
                    .map_err(|_| format!("{text} is not an IPv4 address of a CGS1"))?,
                80,
            ),
        };
        if !(addr.ip().is_private() || addr.ip().is_loopback()) {
            return Err(format!("{} is not a local address", addr.ip()));
        }
        let host = if addr.port() == 80 {
            addr.ip().to_string()
        } else {
            addr.to_string()
        };
        Ok(Self { host, addr })
    }
}

pub struct Reply {
    pub status: u16,
    pub token: Option<String>,
    pub body: Value,
}

/// One request with the headers the panel requires of its own page.
pub fn request(
    device: &Device,
    route: &str,
    token: Option<&str>,
    body: Option<(&str, &[u8])>,
) -> Result<Reply, String> {
    let fail = |e: io::Error| format!("{}: {e}", device.host);
    let mut stream =
        TcpStream::connect_timeout(&device.addr.into(), Duration::from_secs(5)).map_err(fail)?;
    stream.set_read_timeout(Some(WAIT)).map_err(fail)?;
    stream
        .set_write_timeout(Some(Duration::from_secs(30)))
        .map_err(fail)?;
    let host = &device.host;
    let mut head = match body {
        Some((kind, data)) => format!(
            "POST {route} HTTP/1.1\r\nHost: {host}\r\nOrigin: http://{host}\r\nContent-Type: {kind}\r\nContent-Length: {}\r\n",
            data.len()
        ),
        None => format!("GET {route} HTTP/1.1\r\nHost: {host}\r\n"),
    };
    if let Some(token) = token {
        head.push_str(&format!("Cookie: {COOKIE}{token}\r\n"));
    }
    head.push_str("Connection: close\r\n\r\n");
    stream.write_all(head.as_bytes()).map_err(fail)?;
    if let Some((_, data)) = body {
        stream.write_all(data).map_err(fail)?;
    }
    let mut reply = Vec::new();
    stream
        .take(MAX_REPLY)
        .read_to_end(&mut reply)
        .map_err(fail)?;
    parse(&reply).ok_or_else(|| format!("{host} gave an answer lair does not understand"))
}

/// The status, session cookie and JSON body of an HTTP answer.
pub fn parse(reply: &[u8]) -> Option<Reply> {
    let split = reply.windows(4).position(|w| w == b"\r\n\r\n")?;
    let head = std::str::from_utf8(&reply[..split]).ok()?;
    let mut lines = head.split("\r\n");
    let status = lines.next()?.split_whitespace().nth(1)?.parse().ok()?;
    let token = lines
        .filter_map(|line| line.split_once(':'))
        .filter(|(name, _)| name.eq_ignore_ascii_case("set-cookie"))
        .find_map(|(_, value)| {
            let token = value.trim().strip_prefix(COOKIE)?.split(';').next()?;
            (!token.is_empty()).then(|| token.to_owned())
        });
    let body = serde_json::from_slice(&reply[split + 4..]).unwrap_or(Value::Null);
    Some(Reply {
        status,
        token,
        body,
    })
}

/// What a status of the panel means for the person at the terminal.
fn refusal(status: u16) -> String {
    match status {
        401 => "the session is over or the password is wrong: run lair login".into(),
        403 => "the login was declined on the CGS1 screen".into(),
        404 => "no such add-on on the CGS1".into(),
        413 => "the add-on is larger than the panel accepts".into(),
        422 => "the panel refused the request".into(),
        429 => "too many attempts: wait a minute".into(),
        503 => "the CGS1 is busy, for example with an update: try again".into(),
        status => format!("the panel answered {status}"),
    }
}

/// The saved device and session, in `$LAIR_HOME` or `~/.config/lair`.
pub struct Session {
    pub host: String,
    pub token: String,
}

fn session_file() -> Result<PathBuf, String> {
    let dir = match std::env::var_os("LAIR_HOME") {
        Some(dir) => PathBuf::from(dir),
        None => {
            PathBuf::from(std::env::var_os("HOME").ok_or("HOME is not set")?).join(".config/lair")
        }
    };
    Ok(dir.join("session.json"))
}

pub fn load_session() -> Option<Session> {
    let data: Value = serde_json::from_slice(&fs::read(session_file().ok()?).ok()?).ok()?;
    Some(Session {
        host: data["host"].as_str()?.to_owned(),
        token: data["token"].as_str()?.to_owned(),
    })
}

fn save_session(session: Option<&Session>) -> Result<(), String> {
    let file = session_file()?;
    let Some(session) = session else {
        return match fs::remove_file(&file) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e.to_string()),
            _ => Ok(()),
        };
    };
    let dir = file.parent().ok_or("no folder for the session")?;
    fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let data = json!({"host": session.host, "token": session.token}).to_string();
    let tmp = dir.join(".session.json.tmp");
    let mut out = open_private(&tmp).map_err(|e| e.to_string())?;
    out.write_all(data.as_bytes())
        .and_then(|()| out.sync_all())
        .and_then(|()| fs::rename(&tmp, &file))
        .map_err(|e| e.to_string())
}

#[cfg(unix)]
fn open_private(path: &Path) -> io::Result<fs::File> {
    use std::os::unix::fs::OpenOptionsExt;
    let _ = fs::remove_file(path);
    fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(path)
}

#[cfg(not(unix))]
fn open_private(path: &Path) -> io::Result<fs::File> {
    fs::File::create(path)
}

/// The device of a command: `--host`, then `LAIR_HOST`, then the saved
/// session. The saved session cookie goes only to its own device.
pub fn target(host: Option<&str>) -> Result<(Device, Option<String>), String> {
    let saved = load_session();
    let env = std::env::var("LAIR_HOST").ok();
    let text = host
        .or(env.as_deref())
        .or(saved.as_ref().map(|s| s.host.as_str()))
        .ok_or("no CGS1 yet: run lair login ADDRESS")?;
    let device = Device::parse(text)?;
    let token = saved.filter(|s| s.host == device.host).map(|s| s.token);
    Ok((device, token))
}

/// The address of the device that commands without `--host` use.
pub fn signed_in() -> Result<String, String> {
    let (device, token) = target(None)?;
    match token {
        Some(_) => Ok(device.host),
        None => Err(format!("not signed in to {}: run lair login", device.host)),
    }
}

/// The password from `LAIR_PASSWORD`, or typed without echo.
fn password() -> Result<String, String> {
    if let Ok(password) = std::env::var("LAIR_PASSWORD") {
        return Ok(password);
    }
    eprint!("Password of the web panel: ");
    let _ = io::stderr().flush();
    let quiet = std::process::Command::new("stty")
        .arg("-echo")
        .stdin(std::process::Stdio::inherit())
        .status()
        .is_ok_and(|s| s.success());
    let mut line = String::new();
    let read = io::stdin().lock().read_line(&mut line);
    if quiet {
        let _ = std::process::Command::new("stty")
            .arg("echo")
            .stdin(std::process::Stdio::inherit())
            .status();
        eprintln!();
    }
    read.map_err(|e| e.to_string())?;
    Ok(line.trim_end_matches(['\r', '\n']).to_owned())
}

pub fn login(address: &str) -> Result<(), String> {
    let device = Device::parse(address)?;
    let password = password()?;
    eprintln!(
        "Signing in to {}. If the CGS1 asks, confirm on its screen.",
        device.host
    );
    let body = json!({"username": "root", "password": password}).to_string();
    let reply = request(
        &device,
        "/api/login",
        None,
        Some(("application/json", body.as_bytes())),
    )?;
    let token = match (reply.status, reply.token) {
        (200, Some(token)) => token,
        (200, None) => return Err("the panel gave no session".into()),
        (status, _) => return Err(refusal(status)),
    };
    save_session(Some(&Session {
        host: device.host.clone(),
        token,
    }))?;
    println!("Signed in to {}.", device.host);
    if reply.body["initial"] == true {
        println!("The panel still has its first password. Change it in the web panel.");
    }
    Ok(())
}

pub fn logout() -> Result<(), String> {
    if let Some(session) = load_session() {
        if let Ok(device) = Device::parse(&session.host) {
            // The cookie is forgotten here even when the CGS1 is away.
            let _ = request(
                &device,
                "/api/logout",
                Some(&session.token),
                Some(("application/json", b"{}")),
            );
        }
    }
    save_session(None)?;
    println!("Signed out.");
    Ok(())
}

/// Call a route of the saved session and return its JSON.
fn call(host: Option<&str>, route: &str, body: Option<(&str, &[u8])>) -> Result<Value, String> {
    let (device, token) = target(host)?;
    let token = token.ok_or_else(|| format!("not signed in to {}: run lair login", device.host))?;
    let reply = request(&device, route, Some(&token), body)?;
    match reply.status {
        200 => Ok(reply.body),
        status => Err(refusal(status)),
    }
}

pub fn list(host: Option<&str>) -> Result<Value, String> {
    call(host, "/api/addons", Some(("application/json", b"{}")))
}

/// The list for a person.
pub fn list_text(list: &Value) -> String {
    let mut out = String::new();
    let installed = list["installed"].as_array().map_or(&[][..], Vec::as_slice);
    let failed = list["failed"].as_array().map_or(&[][..], Vec::as_slice);
    if installed.is_empty() && failed.is_empty() {
        return "No add-ons installed.\n".into();
    }
    for addon in installed {
        out.push_str(&format!(
            "{}  {} {}  {}\n",
            addon["name"].as_str().unwrap_or("?"),
            addon["id"].as_str().unwrap_or("?"),
            addon["version"].as_str().unwrap_or("?"),
            addon["title"].as_str().unwrap_or(""),
        ));
    }
    for addon in failed {
        out.push_str(&format!(
            "{}  failed to load:\n",
            addon["name"].as_str().unwrap_or("?")
        ));
        for error in addon["errors"].as_array().into_iter().flatten() {
            out.push_str(&format!("  {}\n", problem(error)));
        }
    }
    out
}

/// A problem of the panel's answer as one line.
pub fn problem(error: &Value) -> String {
    let path = error["path"].as_str().filter(|p| !p.is_empty());
    format!(
        "{}{}: {} ({})",
        error["file"].as_str().unwrap_or("?"),
        path.map_or(String::new(), |p| format!(" {p}")),
        error["message"].as_str().unwrap_or(""),
        error["code"].as_str().unwrap_or(""),
    )
}

/// The upload of the add-on page: every file of the folder as text.
pub fn upload(dir: &Path) -> Result<Vec<u8>, String> {
    let mut files = serde_json::Map::new();
    for path in crate::files::files(dir) {
        let bytes = fs::read(dir.join(&path)).map_err(|e| format!("{path}: {e}"))?;
        let text = String::from_utf8(bytes)
            .map_err(|_| format!("{path} is not text: add-ons hold JSON and SVG only"))?;
        files.insert(path, Value::String(text));
    }
    Ok(json!({ "files": files }).to_string().into_bytes())
}

pub fn install(host: Option<&str>, dir: &Path) -> Result<Value, String> {
    let body = upload(dir)?;
    call(
        host,
        "/api/addons/install",
        Some(("application/octet-stream", &body)),
    )
}

pub fn remove(host: Option<&str>, name: &str) -> Result<Value, String> {
    let body = json!({ "name": name }).to_string();
    call(
        host,
        "/api/addons/remove",
        Some(("application/json", body.as_bytes())),
    )
}

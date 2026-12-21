//! `lair dev`: a local page that draws the add-on in a folder with the
//! panel's own layout code, compiled to WebAssembly, and redraws it when a
//! file changes. It listens on 127.0.0.1 only and serves nothing outside
//! the add-on folder.
use std::{
    fs,
    io::{self, BufRead, BufReader, Write},
    net::{TcpListener, TcpStream},
    path::{Component, Path},
    time::UNIX_EPOCH,
};

const PAGE: &[u8] = include_bytes!("../preview/web/index.html");
const FONT: &[u8] = include_bytes!("../../panel/assets/fonts/Roboto-Regular.ttf");
const DIGITS: &[u8] = include_bytes!("../../panel/assets/fonts/D-DINCondensed.ttf");
#[cfg(preview)]
const WASM: Option<&[u8]> = Some(include_bytes!(env!("LAIR_PREVIEW_WASM")));
#[cfg(not(preview))]
const WASM: Option<&[u8]> = None;

/// The largest file of an add-on the page loads.
const MAX_FILE: u64 = 1 << 20;
/// How many files the page loads at most.
const MAX_FILES: usize = 64;

pub struct Response {
    pub status: u16,
    pub kind: &'static str,
    pub body: Vec<u8>,
}

fn ok(kind: &'static str, body: impl Into<Vec<u8>>) -> Response {
    Response {
        status: 200,
        kind,
        body: body.into(),
    }
}

fn not_found() -> Response {
    Response {
        status: 404,
        kind: "text/plain; charset=utf-8",
        body: b"not found".to_vec(),
    }
}

/// The files of the add-on, as paths with `/`, skipping hidden files and
/// links, with their modification times.
pub fn files(dir: &Path) -> Vec<(String, u128)> {
    let mut found = Vec::new();
    let mut dirs = vec![(dir.to_owned(), String::new())];
    while let Some((at, prefix)) = dirs.pop() {
        let Ok(entries) = fs::read_dir(&at) else {
            continue;
        };
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            let Ok(meta) = entry.metadata() else {
                continue;
            };
            if name.starts_with('.') || entry.file_type().is_ok_and(|t| t.is_symlink()) {
                continue;
            }
            let path = format!("{prefix}{name}");
            if meta.is_dir() {
                if prefix.matches('/').count() < 3 {
                    dirs.push((entry.path(), format!("{path}/")));
                }
            } else if meta.len() <= MAX_FILE {
                let time = meta
                    .modified()
                    .ok()
                    .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                    .map_or(0, |d| d.as_nanos());
                found.push((path, time));
            }
        }
    }
    found.sort();
    found.truncate(MAX_FILES);
    found
}

/// A request path inside the add-on folder, or nothing.
fn inside(dir: &Path, path: &str) -> Option<std::path::PathBuf> {
    let path = decode(path)?;
    let relative = Path::new(&path);
    let plain = relative
        .components()
        .all(|c| matches!(c, Component::Normal(n) if !n.to_string_lossy().starts_with('.')));
    (plain && !path.is_empty()).then(|| dir.join(relative))
}

/// Undo the percent encoding of a URL path.
fn decode(path: &str) -> Option<String> {
    let mut bytes = Vec::new();
    let mut rest = path.bytes();
    while let Some(b) = rest.next() {
        if b == b'%' {
            let hex = [rest.next()?, rest.next()?];
            bytes.push(u8::from_str_radix(std::str::from_utf8(&hex).ok()?, 16).ok()?);
        } else {
            bytes.push(b);
        }
    }
    String::from_utf8(bytes).ok()
}

/// The answer to a GET of `path`.
pub fn respond(dir: &Path, path: &str) -> Response {
    let path = path.split('?').next().unwrap_or_default();
    match path {
        "/" => ok("text/html; charset=utf-8", PAGE),
        "/preview.wasm" => WASM.map_or_else(not_found, |wasm| ok("application/wasm", wasm)),
        "/font/body.ttf" => ok("font/ttf", FONT),
        "/font/digits.ttf" => ok("font/ttf", DIGITS),
        "/files" => {
            let paths: Vec<_> = files(dir).into_iter().map(|(path, _)| path).collect();
            ok(
                "application/json",
                serde_json::to_vec(&paths).expect("strings serialize"),
            )
        }
        "/version" => {
            let mut version = 0u128;
            for (path, time) in files(dir) {
                for b in path.bytes() {
                    version = version.wrapping_mul(31).wrapping_add(u128::from(b));
                }
                version = version.wrapping_mul(31).wrapping_add(time);
            }
            ok("text/plain", version.to_string())
        }
        _ => {
            let Some(file) = path.strip_prefix("/file/").and_then(|p| inside(dir, p)) else {
                return not_found();
            };
            let listed = files(dir)
                .iter()
                .any(|(listed, _)| dir.join(listed) == file);
            match fs::read(&file) {
                Ok(bytes) if listed => ok("application/octet-stream", bytes),
                _ => not_found(),
            }
        }
    }
}

fn serve(dir: &Path, stream: TcpStream) -> io::Result<()> {
    let mut reader = BufReader::new(stream.try_clone()?);
    let mut line = String::new();
    reader.read_line(&mut line)?;
    // Skip the headers.
    let mut header = String::new();
    while reader.read_line(&mut header)? > 2 {
        header.clear();
    }
    let mut parts = line.split_whitespace();
    let response = match (parts.next(), parts.next()) {
        (Some("GET"), Some(path)) => respond(dir, path),
        _ => Response {
            status: 405,
            kind: "text/plain",
            body: Vec::new(),
        },
    };
    let mut stream = stream;
    write!(
        stream,
        "HTTP/1.1 {} {}\r\nContent-Type: {}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n",
        response.status,
        if response.status == 200 { "OK" } else { "Error" },
        response.kind,
        response.body.len()
    )?;
    stream.write_all(&response.body)
}

pub fn run(dir: &Path, port: u16) -> Result<(), String> {
    if WASM.is_none() {
        return Err("this lair has no preview: build it with make lair".into());
    }
    let listener =
        TcpListener::bind(("127.0.0.1", port)).map_err(|e| format!("port {port}: {e}"))?;
    println!(
        "Previewing {} on http://127.0.0.1:{port}/ . Stop with Ctrl-C.",
        dir.display()
    );
    for stream in listener.incoming().flatten() {
        if let Err(error) = serve(dir, stream) {
            eprintln!("lair dev: {error}");
        }
    }
    Ok(())
}

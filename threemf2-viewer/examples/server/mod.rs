//! Builds the viewer for the browser and serves its page on this computer, for the examples.

use std::error::Error;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Component, Path, PathBuf};
use std::process::Command;
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};

const TARGET: &str = "wasm32-unknown-unknown";

/// What is served besides the page.
#[derive(Default)]
pub struct Extras {
    /// Folders with the start of their links, such as `files/`.
    pub folders: Vec<(&'static str, PathBuf)>,
    /// Gets the texts that the page sends.
    pub messages: Option<Mutex<Sender<String>>>,
}

fn page() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("web")
}

fn workspace() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..")
}

/// Builds the viewer with both readers.
pub fn build() -> Result<(), Box<dyn Error>> {
    build_into("pkg", &[])?;
    // The page only loads this one if it is chosen in the settings
    build_into("pkg-fast", &["--features", "experimental-fast-read"])
}

fn build_into(folder: &str, options: &[&str]) -> Result<(), Box<dyn Error>> {
    run(Command::new(env!("CARGO"))
        .current_dir(workspace())
        .args(["build", "--release", "-p", "threemf2-viewer", "--lib"])
        .args(["--target", TARGET, "--target-dir", "target"])
        .args(options))?;
    run(Command::new("wasm-bindgen")
        .args(["--target", "web", "--no-typescript", "--out-dir"])
        .arg(page().join(folder))
        .arg(workspace().join(format!("target/{TARGET}/release/threemf2_viewer.wasm"))))
}

fn run(command: &mut Command) -> Result<(), Box<dyn Error>> {
    let status = command
        .status()
        .map_err(|error| format!("{command:?} cannot run: {error}"))?;
    if !status.success() {
        return Err(format!("{command:?} failed").into());
    }
    Ok(())
}

/// Answers browsers until the program ends.
pub fn serve(listener: TcpListener, extras: Extras) {
    let extras = Arc::new(extras);
    for stream in listener.incoming() {
        let extras = Arc::clone(&extras);
        std::thread::spawn(move || {
            // A closed connection only concerns the browser
            let _ = answer(stream?, &extras);
            Ok::<_, std::io::Error>(())
        });
    }
}

fn answer(stream: TcpStream, extras: &Extras) -> std::io::Result<()> {
    let mut reader = BufReader::new(stream.try_clone()?);
    let mut request = String::new();
    reader.read_line(&mut request)?;
    let mut length = 0;
    let mut line = String::new();
    while reader.read_line(&mut line)? > 2 {
        if let Some((name, value)) = line.split_once(':')
            && name.eq_ignore_ascii_case("content-length")
        {
            length = value.trim().parse().unwrap_or(0);
        }
        line.clear();
    }

    let mut words = request.split_whitespace();
    if words.next() == Some("POST") {
        let mut text = String::new();
        reader.take(length).read_to_string(&mut text)?;
        if let Some(messages) = &extras.messages
            && let Ok(messages) = messages.lock()
        {
            // Nobody listens anymore at the end
            let _ = messages.send(text);
        }
        return respond(&stream, "204 No Content", "text/plain", &[]);
    }

    let path = words.next().unwrap_or("/");
    let path = path.split('?').next().unwrap_or_default();
    let file = find_file(path.trim_start_matches('/'), extras);
    let kind = match file.extension().and_then(|extension| extension.to_str()) {
        Some("html") => "text/html",
        Some("js") => "text/javascript",
        Some("css") => "text/css",
        Some("wasm") => "application/wasm",
        _ => "application/octet-stream",
    };
    match std::fs::read(&file) {
        Ok(content) => respond(&stream, "200 OK", kind, &content),
        Err(_) => respond(&stream, "404 Not Found", kind, &[]),
    }
}

fn find_file(path: &str, extras: &Extras) -> PathBuf {
    for (start, folder) in &extras.folders {
        if let Some(file) = path.strip_prefix(start) {
            return folder.join(inside(file));
        }
    }
    // The demo files of `web/demos.json` stay where they are in the repository
    if let Some(demo) = path.strip_prefix("demos/")
        && demo.ends_with(".3mf")
    {
        return workspace().join(inside(demo));
    }
    page().join(if path.is_empty() {
        PathBuf::from("index.html")
    } else {
        inside(path)
    })
}

fn respond(
    mut stream: &TcpStream,
    status: &str,
    kind: &str,
    content: &[u8],
) -> std::io::Result<()> {
    write!(
        stream,
        "HTTP/1.1 {status}\r\nContent-Type: {kind}\r\nContent-Length: {}\r\n\
         Cache-Control: no-store\r\nConnection: close\r\n\r\n",
        content.len()
    )?;
    stream.write_all(content)
}

/// Returns the path without anything that leads out of a folder.
fn inside(path: &str) -> PathBuf {
    Path::new(path)
        .components()
        .filter(|component| matches!(component, Component::Normal(_)))
        .collect()
}

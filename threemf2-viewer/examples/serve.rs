//! Builds the viewer for the browser and serves its page on this computer.
//!
//! Run with: cargo run -p threemf2-viewer --example serve -- [folder with 3MF files]
//!
//! It needs the target `wasm32-unknown-unknown` and `wasm-bindgen` in the same version as in
//! `Cargo.lock`. Files of the folder can be opened with a link: <http://localhost:8080/?file=files/name.3mf>

use std::error::Error;
use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Component, Path, PathBuf};
use std::process::Command;

const ADDRESS: &str = "127.0.0.1:8080";

fn main() -> Result<(), Box<dyn Error>> {
    let workspace = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let page = Path::new(env!("CARGO_MANIFEST_DIR")).join("web");
    let files = std::env::args().nth(1).map(PathBuf::from);
    build(&page, "pkg", &[])?;
    // The page only loads this one if it is chosen in the settings
    build(&page, "pkg-fast", &["--features", "experimental-fast-read"])?;

    let listener = TcpListener::bind(ADDRESS)?;
    println!("Open http://localhost:8080");
    for stream in listener.incoming() {
        let (page, workspace, files) = (page.clone(), workspace.clone(), files.clone());
        std::thread::spawn(move || {
            // A closed connection only concerns the browser
            let _ = answer(stream?, &page, &workspace, files.as_deref());
            Ok::<_, std::io::Error>(())
        });
    }
    Ok(())
}

fn build(page: &Path, folder: &str, options: &[&str]) -> Result<(), Box<dyn Error>> {
    let target = "wasm32-unknown-unknown";
    let workspace = page.ancestors().nth(2).ok_or("the workspace is missing")?;
    run(Command::new(env!("CARGO"))
        .current_dir(workspace)
        .args(["build", "--release", "-p", "threemf2-viewer", "--lib"])
        .args(["--target", target, "--target-dir", "target"])
        .args(options))?;
    run(Command::new("wasm-bindgen")
        .args(["--target", "web", "--no-typescript", "--out-dir"])
        .arg(page.join(folder))
        .arg(workspace.join(format!("target/{target}/release/threemf2_viewer.wasm"))))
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

fn answer(
    mut stream: TcpStream,
    page: &Path,
    workspace: &Path,
    files: Option<&Path>,
) -> std::io::Result<()> {
    let mut reader = BufReader::new(stream.try_clone()?);
    let mut request = String::new();
    reader.read_line(&mut request)?;
    // The rest of the request does not matter, but has to be read
    let mut line = String::new();
    while reader.read_line(&mut line)? > 2 {
        line.clear();
    }

    let path = request.split_whitespace().nth(1).unwrap_or("/");
    let path = path.split('?').next().unwrap_or_default();
    let path = path.trim_start_matches('/');
    let file = match (path.strip_prefix("files/"), files) {
        (Some(file), Some(files)) => files.join(inside(file)),
        // The demo files of `web/demos.json` stay where they are in the repository
        _ if path.starts_with("demos/") && path.ends_with(".3mf") => {
            workspace.join(inside(&path["demos/".len()..]))
        }
        _ if path.is_empty() => page.join("index.html"),
        _ => page.join(inside(path)),
    };

    let (status, content) = match std::fs::read(&file) {
        Ok(content) => ("200 OK", content),
        Err(_) => ("404 Not Found", Vec::new()),
    };
    let kind = match file.extension().and_then(|extension| extension.to_str()) {
        Some("html") => "text/html",
        Some("js") => "text/javascript",
        Some("css") => "text/css",
        Some("wasm") => "application/wasm",
        _ => "application/octet-stream",
    };
    write!(
        stream,
        "HTTP/1.1 {status}\r\nContent-Type: {kind}\r\nContent-Length: {}\r\n\
         Cache-Control: no-store\r\nConnection: close\r\n\r\n",
        content.len()
    )?;
    stream.write_all(&content)
}

/// Returns the path without anything that leads out of a folder.
fn inside(path: &str) -> PathBuf {
    Path::new(path)
        .components()
        .filter(|component| matches!(component, Component::Normal(_)))
        .collect()
}

//! Builds the viewer for the browser and serves its page on this computer.
//!
//! Run with: cargo run -p threemf2-viewer --example serve -- [folder with 3MF files]
//!
//! It needs the target `wasm32-unknown-unknown` and `wasm-bindgen` in the same version as in
//! `Cargo.lock`. Files of the folder can be opened with a link: <http://localhost:8080/?file=files/name.3mf>

mod server;

use std::error::Error;
use std::net::TcpListener;
use std::path::PathBuf;

const ADDRESS: &str = "127.0.0.1:8080";

fn main() -> Result<(), Box<dyn Error>> {
    let files = std::env::args().nth(1).map(PathBuf::from);
    server::build()?;
    let listener = TcpListener::bind(ADDRESS)?;
    println!("Open http://localhost:8080");
    let folders = files.map(|folder| ("files/", folder)).into_iter().collect();
    server::serve(
        listener,
        server::Extras {
            folders,
            messages: None,
        },
    );
    Ok(())
}

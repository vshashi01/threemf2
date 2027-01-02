//! Tests the page of the viewer in a browser without a window.
//!
//! Run with: cargo run --release -p threemf2-viewer --example test_page -- [--no-build] [--software] [part of a name]
//!
//! It needs the same as the example `serve`, and Chrome or Edge. `BROWSER` can have the path of another browser that is
//! based on Chromium. With `--no-build`, the viewer from the last build is used. `--software` is for computers without a
//! graphics card. The tests are in `page-tests/tests.js`.

mod server;

use std::error::Error;
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::Mutex;
use std::sync::mpsc::channel;
use std::time::Duration;

/// How long to wait for the next message of the page.
const TIMEOUT: Duration = Duration::from_secs(180);

const BROWSERS: [&str; 7] = [
    "google-chrome",
    "chromium",
    "C:/Program Files/Google/Chrome/Application/chrome.exe",
    "C:/Program Files (x86)/Google/Chrome/Application/chrome.exe",
    "C:/Program Files (x86)/Microsoft/Edge/Application/msedge.exe",
    "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
    "/Applications/Microsoft Edge.app/Contents/MacOS/Microsoft Edge",
];

/// A browser with its own profile, which is closed and deleted at the end.
struct Browser {
    process: Child,
    profile: PathBuf,
}

impl Browser {
    fn open(link: &str, is_software: bool) -> Result<Self, Box<dyn Error>> {
        let profile =
            std::env::temp_dir().join(format!("threemf2-page-tests-{}", std::process::id()));
        let others = BROWSERS.map(String::from);
        for name in std::env::var("BROWSER").into_iter().chain(others) {
            let mut command = Command::new(&name);
            command
                .args([
                    "--headless=new",
                    "--no-first-run",
                    "--no-default-browser-check",
                ])
                .args(["--window-size=1400,1000", "--enable-unsafe-webgpu"])
                .arg("--disable-renderer-backgrounding")
                .arg(format!("--user-data-dir={}", profile.display()));
            if is_software {
                // On Linux, WebGPU and the rest of the page can only share images if both use Vulkan
                command.args([
                    "--use-webgpu-adapter=swiftshader",
                    "--use-angle=swiftshader",
                    "--enable-unsafe-swiftshader",
                    "--use-vulkan=swiftshader",
                    "--enable-features=Vulkan",
                    "--disable-vulkan-surface",
                ]);
            }
            command
                .arg(link)
                .stdout(Stdio::null())
                .stderr(Stdio::null());
            if let Ok(process) = command.spawn() {
                println!("Testing with {name}");
                return Ok(Self { process, profile });
            }
        }
        Err("no Chrome or Edge was found. Set BROWSER to the path of one".into())
    }
}

impl Drop for Browser {
    fn drop(&mut self) {
        let _ = self.process.kill();
        let _ = self.process.wait();
        // Its other processes may still be closing files
        for _ in 0..20 {
            if std::fs::remove_dir_all(&self.profile).is_ok() {
                break;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    }
}

fn main() -> Result<(), Box<dyn Error>> {
    let (options, names): (Vec<_>, Vec<_>) = std::env::args()
        .skip(1)
        .partition(|argument| argument.starts_with("--"));
    let has = |name: &str| options.iter().any(|option| option == name);
    if !has("--no-build") {
        server::build()?;
    }

    let listener = TcpListener::bind("127.0.0.1:0")?;
    let port = listener.local_addr()?.port();
    let (sender, messages) = channel();
    let tests = Path::new(env!("CARGO_MANIFEST_DIR")).join("page-tests");
    let extras = server::Extras {
        folders: vec![("page-tests/", tests)],
        messages: Some(Mutex::new(sender)),
    };
    std::thread::spawn(move || server::serve(listener, extras));

    let filter = names.join("%20").replace(' ', "%20");
    let small = if has("--software") { "&small" } else { "" };
    let link = format!("http://localhost:{port}/page-tests/index.html?only={filter}{small}");
    let _browser = Browser::open(&link, has("--software"))?;
    loop {
        let message = messages
            .recv_timeout(TIMEOUT)
            .map_err(|_| "the page does not answer anymore")?;
        match message.strip_prefix("end: ") {
            Some("passed") => return Ok(()),
            Some(result) => return Err(result.into()),
            None => println!("{message}"),
        }
    }
}

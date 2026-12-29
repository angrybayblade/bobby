//! The Bobby server the released app carries, in Bobby.app/Contents/Resources/bobby (native/tools/bundle.sh puts it
//! there). When no server was named, the app uses the Bobby already running here, or starts that one in the
//! background and stops it again on quit: one download, nothing to start first. A build run from cargo has no bundle,
//! so it keeps to the default address, as before.
use std::io::Read;
use std::net::{SocketAddr, TcpStream};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// A server this app started, which it stops when it quits.
pub struct Started {
    bobby: PathBuf,
}

impl Started {
    /// Asks the server to stop, without waiting for it: `bobby stop` outlives the app's last moments.
    pub fn stop(&self) {
        let _ = Command::new(&self.bobby).arg("stop").stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn();
    }
}

/// The server to use when none was named: its address, and whether this app started it. None leaves the default
/// address alone: something answers there already, or this app carries no server, or it couldn't start.
pub fn ensure(default: &str) -> Option<(String, Option<Started>)> {
    if answers(default) {
        return None;
    }
    let bobby = bundled()?;
    // `bobby start` returns the Bobby running here (on any port), or starts one in the background and waits for it.
    let out = Command::new(&bobby).arg("start").env("PATH", login_path()).stdin(Stdio::null()).output();
    let out = match out {
        Ok(out) if out.status.success() => out,
        Ok(out) => {
            eprintln!("bobby: the bundled server didn't start: {}", String::from_utf8_lossy(&out.stderr).trim());
            return None;
        }
        Err(error) => {
            eprintln!("bobby: couldn't run the bundled server: {error}");
            return None;
        }
    };
    let text = String::from_utf8_lossy(&out.stdout);
    let url = text.lines().find_map(|line| line.trim().strip_prefix("▶ "))?.trim_end_matches('/').to_string();
    let started = text.contains("started Bobby in the background");
    Some((url, started.then_some(Started { bobby })))
}

/// Whether a server answers at this address (`http://host:port`) within a moment.
fn answers(url: &str) -> bool {
    let addr = url.trim_start_matches("http://").trim_end_matches('/');
    addr.parse::<SocketAddr>().is_ok_and(|addr| TcpStream::connect_timeout(&addr, Duration::from_millis(300)).is_ok())
}

/// The server inside this app's bundle, if it is one.
fn bundled() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?.canonicalize().ok()?;
    let bobby = exe.parent()?.parent()?.join("Resources").join("bobby");
    bobby.is_file().then_some(bobby)
}

/// The PATH the user's shell sets up. An app opened from the Finder gets only the system's, without the folders git,
/// gh, claude and the language servers are usually installed in; the server finds them through this one.
fn login_path() -> String {
    const MARK: &str = "__BOBBY_PATH__";
    let shell = std::env::var("SHELL").unwrap_or_else(|_| "/bin/zsh".into());
    let asked = Command::new(shell)
        .args(["-ilc", &format!("printf '{MARK}%s' \"$PATH\"")])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn();
    // A shell whose startup files wait on something gets five seconds, then the usual folders do instead.
    if let Ok(mut child) = asked {
        let until = Instant::now() + Duration::from_secs(5);
        while Instant::now() < until {
            if let Ok(Some(_)) = child.try_wait() {
                let mut out = String::new();
                if child.stdout.take().is_some_and(|mut s| s.read_to_string(&mut out).is_ok()) {
                    if let Some((_, path)) = out.rsplit_once(MARK) {
                        if !path.trim().is_empty() {
                            return path.trim().to_string();
                        }
                    }
                }
                break;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        let _ = child.kill();
    }
    let home = std::env::var("HOME").unwrap_or_default();
    let usual = ["/opt/homebrew/bin", "/usr/local/bin", &format!("{home}/.local/bin"), &format!("{home}/.bun/bin")];
    let current = std::env::var("PATH").unwrap_or_else(|_| "/usr/bin:/bin:/usr/sbin:/sbin".into());
    format!("{}:{current}", usual.join(":"))
}

//! One copy of the app per computer: copies share one pairing, so both would answer every message. The running copy holds a local port and greets whoever connects; a second copy sees the greeting and
//! stops. The OS frees the port when the app exits, even after a crash, so there's no stale lock to clean up. The
//! greeting is the one earlier versions send, so old and new copies detect each other.
use std::io::{Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

pub const PORT: u16 = 47613;
pub const GREETING: &str = "ai-engineer";

/// Holds the claim while it lives (the listener thread greets every connection).
pub struct InstanceGuard {
    stop: Arc<AtomicBool>,
    addr: SocketAddr,
    /// Another copy of the app (the console's `stop`) asked this one to stop, with the right token.
    requested: Arc<AtomicBool>,
    /// Another copy of the desktop app was started and asked this one to show its window (`show <token>`).
    show: Arc<AtomicBool>,
}

impl InstanceGuard {
    /// The port this copy holds.
    pub fn port(&self) -> u16 {
        self.addr.port()
    }

    pub fn stop_requested(&self) -> bool {
        self.requested.load(Ordering::SeqCst)
    }

    /// Whether a second start asked this copy to show its window (cleared by asking).
    pub fn take_show_request(&self) -> bool {
        self.show.swap(false, Ordering::SeqCst)
    }

    /// The show request's flag itself, to look at (not clear) while the guard stays where it is.
    pub fn show_flag(&self) -> Arc<AtomicBool> {
        self.show.clone()
    }

    /// Runs `then` once another copy has asked this one to stop. Both front ends end themselves with it.
    pub fn on_stop(&self, then: impl FnOnce() + Send + 'static) {
        let (asked, let_go) = (self.requested.clone(), self.stop.clone());
        std::thread::spawn(move || {
            while !asked.load(Ordering::SeqCst) {
                if let_go.load(Ordering::SeqCst) {
                    return;
                }
                std::thread::sleep(Duration::from_millis(250));
            }
            then();
        });
    }
}

impl Drop for InstanceGuard {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        // Wake the accept loop so the thread ends and the port is released.
        let _ = TcpStream::connect_timeout(&self.addr, Duration::from_millis(200));
    }
}

#[derive(Debug)]
pub enum Claim {
    /// No other copy: this one now holds the claim (keep the guard).
    Held(InstanceGuard),
    /// Something that isn't this app owns the port: not an application lock, carry on without one.
    Foreign,
    /// Another copy of the app greeted us: stop.
    Other,
}

impl std::fmt::Debug for InstanceGuard {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "InstanceGuard({})", self.addr)
    }
}

pub fn claim_instance(port: u16) -> Claim {
    claim_instance_with(port, None)
}

/// `claim_instance`, and a connection that says `stop <token>` (the token only this user can read, from a file in the app's
/// data folder) after the greeting makes `stop_requested` true.
pub fn claim_instance_with(port: u16, stop_token: Option<String>) -> Claim {
    let addr = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
    match TcpListener::bind(addr) {
        Ok(listener) => {
            let addr = listener.local_addr().unwrap_or(addr);
            let stop = Arc::new(AtomicBool::new(false));
            let flag = stop.clone();
            let requested = Arc::new(AtomicBool::new(false));
            let asked = requested.clone();
            let show = Arc::new(AtomicBool::new(false));
            let shown = show.clone();
            std::thread::spawn(move || {
                for conn in listener.incoming() {
                    if flag.load(Ordering::SeqCst) {
                        break;
                    }
                    let Ok(mut c) = conn else {
                        // (Out of file handles, say: asked again at once it would only spin.)
                        std::thread::sleep(Duration::from_millis(100));
                        continue;
                    };
                    {
                        let _ = c.write_all(format!("{GREETING}\n").as_bytes());
                        let Some(token) = &stop_token else { continue };
                        // (A copy that only wanted the greeting says nothing and is let go after a moment.)
                        let _ = c.set_read_timeout(Some(Duration::from_millis(300)));
                        let mut buf = [0u8; 256];
                        if let Ok(n) = c.read(&mut buf) {
                            let said = String::from_utf8_lossy(&buf[..n]);
                            if said.trim_end() == format!("stop {token}") {
                                asked.store(true, Ordering::SeqCst);
                                let _ = c.write_all(b"stopping\n");
                            } else if said.trim_end() == format!("show {token}") {
                                shown.store(true, Ordering::SeqCst);
                                let _ = c.write_all(b"showing\n");
                            }
                        }
                    }
                }
            });
            Claim::Held(InstanceGuard {
                stop,
                addr,
                requested,
                show,
            })
        }
        // Something else may own the port; only a greeting proves it's another copy of the app.
        Err(_) => {
            if greets(port) {
                Claim::Other
            } else {
                Claim::Foreign
            }
        }
    }
}

fn greets(port: u16) -> bool {
    let addr = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
    let Ok(mut s) = TcpStream::connect_timeout(&addr, Duration::from_secs(1)) else {
        return false;
    };
    let _ = s.set_read_timeout(Some(Duration::from_secs(1)));
    let mut buf = [0u8; 64];
    match s.read(&mut buf) {
        Ok(n) => String::from_utf8_lossy(&buf[..n]).starts_with(GREETING),
        Err(_) => false,
    }
}

/// Asks the running copy on `port` to stop. Ok(false): no copy of the app is running there.
pub fn request_stop(port: u16, token: &str) -> Result<bool, String> {
    match ask(port, "stop", token)? {
        None => Ok(false),
        Some(answer) if answer.starts_with("stopping") => Ok(true),
        Some(_) => Err(
            "The running copy didn't accept the request (it was started by another user).".into(),
        ),
    }
}

/// Whether a copy of the app answers on `port`.
pub fn running(port: u16) -> bool {
    greets(port)
}

/// Asks the running copy on `port` to show its window (a second start of the desktop app does this, then ends).
/// Ok(false): no copy of the app is running there.
pub fn request_show(port: u16, token: &str) -> Result<bool, String> {
    Ok(ask(port, "show", token)?.is_some_and(|a| a.starts_with("showing")))
}

/// Sends `verb token` to the copy of the app on `port` and returns what it answers; None when no copy is there.
fn ask(port: u16, verb: &str, token: &str) -> Result<Option<String>, String> {
    let addr = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
    let Ok(mut s) = TcpStream::connect_timeout(&addr, Duration::from_secs(1)) else {
        return Ok(None);
    };
    let _ = s.set_read_timeout(Some(Duration::from_secs(2)));
    let mut buf = [0u8; 64];
    let n = s.read(&mut buf).unwrap_or(0);
    if !String::from_utf8_lossy(&buf[..n]).starts_with(GREETING) {
        return Ok(None);
    }
    s.write_all(format!("{verb} {token}\n").as_bytes())
        .map_err(|e| e.to_string())?;
    let n = s.read(&mut buf).unwrap_or(0);
    Ok(Some(String::from_utf8_lossy(&buf[..n]).into_owned()))
}

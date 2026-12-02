//! One copy of the app per computer (port of app/src/instance.ts): copies share one pairing, so both would answer
//! every message. The running copy holds a local port and greets whoever connects; a second copy sees the greeting and
//! stops. The OS frees the port when the app exits, even after a crash, so there's no stale lock to clean up. The
//! greeting is the same as the Bun app's, so either app detects the other.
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
    let addr = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
    match TcpListener::bind(addr) {
        Ok(listener) => {
            let addr = listener.local_addr().unwrap_or(addr);
            let stop = Arc::new(AtomicBool::new(false));
            let flag = stop.clone();
            std::thread::spawn(move || {
                for conn in listener.incoming() {
                    if flag.load(Ordering::SeqCst) {
                        break;
                    }
                    if let Ok(mut c) = conn {
                        let _ = c.write_all(format!("{GREETING}\n").as_bytes());
                    }
                }
            });
            Claim::Held(InstanceGuard { stop, addr })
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

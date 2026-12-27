//! Minimal Source RCON client (what Factorio speaks). One command at a time, in order.
//! Packet: int32 size (= 10 + body), int32 id, int32 type, body (UTF-8), two NULs. Ids start at 1 and rise per packet;
//! the auth id is the first. Type 3 authenticates, 2 runs a command; the server answers an auth with an empty type-0
//! packet first (skipped) then a type-2 one carrying the same id, or id -1 for a rejected password. A reply is matched
//! by id (anything else, like the late answer of a command that timed out, is dropped); TCP fragments accumulate.
use crate::secret::Secret;
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

#[derive(Debug, Clone, PartialEq)]
pub enum RconError {
    /// The game refused the password: asking again with it changes nothing.
    Password,
    Other(String),
}

impl std::fmt::Display for RconError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            RconError::Password => "Factorio rejected the RCON password",
            RconError::Other(why) => why,
        })
    }
}

impl std::error::Error for RconError {}

/// Why a game couldn't be reached: nothing came back at all, or the computer is there and nothing listens.
pub const NOBODY: &str = "nobody answers at that address";
pub const NOT_HOSTING: &str =
    "nothing is listening there: no multiplayer game is being hosted (or Factorio is closed)";

/// The largest packet body-plus-header read from the server (Factorio answers far below this).
pub const MAX_FRAME: usize = 16 * 1024 * 1024;

#[derive(Clone, Debug)]
pub struct RconOptions {
    pub host: String,
    pub port: u16,
    pub password: Secret,
    /// Per answer (default ten seconds).
    pub timeout: Duration,
}

impl RconOptions {
    pub fn new(host: &str, port: u16, password: &str) -> RconOptions {
        RconOptions {
            host: host.into(),
            port,
            password: Secret::new(password),
            timeout: Duration::from_secs(10),
        }
    }
}

pub struct Rcon {
    options: RconOptions,
    stream: Option<TcpStream>,
    buffer: Vec<u8>,
    next_id: i32,
    auth_id: i32,
}

struct Packet {
    id: i32,
    kind: i32,
    body: String,
}

/// Encodes one packet.
pub fn encode(id: i32, kind: i32, body: &str) -> Vec<u8> {
    let payload = body.as_bytes();
    let mut p = Vec::with_capacity(14 + payload.len());
    p.extend_from_slice(&(10 + payload.len() as i32).to_le_bytes());
    p.extend_from_slice(&id.to_le_bytes());
    p.extend_from_slice(&kind.to_le_bytes());
    p.extend_from_slice(payload);
    p.extend_from_slice(&[0, 0]);
    p
}

/// Said while the game isn't reachable and after Factorio's settings were detected: Factorio reads `config.ini` once, at startup.
pub const RESTART_HINT: &str = "If you changed config.ini while Factorio was open, restart Factorio: it reads its RCON settings only at startup.";

/// The line for an app that can't reach the game yet: the address it tries.
pub fn waiting_line(host: &str, port: u16) -> String {
    format!(
        "Waiting for Factorio at {host}:{port}... host a multiplayer game (it can be private) so RCON is open. {RESTART_HINT}"
    )
}

/// The rule: Factorio still listens on this PC's loopback while the settings name another of this PC's addresses (it was
/// started before `config.ini` changed): the named address refuses, 127.0.0.1 on the same port accepts.
pub fn still_on_loopback(
    host_is_own_other_address: bool,
    named_accepts: bool,
    loopback_accepts: bool,
) -> bool {
    host_is_own_other_address && !named_accepts && loopback_accepts
}

/// What to tell when that is so (`host`: the address the settings name).
pub fn still_on_loopback_line(host: &str, port: u16) -> String {
    format!(
        "Factorio is still listening on 127.0.0.1:{port}, not on {host}:{port}: restart it so it reads the new address."
    )
}

/// Whether `host` is an address of this PC other than loopback (an address can only be bound where it belongs).
fn is_own_other_address(host: &str) -> bool {
    host.parse::<std::net::IpAddr>().is_ok_and(|ip| {
        !ip.is_loopback() && !ip.is_unspecified() && std::net::UdpSocket::bind((ip, 0)).is_ok()
    })
}

async fn accepts(host: &str, port: u16) -> bool {
    matches!(
        tokio::time::timeout(Duration::from_secs(1), TcpStream::connect((host, port))).await,
        Ok(Ok(_))
    )
}

/// The line that says Factorio still listens on 127.0.0.1 while the settings name this PC's other address, else None. Only a
/// TCP connect, closed at once: the RCON password goes to no address the settings don't name, and nothing falls back to it.
pub async fn stale_listener(host: &str, port: u16) -> Option<String> {
    if !is_own_other_address(host) {
        return None;
    }
    let named = accepts(host, port).await;
    let loopback = !named && accepts("127.0.0.1", port).await;
    still_on_loopback(true, named, loopback).then(|| still_on_loopback_line(host, port))
}

impl Rcon {
    pub fn new(options: RconOptions) -> Rcon {
        Rcon {
            options,
            stream: None,
            buffer: vec![],
            next_id: 1,
            auth_id: -2,
        }
    }

    pub fn connected(&self) -> bool {
        self.stream.is_some()
    }

    pub async fn connect(&mut self) -> Result<(), RconError> {
        if self.connected() {
            return Ok(());
        }
        // (The system's own limit for an address that never answers is minutes.)
        let address = (self.options.host.as_str(), self.options.port);
        let stream = tokio::time::timeout(self.options.timeout, TcpStream::connect(address))
            .await
            .map_err(|_| RconError::Other(NOBODY.into()))?
            .map_err(|e| {
                RconError::Other(match e.kind() {
                    std::io::ErrorKind::ConnectionRefused => NOT_HOSTING.into(),
                    _ => format!("{NOBODY} ({e})"),
                })
            })?;
        self.stream = Some(stream);
        self.buffer.clear();
        self.auth_id = self.next_id;
        let password = self.options.password.clone();
        match self.send(3, password.expose()).await {
            Ok(_) => Ok(()),
            Err(e) => {
                self.close();
                Err(e)
            }
        }
    }

    /// Run a console command and return its rcon.print output.
    pub async fn command(&mut self, text: &str) -> Result<String, RconError> {
        self.send(2, text).await
    }

    /// `command` for a call the whole session hangs on: a long autosave or a heavy tick holds the answer back, so it is
    /// waited for six times as long. A closed socket still fails at once.
    pub async fn command_patiently(&mut self, text: &str) -> Result<String, RconError> {
        self.send_within(2, text, self.options.timeout * 6).await
    }

    pub fn close(&mut self) {
        self.stream = None;
        self.buffer.clear();
    }

    async fn send(&mut self, kind: i32, body: &str) -> Result<String, RconError> {
        self.send_within(kind, body, self.options.timeout).await
    }

    async fn send_within(
        &mut self,
        kind: i32,
        body: &str,
        timeout: Duration,
    ) -> Result<String, RconError> {
        if self.stream.is_none() {
            return Err(RconError::Other("RCON is not connected".into()));
        }
        let id = self.next_id;
        self.next_id += 1;
        let packet = encode(id, kind, body);
        let result = tokio::time::timeout(timeout, async {
            // Held here while it's written: given up on midway (no answer in time, the call dropped), half a packet is on
            // the line and no other may follow it, so the connection goes with it.
            let mut stream = self.stream.take().unwrap();
            stream
                .write_all(&packet)
                .await
                .map_err(|e| RconError::Other(e.to_string()))?;
            self.stream = Some(stream);
            self.wait_for(id).await
        })
        .await;
        match result {
            Ok(r) => r,
            Err(_) => Err(RconError::Other("Factorio didn't answer in time".into())),
        }
    }

    async fn wait_for(&mut self, id: i32) -> Result<String, RconError> {
        loop {
            while let Some(p) = self.take_packet()? {
                if p.id == -1 {
                    self.close();
                    return Err(RconError::Password);
                }
                // While authenticating, only the auth response (type 2) counts.
                if p.id == self.auth_id && p.kind != 2 {
                    continue;
                }
                if p.id == id {
                    return Ok(p.body);
                }
            }
            let mut chunk = [0u8; 4096];
            let n = match self.stream.as_mut() {
                Some(s) => s
                    .read(&mut chunk)
                    .await
                    .map_err(|e| RconError::Other(e.to_string()))?,
                None => return Err(RconError::Other("RCON is not connected".into())),
            };
            if n == 0 {
                self.close();
                return Err(RconError::Other(
                    "Factorio closed the RCON connection".into(),
                ));
            }
            self.buffer.extend_from_slice(&chunk[..n]);
        }
    }

    /// The next whole packet in the buffer. A size that no RCON server sends (under the 10 bytes of id, type and the two
    /// NULs, or over `MAX_FRAME`: the size comes from whatever listens on the port) can't be framed: the connection is
    /// closed, not trusted, and never buffered up to the announced size.
    fn take_packet(&mut self) -> Result<Option<Packet>, RconError> {
        if self.buffer.len() < 4 {
            return Ok(None);
        }
        let size = i32::from_le_bytes(self.buffer[0..4].try_into().unwrap());
        if size < 10 || size as usize > MAX_FRAME {
            self.close();
            return Err(RconError::Other(
                "The RCON server sent a packet that isn't valid; it was disconnected".into(),
            ));
        }
        let total = size as usize + 4;
        if self.buffer.len() < total {
            return Ok(None);
        }
        let id = i32::from_le_bytes(self.buffer[4..8].try_into().unwrap());
        let kind = i32::from_le_bytes(self.buffer[8..12].try_into().unwrap());
        let body = String::from_utf8_lossy(&self.buffer[12..size as usize + 2]).into_owned();
        self.buffer.drain(..total);
        Ok(Some(Packet { id, kind, body }))
    }
}

//! Minimal Source RCON client (what Factorio speaks); port of app/src/rcon.ts. One command at a time, in order.
//! Packet: int32 size (= 10 + body), int32 id, int32 type, body (UTF-8), two NULs. Ids start at 1 and rise per packet;
//! the auth id is the first. Type 3 authenticates, 2 runs a command; the server answers an auth with an empty type-0
//! packet first (skipped) then a type-2 one carrying the same id, or id -1 for a rejected password. A reply is matched
//! by id (anything else, like the late answer of a command that timed out, is dropped); TCP fragments accumulate.
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

#[derive(Debug, Clone, PartialEq)]
pub struct RconError(pub String);

impl std::fmt::Display for RconError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for RconError {}

#[derive(Clone, Debug)]
pub struct RconOptions {
    pub host: String,
    pub port: u16,
    pub password: String,
    /// Per answer (default ten seconds).
    pub timeout: Duration,
}

impl RconOptions {
    pub fn new(host: &str, port: u16, password: &str) -> RconOptions {
        RconOptions {
            host: host.into(),
            port,
            password: password.into(),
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
        let stream = TcpStream::connect((self.options.host.as_str(), self.options.port))
            .await
            .map_err(|e| RconError(e.to_string()))?;
        self.stream = Some(stream);
        self.buffer.clear();
        self.auth_id = self.next_id;
        let password = self.options.password.clone();
        match self.send(3, &password).await {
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

    pub fn close(&mut self) {
        self.stream = None;
        self.buffer.clear();
    }

    async fn send(&mut self, kind: i32, body: &str) -> Result<String, RconError> {
        if self.stream.is_none() {
            return Err(RconError("RCON is not connected".into()));
        }
        let id = self.next_id;
        self.next_id += 1;
        let packet = encode(id, kind, body);
        let timeout = self.options.timeout;
        let result = tokio::time::timeout(timeout, async {
            self.stream
                .as_mut()
                .unwrap()
                .write_all(&packet)
                .await
                .map_err(|e| RconError(e.to_string()))?;
            self.wait_for(id).await
        })
        .await;
        match result {
            Ok(r) => r,
            Err(_) => Err(RconError("Factorio didn't answer in time".into())),
        }
    }

    async fn wait_for(&mut self, id: i32) -> Result<String, RconError> {
        loop {
            while let Some(p) = self.take_packet() {
                if p.id == -1 {
                    self.close();
                    return Err(RconError("Factorio rejected the RCON password".into()));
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
                    .map_err(|e| RconError(e.to_string()))?,
                None => return Err(RconError("RCON is not connected".into())),
            };
            if n == 0 {
                self.close();
                return Err(RconError("Factorio closed the RCON connection".into()));
            }
            self.buffer.extend_from_slice(&chunk[..n]);
        }
    }

    fn take_packet(&mut self) -> Option<Packet> {
        if self.buffer.len() < 4 {
            return None;
        }
        let size = i32::from_le_bytes(self.buffer[0..4].try_into().unwrap());
        if size < 10 {
            // A malformed packet can't be framed: drop the connection's buffer rather than spin.
            self.buffer.clear();
            return None;
        }
        let total = size as usize + 4;
        if self.buffer.len() < total {
            return None;
        }
        let id = i32::from_le_bytes(self.buffer[4..8].try_into().unwrap());
        let kind = i32::from_le_bytes(self.buffer[8..12].try_into().unwrap());
        let body = String::from_utf8_lossy(&self.buffer[12..size as usize + 2]).into_owned();
        self.buffer.drain(..total);
        Some(Packet { id, kind, body })
    }
}

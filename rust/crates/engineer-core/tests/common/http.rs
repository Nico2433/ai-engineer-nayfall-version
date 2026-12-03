//! A tiny scripted HTTP/1.1 server for the model backends' tests: records each request, answers from a queue.
#![allow(dead_code)]
use std::cell::RefCell;
use std::rc::Rc;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

#[derive(Clone, Debug)]
pub struct Seen {
    pub method: String,
    pub path: String,
    pub headers: Vec<(String, String)>,
    pub body: String,
}

impl Seen {
    pub fn header(&self, name: &str) -> Option<String> {
        self.headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.clone())
    }
}

#[derive(Clone)]
pub struct Reply {
    pub status: u16,
    pub content_type: &'static str,
    /// Chunks written one after another (with a pause between them), so a stream arrives fragmented.
    pub chunks: Vec<Vec<u8>>,
    /// Extra response headers (a redirect's Location).
    pub headers: Vec<(&'static str, String)>,
}

impl Reply {
    pub fn redirect(status: u16, location: &str) -> Reply {
        Reply {
            status,
            content_type: "text/plain",
            chunks: vec![],
            headers: vec![("location", location.to_string())],
        }
    }
    pub fn json(status: u16, body: &str) -> Reply {
        Reply {
            status,
            content_type: "application/json",
            chunks: vec![body.as_bytes().to_vec()],
            headers: vec![],
        }
    }
    pub fn sse(chunks: Vec<Vec<u8>>) -> Reply {
        Reply {
            status: 200,
            content_type: "text/event-stream",
            chunks,
            headers: vec![],
        }
    }
}

pub struct Server {
    pub url: String,
    pub seen: Rc<RefCell<Vec<Seen>>>,
}

/// Serves `replies` in order (the last one repeats). Must run inside a LocalSet.
pub async fn serve(replies: Vec<Reply>) -> Server {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://127.0.0.1:{}", listener.local_addr().unwrap().port());
    let seen: Rc<RefCell<Vec<Seen>>> = Default::default();
    let s2 = seen.clone();
    tokio::task::spawn_local(async move {
        let mut n = 0;
        loop {
            let Ok((mut stream, _)) = listener.accept().await else {
                return;
            };
            let reply = replies[n.min(replies.len() - 1)].clone();
            n += 1;
            let s3 = s2.clone();
            tokio::task::spawn_local(async move {
                let mut buf = vec![];
                let mut chunk = [0u8; 4096];
                let head_end = loop {
                    let k = stream.read(&mut chunk).await.unwrap_or(0);
                    if k == 0 {
                        return;
                    }
                    buf.extend_from_slice(&chunk[..k]);
                    if let Some(p) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                        break p;
                    }
                };
                let head = String::from_utf8_lossy(&buf[..head_end]).into_owned();
                let mut lines = head.lines();
                let first: Vec<&str> = lines.next().unwrap_or("").split(' ').collect();
                let headers: Vec<(String, String)> = lines
                    .filter_map(|l| {
                        l.split_once(':')
                            .map(|(k, v)| (k.trim().to_string(), v.trim().to_string()))
                    })
                    .collect();
                let len: usize = headers
                    .iter()
                    .find(|(k, _)| k.eq_ignore_ascii_case("content-length"))
                    .and_then(|(_, v)| v.parse().ok())
                    .unwrap_or(0);
                while buf.len() < head_end + 4 + len {
                    let k = stream.read(&mut chunk).await.unwrap_or(0);
                    if k == 0 {
                        break;
                    }
                    buf.extend_from_slice(&chunk[..k]);
                }
                let body =
                    String::from_utf8_lossy(&buf[(head_end + 4).min(buf.len())..]).into_owned();
                s3.borrow_mut().push(Seen {
                    method: first.first().unwrap_or(&"").to_string(),
                    path: first.get(1).unwrap_or(&"").to_string(),
                    headers,
                    body,
                });
                let extra: String = reply
                    .headers
                    .iter()
                    .map(|(k, v)| format!("{k}: {v}\r\n"))
                    .collect();
                let header = format!(
                    "HTTP/1.1 {} X\r\ncontent-type: {}\r\n{extra}connection: close\r\ntransfer-encoding: chunked\r\n\r\n",
                    reply.status, reply.content_type
                );
                let _ = stream.write_all(header.as_bytes()).await;
                for c in &reply.chunks {
                    let _ = stream
                        .write_all(format!("{:x}\r\n", c.len()).as_bytes())
                        .await;
                    let _ = stream.write_all(c).await;
                    let _ = stream.write_all(b"\r\n").await;
                    let _ = stream.flush().await;
                    tokio::time::sleep(std::time::Duration::from_millis(3)).await;
                }
                let _ = stream.write_all(b"0\r\n\r\n").await;
                let _ = stream.shutdown().await;
            });
        }
    });
    Server { url, seen }
}

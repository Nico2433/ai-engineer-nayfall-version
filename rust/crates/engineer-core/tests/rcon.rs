//! RCON client against fake TCP servers (the TS suite has no RCON tests; these pin the wire behaviour of rcon.ts).
use engineer_core::rcon::{Rcon, RconOptions, encode};
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

async fn read_packet(s: &mut TcpStream) -> Option<(i32, i32, String)> {
    let mut size = [0u8; 4];
    s.read_exact(&mut size).await.ok()?;
    let size = i32::from_le_bytes(size) as usize;
    let mut rest = vec![0u8; size];
    s.read_exact(&mut rest).await.ok()?;
    let id = i32::from_le_bytes(rest[0..4].try_into().unwrap());
    let kind = i32::from_le_bytes(rest[4..8].try_into().unwrap());
    assert_eq!(&rest[size - 2..], &[0, 0], "packets end with two NULs");
    Some((
        id,
        kind,
        String::from_utf8(rest[8..size - 2].to_vec()).unwrap(),
    ))
}

/// A server that authenticates with `password` the way Factorio does (an empty type-0 packet, then type 2) and then
/// answers each command through `answer(id, body) -> bytes to write`.
async fn server(
    password: &'static str,
    mut answer: impl FnMut(i32, &str) -> Vec<Vec<u8>> + Send + 'static,
) -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    tokio::spawn(async move {
        let (mut s, _) = listener.accept().await.unwrap();
        while let Some((id, kind, body)) = read_packet(&mut s).await {
            if kind == 3 {
                if body == password {
                    s.write_all(&encode(id, 0, "")).await.unwrap();
                    s.write_all(&encode(id, 2, "")).await.unwrap();
                } else {
                    s.write_all(&encode(-1, 2, "")).await.unwrap();
                }
            } else {
                for chunk in answer(id, &body) {
                    s.write_all(&chunk).await.unwrap();
                    s.flush().await.unwrap();
                    tokio::time::sleep(Duration::from_millis(5)).await;
                }
            }
        }
    });
    port
}

fn rcon(port: u16, password: &str, timeout_ms: u64) -> Rcon {
    let mut o = RconOptions::new("127.0.0.1", port, password);
    o.timeout = Duration::from_millis(timeout_ms);
    Rcon::new(o)
}

#[test]
fn packets_are_size_id_type_body_and_two_nuls() {
    let p = encode(7, 2, "hi");
    assert_eq!(p, [12, 0, 0, 0, 7, 0, 0, 0, 2, 0, 0, 0, b'h', b'i', 0, 0]);
}

#[tokio::test]
async fn authenticates_skipping_the_empty_response_then_runs_commands_in_order() {
    let port = server("pw", |id, body| {
        vec![encode(id, 0, &format!("echo {body} #{id}"))]
    })
    .await;
    let mut r = rcon(port, "pw", 2000);
    assert!(!r.connected());
    r.connect().await.unwrap();
    assert!(r.connected());
    // The auth packet was id 1: the first command is id 2.
    assert_eq!(r.command("/aie one").await.unwrap(), "echo /aie one #2");
    assert_eq!(r.command("/aie two").await.unwrap(), "echo /aie two #3");
}

#[tokio::test]
async fn a_wrong_password_is_rejected_and_the_connection_dropped() {
    let port = server("right", |id, _| vec![encode(id, 0, "x")]).await;
    let mut r = rcon(port, "wrong", 2000);
    let e = r.connect().await.unwrap_err();
    assert!(matches!(e, engineer_core::rcon::RconError::Password), "{e}");
    assert!(!r.connected());
    assert_eq!(
        r.command("x").await.unwrap_err().to_string(),
        "RCON is not connected"
    );
}

#[tokio::test]
async fn fragmented_replies_and_two_packets_in_one_write_are_reassembled() {
    let port = server("pw", |id, body| {
        let big = encode(id, 0, &format!("{body}:{}", "é".repeat(3000)));
        // One byte at a time for the first 20 bytes, then the rest.
        let mut parts: Vec<Vec<u8>> = big[..20].iter().map(|b| vec![*b]).collect();
        parts.push(big[20..].to_vec());
        parts
    })
    .await;
    let mut r = rcon(port, "pw", 5000);
    r.connect().await.unwrap();
    let reply = r.command("abc").await.unwrap();
    assert_eq!(reply, format!("abc:{}", "é".repeat(3000)));
}

#[tokio::test]
async fn a_reply_with_another_id_is_dropped_and_the_right_one_still_counts() {
    // The server first sends a stale answer (a command that timed out earlier), then the real one in the same write.
    let port = server("pw", |id, _| {
        let mut both = encode(id + 100, 0, "stale");
        both.extend(encode(id, 0, "fresh"));
        vec![both]
    })
    .await;
    let mut r = rcon(port, "pw", 2000);
    r.connect().await.unwrap();
    assert_eq!(r.command("x").await.unwrap(), "fresh");
}

#[tokio::test]
async fn a_command_that_gets_no_answer_times_out_and_the_late_reply_is_ignored() {
    let mut calls = 0;
    let port = server("pw", move |id, _| {
        calls += 1;
        if calls == 1 {
            Vec::new()
        } else {
            // Answer the abandoned command first (id - 1), then this one.
            let mut both = encode(id - 1, 0, "late");
            both.extend(encode(id, 0, "second"));
            vec![both]
        }
    })
    .await;
    let mut r = rcon(port, "pw", 150);
    r.connect().await.unwrap();
    assert_eq!(
        r.command("one").await.unwrap_err().to_string(),
        "Factorio didn't answer in time"
    );
    assert!(r.connected());
    assert_eq!(r.command("two").await.unwrap(), "second");
}

#[tokio::test]
async fn the_server_closing_mid_command_is_an_error_and_disconnects() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    tokio::spawn(async move {
        let (mut s, _) = listener.accept().await.unwrap();
        let (id, _, _) = read_packet(&mut s).await.unwrap();
        s.write_all(&encode(id, 2, "")).await.unwrap();
        let _ = read_packet(&mut s).await;
        // dropped: closed
    });
    let mut r = rcon(port, "pw", 2000);
    r.connect().await.unwrap();
    assert_eq!(
        r.command("x").await.unwrap_err().to_string(),
        "Factorio closed the RCON connection"
    );
    assert!(!r.connected());
}

#[tokio::test]
async fn connecting_to_a_closed_port_fails() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    drop(listener);
    assert!(rcon(port, "pw", 500).connect().await.is_err());
}

#[tokio::test]
async fn close_then_reconnect_authenticates_again() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    tokio::spawn(async move {
        loop {
            let (mut s, _) = listener.accept().await.unwrap();
            while let Some((id, kind, body)) = read_packet(&mut s).await {
                if kind == 3 {
                    s.write_all(&encode(id, 2, "")).await.unwrap();
                } else {
                    s.write_all(&encode(id, 0, &body.to_uppercase()))
                        .await
                        .unwrap();
                }
            }
        }
    });
    let mut r = rcon(port, "pw", 2000);
    r.connect().await.unwrap();
    assert_eq!(r.command("abc").await.unwrap(), "ABC");
    r.close();
    assert!(!r.connected());
    r.connect().await.unwrap();
    assert_eq!(r.command("def").await.unwrap(), "DEF");
}

#[tokio::test]
async fn a_frame_the_server_announces_over_the_cap_or_under_the_minimum_closes_the_connection() {
    // Whatever listens on the port decides the size: a huge one is never buffered up to, a tiny one can't be framed.
    for announced in [i32::MAX, 17 * 1024 * 1024, 9, -5] {
        let port = server("pw", move |_, _| vec![announced.to_le_bytes().to_vec()]).await;
        let mut r = rcon(port, "pw", 2000);
        r.connect().await.unwrap();
        let err = r.command("x").await.unwrap_err();
        assert!(
            err.to_string().contains("isn't valid"),
            "{announced}: {err}"
        );
        assert!(!r.connected(), "{announced}");
    }
}

#[test]
fn the_waiting_line_names_the_address_and_the_restart_hint() {
    use engineer_core::rcon::{
        RESTART_HINT, still_on_loopback, still_on_loopback_line, waiting_line,
    };
    let line = waiting_line("10.1.2.3", 27015);
    assert!(
        line.starts_with("Waiting for Factorio at 10.1.2.3:27015"),
        "{line}"
    );
    assert!(line.contains(RESTART_HINT) && RESTART_HINT.contains("only at startup"));
    // Only when the settings name another of this PC's addresses, that one refuses and loopback accepts.
    assert!(still_on_loopback(true, false, true));
    assert!(
        !still_on_loopback(false, false, true),
        "an address of another PC"
    );
    assert!(
        !still_on_loopback(true, true, true),
        "the named address works"
    );
    assert!(!still_on_loopback(true, false, false), "nothing listens");
    let said = still_on_loopback_line("10.1.2.3", 27015);
    assert!(
        said.contains("127.0.0.1:27015")
            && said.contains("10.1.2.3:27015")
            && said.contains("restart it")
    );
}

/// Only a TCP connect is made, to the named address and to 127.0.0.1: a listener on loopback with the settings naming loopback,
/// another PC's address or nothing local never produces the line.
#[tokio::test]
async fn the_stale_listener_hint_needs_an_own_non_loopback_address_and_a_loopback_listener() {
    use engineer_core::rcon::stale_listener;
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    // Loopback itself, a name, and an address that isn't this PC's (TEST-NET-1): never.
    assert_eq!(stale_listener("127.0.0.1", port).await, None);
    assert_eq!(stale_listener("localhost", port).await, None);
    assert_eq!(stale_listener("192.0.2.1", port).await, None);
}

#[tokio::test]
async fn a_patient_command_outlasts_a_stall_that_times_out_a_plain_one() {
    // After the password, each answer takes about 400 ms (80 writes of nothing first).
    let port = server("pw", {
        let mut calls = 0;
        move |id, body| {
            calls += 1;
            let mut parts = vec![Vec::new(); if calls == 1 { 0 } else { 80 }];
            parts.push(encode(id, 0, body));
            parts
        }
    })
    .await;
    let mut r = rcon(port, "pw", 150);
    r.connect().await.unwrap();
    assert_eq!(r.command_patiently("poll").await.unwrap(), "poll");
    assert_eq!(
        r.command("tool").await.unwrap_err().to_string(),
        "Factorio didn't answer in time"
    );
}

/// (An address nothing answers: 192.0.2.0/24 is reserved for documentation.)
#[tokio::test(flavor = "current_thread")]
async fn connecting_to_an_address_that_never_answers_is_given_up_in_time() {
    let mut options = engineer_core::rcon::RconOptions::new("192.0.2.1", 27015, "x");
    options.timeout = std::time::Duration::from_millis(300);
    let mut rcon = engineer_core::rcon::Rcon::new(options);
    let started = std::time::Instant::now();
    assert!(rcon.connect().await.is_err());
    assert!(started.elapsed().as_secs() < 10, "{:?}", started.elapsed());
}

/// A write given up on midway (a game that reads nothing, a stop) leaves half a packet on the line: the next packet
/// would be read as its rest, so the connection goes.
#[tokio::test]
async fn a_half_sent_packet_closes_the_connection() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    tokio::spawn(async move {
        let (mut s, _) = listener.accept().await.unwrap();
        let (id, _, _) = read_packet(&mut s).await.unwrap();
        s.write_all(&encode(id, 2, "")).await.unwrap();
        // Reads nothing from here on.
        tokio::time::sleep(Duration::from_secs(60)).await;
    });
    let mut r = rcon(port, "pw", 300);
    r.connect().await.unwrap();
    let big = "x".repeat(32 * 1024 * 1024);
    assert!(r.command(&big).await.is_err());
    // Windows takes a first write whole, however big: that packet is all on its way and the connection stays. The next
    // one finds no room and is given up on.
    if cfg!(windows) && r.connected() {
        assert!(r.command(&big).await.is_err());
    }
    assert!(!r.connected());
}

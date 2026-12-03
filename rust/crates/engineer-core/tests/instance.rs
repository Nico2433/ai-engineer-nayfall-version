//! Port of app/test/instance.test.ts, plus the greeting the Bun app's own claim sends and checks.
use engineer_core::instance::{Claim, GREETING, claim_instance};
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};

fn free_port() -> u16 {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    l.local_addr().unwrap().port()
}

#[test]
fn a_second_copy_of_the_app_sees_the_first_one() {
    let port = free_port();
    let first = claim_instance(port);
    assert!(matches!(first, Claim::Held(_)));
    assert!(matches!(claim_instance(port), Claim::Other));
    drop(first);
    // The claim is released with the guard (the OS frees the port): a new copy can take it.
    std::thread::sleep(std::time::Duration::from_millis(100));
    assert!(matches!(claim_instance(port), Claim::Held(_)));
}

#[test]
fn a_port_held_by_some_other_program_doesnt_count_as_another_copy() {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = l.local_addr().unwrap().port();
    std::thread::spawn(move || {
        for c in l.incoming().flatten() {
            let mut c = c;
            let _ = c.write_all(b"hello\n");
        }
    });
    assert!(matches!(claim_instance(port), Claim::Foreign));
}

#[test]
fn the_greeting_is_what_the_bun_app_sends_and_expects() {
    let port = free_port();
    let _held = claim_instance(port);
    let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
    let mut text = String::new();
    s.read_to_string(&mut text).unwrap();
    assert_eq!(text, "ai-engineer\n");
    assert_eq!(GREETING, "ai-engineer");
}

#[test]
fn a_silent_listener_is_not_another_copy() {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = l.local_addr().unwrap().port();
    std::thread::spawn(move || {
        for c in l.incoming().flatten() {
            std::thread::sleep(std::time::Duration::from_secs(3));
            drop(c);
        }
    });
    let started = std::time::Instant::now();
    assert!(matches!(claim_instance(port), Claim::Foreign));
    assert!(started.elapsed() < std::time::Duration::from_secs(3));
}

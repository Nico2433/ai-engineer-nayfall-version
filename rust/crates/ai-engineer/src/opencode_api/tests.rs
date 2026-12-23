use super::*;

#[test]
fn integrations_are_sorted_with_opencodes_own_first_and_plain_key_ones_marked() {
    let body = json!({"data": [
        {"id": "zenmux", "name": "ZenMux", "methods": [{"type": "key"}], "connections": []},
        {"id": "openrouter", "name": "OpenRouter", "methods": [{"type": "key"}, {"type": "env", "names": ["X"]}], "connections": [{"id": "c1"}]},
        {"id": "opencode", "name": "OpenCode", "methods": [{"type": "key", "label": "API key"}, {"id": "device", "type": "oauth", "label": "OpenCode account"}], "connections": []},
        {"id": "needsform", "name": "Cloud X", "methods": [{"type": "key", "form": [{"key": "account"}]}], "connections": []},
        {"id": "opencode-go", "name": "OpenCode Go", "methods": [{"type": "key"}], "connections": []},
        {"id": "oauthonly", "name": "Only OAuth", "methods": [{"id": "d", "type": "oauth", "label": "x"}], "connections": []}
    ]});
    let l = parse_integrations(&body);
    let ids: Vec<&str> = l.iter().map(|i| i.id.as_str()).collect();
    assert_eq!(
        ids,
        [
            "opencode",
            "opencode-go",
            "openrouter",
            "needsform",
            "oauthonly",
            "zenmux"
        ]
    );
    let by = |id: &str| l.iter().find(|i| i.id == id).unwrap();
    assert!(by("opencode").key_ok && by("openrouter").key_ok && by("zenmux").key_ok);
    assert!(!by("needsform").key_ok && !by("oauthonly").key_ok);
    assert!(by("openrouter").connected && !by("opencode").connected);
    assert!(parse_integrations(&json!({})).is_empty());
}

#[test]
fn credential_ids_come_from_the_auth_list_which_has_no_key() {
    let out = r#"[{"id":"openrouter","name":"OpenRouter","connections":[{"type":"credential","id":"cred_1","label":"AI Engineer","method":"key"},{"type":"credential","id":"cred_2","label":"x","method":"key"}]},{"id":"anthropic","name":"Anthropic","connections":[]}]"#;
    let c = credentials_of(out);
    assert_eq!(
        c,
        vec![
            (
                "openrouter".into(),
                "OpenRouter".into(),
                vec!["cred_1".into(), "cred_2".into()]
            ),
            ("anthropic".into(), "Anthropic".into(), vec![]),
        ]
    );
    assert!(credentials_of("not json").is_empty());
}

#[test]
fn the_server_is_asked_in_basic_auth_with_its_own_password() {
    assert_eq!(basic("pw"), "Basic b3BlbmNvZGU6cHc=");
    assert_eq!(base64(b"a"), "YQ==");
    assert_eq!(base64(b"ab"), "YWI=");
    assert_eq!(base64(b"abc"), "YWJj");
}

/// A fake `opencode` for the tests: a shell script that records its arguments and runs a small HTTP server in Python
/// (which binds port 0 and announces it, as OpenCode does). `announce` replaces the announcement lines.
#[cfg(unix)]
struct Fake {
    dir: std::path::PathBuf,
    script: std::path::PathBuf,
    home: Home,
}

#[cfg(unix)]
fn fake(tag: &str, announce: Option<&str>) -> Option<Fake> {
    use std::os::unix::fs::PermissionsExt;
    if std::process::Command::new("python3")
        .arg("--version")
        .output()
        .is_err()
    {
        return None;
    }
    let dir = std::env::temp_dir().join(format!("aie-ocapi-{}-{tag}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let announce_code = match announce {
        Some(text) => format!("print({text:?}, flush=True)\nsys.exit(0)\n"),
        None => String::new(),
    };
    std::fs::write(
        dir.join("server.py"),
        format!(
            r#"
import base64, http.server, json, os, sys
out = os.getenv("FAKE_OUT")
{announce_code}
class H(http.server.BaseHTTPRequestHandler):
    def log_message(self, *a): pass
    def send(self, code, body):
        b = json.dumps(body).encode()
        self.send_response(code); self.send_header("content-type", "application/json")
        self.send_header("content-length", str(len(b))); self.end_headers(); self.wfile.write(b)
    def authed(self):
        return self.headers.get("authorization") == "Basic " + base64.b64encode(b"opencode:testpw").decode()
    def do_GET(self):
        if not self.authed(): return self.send(401, {{"message": "Authentication required"}})
        if self.path == "/api/info": return self.send(200, {{"version": "x"}})
        if self.path == "/api/integration":
            return self.send(200, {{"data": [{{"id": "openrouter", "name": "OpenRouter", "methods": [{{"type": "key"}}], "connections": []}}]}})
        if self.path == "/api/integration/die": os._exit(0)
        if self.path in ("/api/integration/openrouter", "/api/integration/echo"):
            return self.send(200, {{"data": {{"id": self.path.split("/")[-1]}}}})
        self.send(404, {{"message": "no"}})
    def do_POST(self):
        if not self.authed(): return self.send(401, {{"message": "Authentication required"}})
        n = int(self.headers.get("content-length", 0)); body = self.rfile.read(n).decode()
        open(out, "a").write("POST " + self.path + " " + body + "\n")
        if "/echo/" in self.path: return self.send(400, {{"message": "bad key: " + body}})
        self.send(200, {{}})
    def do_DELETE(self):
        if not self.authed(): return self.send(401, {{"message": "Authentication required"}})
        open(out, "a").write("DELETE " + self.path + "\n")
        if self.path.endswith("/cred_1"): open(os.getenv("FAKE_LIST"), "w").write("[]")
        self.send(200, {{}})
srv = http.server.HTTPServer(("127.0.0.1", 0), H)
print("server listening on http://127.0.0.1:%d" % srv.server_address[1], flush=True)
print("server password testpw", flush=True)
srv.serve_forever()
"#
        ),
    )
    .unwrap();
    std::fs::write(
        dir.join("list"),
        r#"[{"id":"openrouter","name":"OpenRouter","connections":[{"id":"cred_1"}]},{"id":"stuck","name":"Stuck","connections":[{"id":"cred_stuck"}]}]"#,
    )
    .unwrap();
    let script = dir.join("opencode");
    std::fs::write(
        &script,
        format!(
            "#!/bin/sh\ncase \"$1\" in auth) cat \"$FAKE_LIST\"; exit 0;; esac\necho \"$@\" > {argv}\n[ -n \"$FAKE_NOISY\" ] && head -c 400000 /dev/zero | tr '\\0' x >&2\nexec python3 {py}\n",
            argv = dir.join("argv").display(),
            py = dir.join("server.py").display()
        ),
    )
    .unwrap();
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
    let home = Home {
        env: [
            (
                "PATH".to_string(),
                std::env::var("PATH").unwrap_or_default(),
            ),
            (
                "FAKE_OUT".to_string(),
                dir.join("got").to_string_lossy().into_owned(),
            ),
            (
                "FAKE_LIST".to_string(),
                dir.join("list").to_string_lossy().into_owned(),
            ),
        ]
        .into(),
        cwd: dir.clone(),
        home: dir.clone(),
    };
    Some(Fake { dir, script, home })
}

#[cfg(unix)]
#[test]
fn a_key_is_sent_in_the_request_body_to_a_private_server_never_on_a_command_line() {
    let Some(f) = fake("body", None) else { return };
    let secret = "sk-TEST-never-on-a-command-line";
    {
        let server = Server::start(&f.script.to_string_lossy(), &f.home).expect("a server");
        let list = server.integrations().unwrap();
        assert_eq!(list.len(), 1);
        assert!(list[0].key_ok && list[0].id == "openrouter");
        assert!(server.connect_key("openrouter", "  ").is_err());
        assert!(server.connect_key("../etc", secret).is_err());
        server.connect_key("openrouter", secret).unwrap();
        server.remove_credential("cred_1").unwrap();
        assert!(server.remove_credential("../x").is_err());
    }
    let argv = std::fs::read_to_string(f.dir.join("argv")).unwrap();
    assert!(
        argv.starts_with("serve --hostname 127.0.0.1 --port 0"),
        "{argv}"
    );
    assert!(
        !argv.contains(secret),
        "the key was on the command line: {argv}"
    );
    let got = std::fs::read_to_string(f.dir.join("got")).unwrap();
    assert!(
        got.contains(&format!(
            "POST /api/integration/openrouter/connect/key {{\"key\":\"{secret}\""
        )),
        "{got}"
    );
    assert!(got.contains("DELETE /api/credential/cred_1"), "{got}");
    let _ = std::fs::remove_dir_all(&f.dir);
}

#[cfg(unix)]
#[test]
fn what_the_server_says_in_a_refusal_is_never_shown_only_a_fixed_sentence_by_status() {
    let Some(f) = fake("echo", None) else { return };
    let secret = "sk-TEST-echoed-by-the-server";
    let server = Server::start(&f.script.to_string_lossy(), &f.home).unwrap();
    // The fake answers 400 with a message that repeats the request body, key included.
    let e = server.connect_key("echo", secret).unwrap_err();
    assert!(!e.contains(secret) && !e.contains("bad key"), "{e}");
    assert_eq!(e, refusal(400));
    for (status, words) in [
        (401, "accept"),
        (403, "accept"),
        (404, "know"),
        (500, "error"),
        (418, "unexpected"),
    ] {
        assert!(refusal(status).contains(words), "{status}");
    }
    let _ = std::fs::remove_dir_all(&f.dir);
}

#[cfg(unix)]
#[test]
fn only_a_loopback_announcement_from_the_started_process_is_used_and_a_dead_server_is_never_asked_again()
 {
    // Announces an address that isn't loopback: refused, nothing is asked of it (the script exits, so the pipe closes).
    let Some(f) = fake(
        "remote",
        Some("server listening on http://192.0.2.1:9\nserver password x"),
    ) else {
        return;
    };
    let e = Server::start(&f.script.to_string_lossy(), &f.home)
        .err()
        .unwrap();
    assert!(e.contains("ended before it was ready"), "{e}");
    let _ = std::fs::remove_dir_all(&f.dir);
    // Exits before announcing anything.
    let Some(f) = fake("silent", Some("nothing useful")) else {
        return;
    };
    assert!(Server::start(&f.script.to_string_lossy(), &f.home).is_err());
    let _ = std::fs::remove_dir_all(&f.dir);
    // The server dies after it started: the next request says so at once and nothing reconnects.
    let Some(f) = fake("dies", None) else { return };
    let server = Server::start(&f.script.to_string_lossy(), &f.home).unwrap();
    let _ = server.request("GET", "/api/integration/die", None);
    let mut ended = false;
    for _ in 0..50 {
        if server.request("GET", "/api/info", None) == Err(ENDED.to_string()) {
            ended = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    assert!(ended, "a dead server is reported as ended");
    assert_eq!(
        server.connect_key("openrouter", "k"),
        Err(ENDED.to_string())
    );
    let _ = std::fs::remove_dir_all(&f.dir);
}

#[test]
fn the_announcement_is_loopback_only() {
    assert_eq!(
        announced_port("server listening on http://127.0.0.1:41375"),
        Some(41375)
    );
    assert_eq!(
        announced_port("server listening on http://127.0.0.1:41375/"),
        Some(41375)
    );
    for bad in [
        "server listening on http://0.0.0.0:80",
        "server listening on http://192.0.2.1:9",
        "server listening on http://127.0.0.1.evil.com:9",
        "server listening on https://127.0.0.1:9",
        "server password x",
    ] {
        assert_eq!(announced_port(bad), None, "{bad}");
    }
}

type Seen = std::sync::Arc<std::sync::Mutex<Vec<Vec<u8>>>>;

/// A listener that serves one canned answer and records how many connections came and what was written to them.
fn listener(answer: &'static [u8]) -> (std::net::SocketAddr, Seen, std::thread::JoinHandle<()>) {
    use std::io::{Read, Write};
    let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    l.set_nonblocking(false).unwrap();
    let addr = l.local_addr().unwrap();
    let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let seen2 = seen.clone();
    let h = std::thread::spawn(move || {
        // (Takes connections until one stays quiet: the test is over.)
        l.set_nonblocking(true).unwrap();
        let end = Instant::now() + Duration::from_secs(3);
        while Instant::now() < end {
            if let Ok((mut c, _)) = l.accept() {
                c.set_nonblocking(false).unwrap();
                let _ = c.set_read_timeout(Some(Duration::from_millis(400)));
                let mut buf = vec![0u8; 8192];
                let n = c.read(&mut buf).unwrap_or(0);
                buf.truncate(n);
                seen2.lock().unwrap().push(buf);
                let _ = c.write_all(answer);
            } else {
                std::thread::sleep(Duration::from_millis(20));
            }
        }
    });
    (addr, seen, h)
}

#[test]
fn the_request_goes_over_a_connection_opened_before_the_process_is_checked_and_a_dead_one_gets_nothing()
 {
    // The process is gone by the time it is checked: the connection exists (to whoever listens) but nothing is written
    // to it, so a replacement listener never sees the password or the key.
    let (addr, seen, h) = listener(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\n{}");
    let r = send_over(
        addr,
        || false,
        "Basic secret",
        "POST",
        "/x",
        Some("{\"key\":\"K\"}"),
    );
    assert_eq!(r, Err(ENDED.to_string()));
    h.join().unwrap();
    let seen = seen.lock().unwrap();
    assert_eq!(seen.len(), 1, "one connection, never a second");
    assert!(
        seen[0].is_empty(),
        "nothing was written: {:?}",
        String::from_utf8_lossy(&seen[0])
    );
    drop(seen);
    // Alive: the request is on that one connection, with its auth and body; the answer is parsed.
    let (addr, seen, h) = listener(b"HTTP/1.1 200 OK\r\nContent-Length: 11\r\n\r\n{\"ok\":true}");
    let r = send_over(
        addr,
        || true,
        "Basic secret",
        "POST",
        "/api/x",
        Some("{\"key\":\"K\"}"),
    )
    .unwrap();
    assert_eq!(r, (200, "{\"ok\":true}".to_string()));
    h.join().unwrap();
    let seen = seen.lock().unwrap();
    assert_eq!(seen.len(), 1);
    let text = String::from_utf8_lossy(&seen[0]).into_owned();
    assert!(text.starts_with("POST /api/x HTTP/1.1\r\n"), "{text}");
    assert!(
        text.contains("Authorization: Basic secret\r\n") && text.contains("Content-Length: 11\r\n"),
        "{text}"
    );
    assert!(text.ends_with("{\"key\":\"K\"}"), "{text}");
    // Nothing listening: an error, not a retry somewhere else.
    let dead = std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap();
    assert!(send_over(dead, || true, "x", "GET", "/", None).is_err());
}

fn whole(raw: &[u8]) -> Option<(u16, String)> {
    match parse_partial(raw, true) {
        Parsed::Done(s, b) => Some((s, b)),
        _ => None,
    }
}

#[test]
fn responses_are_read_by_length_chunks_or_to_the_end_and_a_cut_one_is_an_error() {
    assert_eq!(
        whole(b"HTTP/1.1 404 Not Found\r\nContent-Length: 3\r\n\r\nabc"),
        Some((404, "abc".to_string()))
    );
    assert_eq!(
        whole(b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n3\r\nabc\r\n2\r\nde\r\n0\r\n\r\n"),
        Some((200, "abcde".to_string()))
    );
    assert_eq!(
        whole(b"HTTP/1.0 200 OK\r\n\r\nrest"),
        Some((200, "rest".to_string()))
    );
    // Cut short: fewer bytes than promised, or a chunk that never ends.
    assert_eq!(
        whole(b"HTTP/1.1 200 OK\r\nContent-Length: 9\r\n\r\nabc"),
        None
    );
    assert_eq!(
        whole(b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n5\r\nab"),
        None
    );
    assert_eq!(whole(b"not http"), None);
}

#[test]
fn the_chunked_parser_never_panics_on_truncated_huge_or_unterminated_chunks() {
    let head = b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n";
    let with = |tail: &[u8]| [head.as_slice(), tail].concat();
    // A size that would overflow when added to the offset: refused, no panic.
    assert_eq!(
        parse_partial(&with(b"ffffffffffffffff\r\nxx"), false),
        Parsed::Bad
    );
    assert_eq!(
        parse_partial(&with(b"ffffffffffffffff\r\nxx"), true),
        Parsed::Bad
    );
    // Huge but representable: more is wanted (and at the end of the stream it is an error), never a slice past the end.
    assert_eq!(
        parse_partial(&with(b"7fffffffffffffff\r\nxx"), false),
        Parsed::Bad
    );
    // Truncated in every place: waiting, or an error at the end of the stream.
    for tail in [
        &b"3"[..],
        b"3\r",
        b"3\r\nab",
        b"3\r\nabc",
        b"3\r\nabc\r",
        b"3\r\nabc\r\n0",
        b"3\r\nabc\r\n0\r\n",
    ] {
        assert_eq!(parse_partial(&with(tail), false), Parsed::More, "{tail:?}");
        assert_eq!(parse_partial(&with(tail), true), Parsed::Bad, "{tail:?}");
    }
    // No CRLF after a chunk's data, or after the last chunk: malformed.
    assert_eq!(parse_partial(&with(b"3\r\nabcXY"), false), Parsed::Bad);
    assert_eq!(
        parse_partial(&with(b"3\r\nabc\r\n0\r\nXY"), false),
        Parsed::Bad
    );
    // Not hex.
    assert_eq!(parse_partial(&with(b"zz\r\n"), false), Parsed::Bad);
    // A good one, with a chunk extension.
    assert_eq!(
        parse_partial(&with(b"3;ext=1\r\nabc\r\n0\r\n\r\n"), false),
        Parsed::Done(200, "abc".into())
    );
    // Content-Length: not a number, and bigger than anything accepted.
    assert_eq!(
        parse_partial(b"HTTP/1.1 200 OK\r\nContent-Length: x\r\n\r\n", false),
        Parsed::Bad
    );
    assert_eq!(
        parse_partial(
            format!(
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n",
                MAX_RESPONSE + 1
            )
            .as_bytes(),
            false
        ),
        Parsed::Bad
    );
}

#[test]
fn a_response_ends_at_its_length_or_last_chunk_without_waiting_for_the_stream_to_close() {
    use std::io::Write;
    // A server that answers and then keeps the connection open: the reply comes at once, not after a timeout.
    let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = l.local_addr().unwrap();
    let t = std::thread::spawn(move || {
        let mut keepers = vec![];
        for answer in [
            &b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\n{}"[..],
            b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n2\r\n{}\r\n0\r\n\r\n",
        ] {
            let (mut c, _) = l.accept().unwrap();
            let mut buf = [0u8; 4096];
            let _ = std::io::Read::read(&mut c, &mut buf);
            c.write_all(answer).unwrap();
            // (Held open: the answer must not depend on the connection closing.)
            keepers.push(std::thread::spawn(move || {
                std::thread::sleep(Duration::from_millis(1500));
                drop(c);
            }));
        }
        for k in keepers {
            let _ = k.join();
        }
    });
    for _ in 0..2 {
        let started = Instant::now();
        assert_eq!(
            send_over(addr, || true, "x", "GET", "/", None),
            Ok((200, "{}".to_string()))
        );
        assert!(
            started.elapsed() < Duration::from_millis(1200),
            "{:?}",
            started.elapsed()
        );
    }
    t.join().unwrap();
}

#[test]
fn one_deadline_covers_a_server_that_trickles_bytes() {
    use std::io::Write;
    // The head never ends: a byte every 300 ms. A per-read timeout would never fire; the whole request has a limit.
    let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = l.local_addr().unwrap();
    let t = std::thread::spawn(move || {
        let (mut c, _) = l.accept().unwrap();
        let _ = c.write_all(b"HTTP/1.1 200 OK\r\n");
        for _ in 0..40 {
            std::thread::sleep(Duration::from_millis(300));
            if c.write_all(b"X-A: b\r\n").is_err() {
                break;
            }
        }
    });
    let started = Instant::now();
    let r = send_over_for(
        addr,
        || true,
        "x",
        "GET",
        "/",
        None,
        Duration::from_millis(900),
    );
    assert!(r.is_err());
    assert!(
        started.elapsed() < Duration::from_millis(2500),
        "{:?}",
        started.elapsed()
    );
    drop(t);
}

#[test]
fn a_body_with_no_length_over_the_limit_is_an_error_not_a_silent_cut() {
    use std::io::Write;
    let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = l.local_addr().unwrap();
    let t = std::thread::spawn(move || {
        let (mut c, _) = l.accept().unwrap();
        let mut buf = [0u8; 4096];
        let _ = std::io::Read::read(&mut c, &mut buf);
        let _ = c.write_all(b"HTTP/1.1 200 OK\r\n\r\n");
        let junk = vec![b'a'; 1024 * 1024];
        for _ in 0..(MAX_RESPONSE / (1024 * 1024) + 2) {
            if c.write_all(&junk).is_err() {
                break;
            }
        }
    });
    let r = send_over(addr, || true, "x", "GET", "/", None);
    assert_eq!(r, Err("OpenCode's answer was too big.".to_string()));
    drop(t);
}

#[test]
fn ids_of_only_dots_or_empty_are_not_ids() {
    for bad in ["", ".", "..", "...", "a/b", "a b", "../x", "a?b"] {
        assert!(!plain_id(bad, true), "{bad:?}");
    }
    for good in ["opencode-go", "a.b", "x_1", "cred_23ee9f"] {
        assert!(plain_id(good, true), "{good}");
    }
    assert!(!plain_id("a.b", false));
}

#[cfg(unix)]
#[test]
fn a_chatty_server_stderr_is_drained_so_it_never_blocks() {
    let Some(mut f) = fake("noisy", None) else {
        return;
    };
    // 400 KB on stderr before the announcement: without a drain the pipe (64 KB) fills and the server stops.
    f.home.env.insert("FAKE_NOISY".into(), "1".into());
    let server =
        Server::start(&f.script.to_string_lossy(), &f.home).expect("started despite the noise");
    assert_eq!(server.integrations().unwrap().len(), 1);
    let _ = std::fs::remove_dir_all(&f.dir);
}

#[cfg(unix)]
#[test]
fn signing_out_succeeds_only_when_the_credential_is_really_gone() {
    let Some(f) = fake("signout", None) else {
        return;
    };
    let p = f.script.to_string_lossy().into_owned();
    // A provider with no sign-in: an error, nothing started.
    assert!(
        sign_out(&p, &f.home, "nope")
            .unwrap_err()
            .contains("no sign-in")
    );
    // The server accepts the removal but the list still has it: not a success.
    let e = sign_out(&p, &f.home, "stuck").unwrap_err();
    assert!(e.contains("still lists"), "{e}");
    // Removed and gone from the list afterwards: success.
    sign_out(&p, &f.home, "openrouter").unwrap();
    assert!(std::fs::read_to_string(f.dir.join("list")).unwrap().trim() == "[]");
    // A list that isn't JSON is "couldn't read", told apart from an empty one, and nothing is removed.
    std::fs::write(f.dir.join("list"), "No authenticated integrations").unwrap();
    let before = std::fs::read_to_string(f.dir.join("got")).unwrap_or_default();
    let e = sign_out(&p, &f.home, "openrouter").unwrap_err();
    assert!(e.contains("wasn't in a form"), "{e}");
    assert_eq!(
        std::fs::read_to_string(f.dir.join("got")).unwrap_or_default(),
        before
    );
    std::fs::write(f.dir.join("list"), "[]").unwrap();
    assert!(
        sign_out(&p, &f.home, "openrouter")
            .unwrap_err()
            .contains("no sign-in")
    );
    assert!(parse_credentials("[]").is_some_and(|v| v.is_empty()));
    assert!(parse_credentials("garbage").is_none());
    let _ = std::fs::remove_dir_all(&f.dir);
}

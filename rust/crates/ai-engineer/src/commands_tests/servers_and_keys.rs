//! Keys, servers and the game connection saved one at a time.
use super::*;

#[test]
fn keys_are_checked_set_and_removed_one_at_a_time_without_touching_the_rest() {
    let fx = Fx::new("keys");
    set_up(&fx);
    assert!(
        set_key(&fx.opts(), Slot::Anthropic, Some("nope"), false)
            .unwrap_err()
            .contains("sk-ant-")
    );
    assert!(set_key(&fx.opts(), Slot::Anthropic, Some("  "), false).is_err());
    assert!(
        set_key(&fx.opts(), Slot::Anthropic, Some(KEY), false)
            .unwrap()
            .contains("saved")
    );
    let o = overview(&fx.opts(), &Detection::default()).unwrap();
    assert!(
        o.keys.contains(&(Slot::Anthropic, KeyState::Saved))
            && o.keys.contains(&(Slot::Rcon, KeyState::Saved))
    );
    assert!(
        !std::fs::read_to_string(fx.dir.join("config.json"))
            .unwrap()
            .contains(KEY)
    );
    assert!(
        o.providers
            .iter()
            .find(|p| p.id == "claude")
            .unwrap()
            .unavailable
            .is_none()
    );
    assert!(
        set_key(&fx.opts(), Slot::Anthropic, None, false)
            .unwrap()
            .contains("removed")
    );
    let o = overview(&fx.opts(), &Detection::default()).unwrap();
    assert!(
        o.keys.contains(&(Slot::Anthropic, KeyState::NotSet))
            && o.keys.contains(&(Slot::Rcon, KeyState::Saved))
    );
}

#[test]
fn local_gateway_is_detected_and_model_listing_respects_the_key_binding() {
    use std::io::{BufRead, BufReader, Read, Write};
    use std::net::TcpListener;
    use std::time::Duration;

    let fx = Fx::new("local-gateway-list");
    set_up(&fx);
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let server = std::thread::spawn(move || {
        let mut requests = Vec::new();
        for _ in 0..5 {
            let (mut stream, _) = listener.accept().unwrap();
            stream
                .set_read_timeout(Some(Duration::from_secs(3)))
                .unwrap();
            let request: Vec<_> = {
                let mut reader = BufReader::new(&stream);
                let headers: Vec<_> = reader
                    .by_ref()
                    .lines()
                    .map(Result::unwrap)
                    .take_while(|line| !line.is_empty())
                    .collect();
                if headers[0].starts_with("POST ") {
                    let mut body = [0];
                    reader.read_exact(&mut body).unwrap();
                    assert_eq!(&body, b"{");
                }
                headers
            };
            let (status, body) = match request[0].as_str() {
                "POST /v1/messages?beta=true HTTP/1.1" => ("404 Not Found", "{}"),
                "POST /v1/chat/completions HTTP/1.1" => ("400 Bad Request", "{}"),
                _ => (
                    "200 OK",
                    r#"{"data":[{"id":"local-model"},{"id":"strata-qwen"},{"id":"radiance-qwen"}]}"#,
                ),
            };
            write!(stream, "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).unwrap();
            requests.push(request);
        }
        requests
    });
    let answer = save_server(
        &fx.opts(),
        &ServerInput {
            backend: Backend::Local,
            local_api: None,
            url: url.clone(),
            model: "local-model".into(),
            context: 16384,
            think: Some(true),
            key: Some("test-saved-key".into()),
            effort: None,
        },
        false,
    )
    .unwrap();
    assert!(answer.contains("Chat Completions"));
    let before = fx.disk();
    assert_eq!(before["local"]["localApi"], "chat-completions");
    let api = LocalApi::ChatCompletions;
    let expected = ["local-model", "strata-qwen", "radiance-qwen"];
    assert_eq!(
        list_local_models(&fx.opts(), api, &url, None).unwrap(),
        expected
    );
    assert_eq!(
        list_local_models(&fx.opts(), api, &url, Some("test-new-key")).unwrap(),
        expected
    );
    assert_eq!(
        list_local_models(&fx.opts(), api, &format!("{url}/other/v1"), None).unwrap(),
        expected
    );
    let calls = server.join().unwrap();
    for probe in &calls[..2] {
        assert!(
            probe
                .iter()
                .any(|h| h.eq_ignore_ascii_case("authorization: Bearer test-saved-key"))
        );
    }
    let calls = &calls[2..];
    assert_eq!(calls[0][0], "GET /v1/models HTTP/1.1");
    assert!(
        calls[0]
            .iter()
            .any(|h| h.eq_ignore_ascii_case("authorization: Bearer test-saved-key"))
    );
    assert!(
        calls[1]
            .iter()
            .any(|h| h.eq_ignore_ascii_case("authorization: Bearer test-new-key"))
    );
    assert_eq!(calls[2][0], "GET /other/v1/models HTTP/1.1");
    assert!(
        !calls[2]
            .iter()
            .any(|h| h.to_ascii_lowercase().starts_with("authorization:"))
    );
    assert_eq!(fx.disk(), before);
}

#[test]
fn a_server_and_the_game_connection_are_saved_with_the_setups_validation() {
    let fx = Fx::new("server");
    set_up(&fx);
    let server = |url: &str, model: &str, context: i64, key: Option<&str>| ServerInput {
        backend: Backend::Local,
        local_api: Some(LocalApi::Messages),
        url: url.into(),
        model: model.into(),
        context,
        think: Some(false),
        key: key.map(String::from),
        effort: None,
    };
    assert!(
        save_server(
            &fx.opts(),
            &server("http://u:p@h:1", "m", 16384, None),
            false
        )
        .is_err()
    );
    assert!(save_server(&fx.opts(), &server("http://h:1", "", 16384, None), false).is_err());
    assert!(save_server(&fx.opts(), &server("http://h:1", "m", 100, None), false).is_err());
    assert!(
        save_server(
            &fx.opts(),
            &server("http://127.0.0.1:9", "qwen3:8b", 32768, Some("local-key")),
            false
        )
        .unwrap()
        .contains("qwen3:8b")
    );
    let o = overview(&fx.opts(), &Detection::default()).unwrap();
    assert_eq!(
        o.server
            .as_ref()
            .map(|s| (s.url.as_str(), s.model.as_str(), s.context, s.think)),
        Some(("http://127.0.0.1:9", "qwen3:8b", 32768, false))
    );
    assert!(o.keys.contains(&(Slot::Local, KeyState::Saved)));
    // The first model stays a profile to switch back to (its own address, no key of the new server).
    assert!(
        o.providers
            .iter()
            .any(|p| p.models.iter().any(|m| m.name == "local-qwen3-4b"))
    );
    assert!(
        !std::fs::read_to_string(fx.dir.join("config.json"))
            .unwrap()
            .contains("local-key")
    );
    // The game: a bad port or an unset host is refused; a new address needs its password; the same one keeps it.
    assert!(save_game(&fx.opts(), "", 27015, None, false).is_err());
    assert!(save_game(&fx.opts(), "127.0.0.1", 70000, None, false).is_err());
    assert!(
        save_game(&fx.opts(), "10.0.0.5", 27016, None, false)
            .unwrap_err()
            .contains("password")
    );
    assert!(save_game(&fx.opts(), "10.0.0.5", 27016, Some("new-pw"), false).is_ok());
    assert_eq!(
        overview(&fx.opts(), &Detection::default()).unwrap().game,
        Some(("10.0.0.5".into(), 27016))
    );
    assert!(save_game(&fx.opts(), "10.0.0.5", 27016, None, false).is_ok());
}

#[test]
fn saving_a_server_with_a_context_under_what_the_engineer_needs_says_so_in_the_start_warnings_words()
 {
    let dir = std::env::temp_dir().join(format!("aie-ctx-warn-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let opts = ConfigOptions {
        data_dir: Some(dir.clone()),
        store: Some(Arc::new(MemStore::default())),
        ..Default::default()
    };
    std::fs::write(
        dir.join("config.json"),
        r#"{"provider":"local","local":{"url":"http://127.0.0.1:9","model":"m","context":32768,"think":false},"apiKey":"","model":"sonnet","effort":"medium","rcon":{"host":"127.0.0.1","port":1,"password":"x"},"appId":"a"}"#,
    )
    .unwrap();
    let server = |context: i64| ServerInput {
        backend: Backend::Local,
        local_api: Some(LocalApi::Messages),
        url: "http://127.0.0.1:9".into(),
        model: "m".into(),
        context,
        think: Some(false),
        key: None,
        effort: None,
    };
    let small = save_server(&opts, &server(16384), false).unwrap();
    assert!(
        small.starts_with("Now using m") && small.contains("are left for the conversation"),
        "{small}"
    );
    let enough = save_server(&opts, &server(32768), false).unwrap();
    assert!(!enough.contains("are left"), "{enough}");
    let _ = std::fs::remove_dir_all(&dir);
}

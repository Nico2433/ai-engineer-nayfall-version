use super::*;

#[test]
fn ports_skip_a_pair_something_holds() {
    // Other programs hold pairs too (a second `check` among them), so only what this test holds is asserted.
    let (first, _held) = loop {
        let first = free_ports(36300).unwrap();
        if let Ok(held) = std::net::TcpListener::bind(("127.0.0.1", first)) {
            break (first, held);
        }
    };
    // Holding the RCON port of a pair moves the next start past it.
    let (second, _udp) = loop {
        let second = free_ports(first).unwrap();
        assert!(second > first && (second - first).is_multiple_of(2));
        if let Ok(udp) = std::net::UdpSocket::bind(("127.0.0.1", second - 1)) {
            break (second, udp);
        }
    };
    // The game's UDP port counts too.
    let third = free_ports(first).unwrap();
    assert!(
        third != first && third != second,
        "{first} {second} {third}"
    );
}

#[cfg(unix)]
#[test]
fn starts_at_the_same_moment_get_different_pairs() {
    let together = std::sync::Barrier::new(24);
    let pairs: Vec<PortPair> = std::thread::scope(|s| {
        let starts: Vec<_> = (0..24)
            .map(|_| {
                s.spawn(|| {
                    together.wait();
                    claim_ports(36600).unwrap()
                })
            })
            .collect();
        starts.into_iter().map(|t| t.join().unwrap()).collect()
    });
    let ports: std::collections::BTreeSet<u16> = pairs.iter().map(|p| p.port).collect();
    assert_eq!(ports.len(), 24, "{ports:?}");
    // Dropped, a pair is given back: its lock can be taken again. (One of them: the locks are real, and a game starting beside
    // this test may have taken the others by then.)
    let free = |port: &u16| {
        crate::limits::try_shared_lock(&format!("ports/{port}"))
            .unwrap()
            .is_some()
    };
    assert!(!ports.iter().any(free));
    drop(pairs);
    assert!(ports.iter().any(free));
}

#[test]
fn startup_values_are_compared_as_the_game_prints_them() {
    assert!(startup_matches(
        "fulgora",
        &StartupValue::Text("fulgora".into())
    ));
    assert!(!startup_matches(
        "nauvis",
        &StartupValue::Text("fulgora".into())
    ));
    assert!(startup_matches("2.50", &StartupValue::Number(2.5)));
    assert!(!startup_matches(
        "(no such setting)",
        &StartupValue::Number(2.5)
    ));
    assert!(startup_matches("true", &StartupValue::Bool(true)));
}

#[test]
fn dependencies_name_only_the_required_mods() {
    for (dep, want) in [
        ("flib >= 0.17.0", Some("flib")),
        ("base", Some("base")),
        ("~ cf-lib", Some("cf-lib")),
        ("? obsidiax", None),
        ("(?) hidden", None),
        ("! other", None),
        ("", None),
    ] {
        assert_eq!(required_name(dep).as_deref(), want, "{dep}");
    }
}

#[tokio::test(flavor = "current_thread")]
async fn until_returns_what_the_check_gives_and_times_out_with_its_label() {
    let mut n = 0;
    let got = poll_until(
        "three",
        5.0,
        Duration::from_millis(1),
        || Duration::ZERO,
        async || {
            n += 1;
            Ok((n == 3).then_some(n))
        },
    )
    .await;
    assert_eq!(got, Ok(3));
    let late: R<()> = poll_until(
        "never",
        0.05,
        Duration::from_millis(5),
        || Duration::ZERO,
        async || Ok(None),
    )
    .await;
    assert_eq!(late, Err("Timed out waiting for never".into()));
    let failed: R<()> = poll_until(
        "x",
        5.0,
        Duration::from_millis(5),
        || Duration::ZERO,
        async || Err("boom".to_string()),
    )
    .await;
    assert_eq!(failed, Err("boom".into()));
}

#[tokio::test(flavor = "current_thread")]
async fn time_spent_watching_is_not_waited_against() {
    // A clock that says half a second was watched after each look: a 0.3 s budget outlasts several looks.
    let looks = std::cell::Cell::new(0u32);
    let watched = || {
        looks.set(looks.get() + 1);
        Duration::from_millis(500) * (looks.get() / 2)
    };
    let mut n = 0;
    let got = poll_until(
        "late",
        0.3,
        Duration::from_millis(60),
        watched,
        async || {
            n += 1;
            Ok((n == 6).then_some(n))
        },
    )
    .await;
    assert_eq!(got, Ok(6));
}

#[test]
fn a_log_keeps_its_tail_on_a_character_boundary() {
    let s = "é".repeat(100);
    assert!(tail_of(&s, 51).chars().all(|c| c == 'é'));
    assert_eq!(tail_of("abc", 10), "abc");
}

#[test]
fn the_rcon_password_never_shows_in_the_log() {
    let log = Log::default();
    log.set_secret("s3cret-pw");
    log.push("started with --rcon-password s3cret-pw ok\n");
    log.push("and s3cret");
    log.push("-pw split over two chunks");
    let all = log.get();
    assert!(!all.contains("s3cret"), "{all}");
    assert!(all.contains("<rcon-password>") && !log.tail(60).contains("s3cret"));
}

#[test]
fn a_taken_port_is_told_from_other_failures() {
    assert!(bind_collision(
        "Error: Network error has occurred: Address already in use"
    ));
    assert!(bind_collision("Couldn't bind socket"));
    assert!(!bind_collision("Error: mod ai-engineer failed to load"));
}

#[test]
fn a_version_is_replaced_in_info_json() {
    let out = with_version(
        "{\n  \"name\": \"x\",\n  \"version\": \"0.2.44\",\n  \"a\": 1\n}",
        "0.2.40",
    )
    .unwrap();
    assert_eq!(
        out,
        "{\n  \"name\": \"x\",\n  \"version\": \"0.2.40\",\n  \"a\": 1\n}"
    );
}

#[test]
fn a_scratch_folder_is_new_private_and_under_the_repository() {
    let a = make_scratch().unwrap();
    let b = make_scratch().unwrap();
    assert_ne!(a, b);
    assert!(a.starts_with(root().join(".local").join("test-server")));
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(a.metadata().unwrap().permissions().mode() & 0o777, 0o700);
    }
    // Only a real directory is removed: a link in its place is left alone.
    std::fs::remove_dir(&b).unwrap();
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(&a, &b).unwrap();
        assert!(crate::cleanup::remove_scratch(&b).is_err());
        std::fs::remove_file(&b).unwrap();
    }
    crate::cleanup::remove_scratch(&a).unwrap();
    assert!(!a.exists());
}

#[test]
fn a_reply_that_says_the_command_didnt_run_is_an_error() {
    assert_eq!(
        lua_reply("/sc rcon.print(1)", "1\n".into()),
        Ok("1\n".into())
    );
    assert_eq!(
        lua_reply(
            "/sc t()\nrcon.print(1)",
            "half\nCannot execute command. Error: nil\n".into()
        ),
        Err("Lua error: half\nCannot execute command. Error: nil (sent: /sc t())".into())
    );
}

#[test]
fn a_script_crash_is_told_with_why() {
    let log = Log::default();
    log.push("   1.000 Error Util.cpp:81: The mod x caused a non-recoverable error.\n");
    log.push("Error while running event x::on_save()\n");
    // (In a later chunk, as the game's output arrives.)
    log.push("\nx: a function in storage\n   1.001 Info Main.cpp:1: Quitting.\nnot part of it\n");
    assert_eq!(
        log.take_faults().unwrap(),
        "the game's log has errors:\n     1.000 Error Util.cpp:81: The mod x caused a non-recoverable error.\n  Error while running event x::on_save()\n    x: a function in storage"
    );
}

#[test]
fn faults_are_counted_as_lines_arrive_and_an_expected_one_only_by_its_text() {
    let log = Log::default();
    log.set_secret("s3cret-pw");
    log.push("Info: all well\n");
    assert_eq!(log.take_faults(), None);
    log.expect_fault("on purpose");
    log.push("[ai-engineer] x raised an unexpected error: on purpose\n");
    assert_eq!(log.take_faults(), None);
    log.push("Error while running event s3cret-pw\n");
    log.push("[ai-engineer] y raised an unexpected error: real\n");
    // Far more than the tail keeps: the faults are still known.
    log.push(&"ordinary line\n".repeat(10_000));
    assert_eq!(
        log.take_faults().unwrap(),
        "the game's log has errors:\n  Error while running event <rcon-password>\n  [ai-engineer] y raised an unexpected error: real"
    );
    assert_eq!(log.take_faults(), None);
    log.push(&"non-recoverable error\n".repeat(25));
    assert!(log.take_faults().unwrap().ends_with("(5 more)"));
}

#[test]
fn a_fault_from_before_it_was_expected_still_fails_the_run() {
    let log = Log::default();
    log.push("[ai-engineer] x raised an unexpected error: earlier, nobody asked for it\n");
    log.expect_fault("x raised");
    log.push("[ai-engineer] x raised an unexpected error: on purpose\n");
    assert_eq!(
        log.take_faults().unwrap(),
        "the game's log has errors:\n  [ai-engineer] x raised an unexpected error: earlier, nobody asked for it"
    );
}

/// A phrase cut between two reads of the game's output is still seen.
#[tokio::test(flavor = "current_thread")]
async fn the_log_is_watched_in_whole_lines() {
    use tokio::io::AsyncWriteExt;
    let (mut to, from) = tokio::io::duplex(64);
    let log = Arc::new(Log::default());
    process::pump(from, log.clone());
    for part in ["Error while run", "ning event\nstack trace", "back"] {
        to.write_all(part.as_bytes()).await.unwrap();
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    drop(to);
    log.drained(Duration::from_secs(2)).await;
    let faults = log.take_faults().unwrap();
    assert!(faults.contains("Error while running event") && faults.contains("stack traceback"));
}

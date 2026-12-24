//! A run's private folders, and no secret or stray path out of them.
use super::*;

#[tokio::test(flavor = "current_thread")]
async fn a_runs_home_is_private_the_clis_home_and_xdg_variables_point_into_it_with_nothing_but_the_login_linked()
 {
    local(async {
        let dir = TempDir::new("home");
        let r = dir.join("r.json");
        let seen: Rc<RefCell<Option<Value>>> = Rc::default();
        let (s2, r2) = (seen.clone(), r.clone());
        let game = Game::with(move |_, _| {
            let mut v = report(&r2);
            let home = PathBuf::from(v["cwd"].as_str().unwrap())
                .join("..")
                .join("home");
            let mut entries: Vec<String> = std::fs::read_dir(home)
                .unwrap()
                .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
                .collect();
            entries.sort();
            v["home"] = json!(entries);
            *s2.borrow_mut() = Some(v);
            McpResult::ok("{}")
        });
        driver(dir.path(), &[("FAKE_REPORT", r.to_str().unwrap())], |_| {})
            .run(run_of(&game, &Signal::new()))
            .await
            .unwrap();
        let seen = seen.borrow().clone().unwrap();
        let env: Vec<String> = seen["env"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_str().unwrap().to_string())
            .collect();
        for k in [
            "HOME",
            "XDG_CONFIG_HOME",
            "XDG_DATA_HOME",
            "XDG_STATE_HOME",
            "XDG_CACHE_HOME",
            "FACTORIO_MCP_TOKEN",
        ] {
            assert!(env.contains(&k.to_string()), "{k}");
        }
        let mut home: Vec<String> = seen["home"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_str().unwrap().to_string())
            .collect();
        home.retain(|h| h != ".claude");
        assert_eq!(home, [".cache", ".config", ".local", ".tmp"]);
        // The owner's other variables never reached it (the test process has these).
        assert!(!env.contains(&"SSH_AUTH_SOCK".to_string()));
        let secrets: Vec<&String> = env
            .iter()
            .filter(|k| {
                regex::Regex::new(r"KEY|TOKEN|SECRET|PASSWORD")
                    .unwrap()
                    .is_match(k)
            })
            .collect();
        assert_eq!(secrets, vec!["FACTORIO_MCP_TOKEN"]);
    })
    .await;
}

#[test]
fn redact_tokens_bearer_values_and_the_owners_home_are_removed_and_the_text_is_bounded() {
    let home = engineer_core::config::home_dir()
        .unwrap()
        .to_string_lossy()
        .into_owned();
    let out = redact(
        &format!(
            "failed at {home}/.codex/auth.json Bearer abcdef123456 key {} sk-ant-abcdefghijk {}",
            "a1b2c3d4".repeat(8),
            "x".repeat(900)
        ),
        400,
    );
    assert!(!out.contains(&home));
    assert!(out.contains("~/.codex/auth.json"));
    assert!(
        !regex::Regex::new(r"abcdef123456|a1b2c3d4a1b2|sk-ant")
            .unwrap()
            .is_match(&out)
    );
    assert!(out.chars().count() <= 400);
}

#[cfg(unix)]
#[test]
fn stale_run_directories_of_dead_apps_are_removed_links_not_followed_live_apps_and_unmarked_ones_stay()
 {
    let root = TempDir::new("stale");
    let target = root.join("login.json");
    std::fs::write(&target, "LOGIN").unwrap();
    let make = |name: &str, marker: Option<String>| {
        let dir = root.join(&format!("ai-engineer-cli-{name}"));
        std::fs::create_dir_all(dir.join("home")).unwrap();
        std::os::unix::fs::symlink(&target, dir.join("home/auth.json")).unwrap();
        if let Some(m) = marker {
            std::fs::write(dir.join(".owner"), m).unwrap();
        }
        dir
    };
    let dead = make("dead", Some("999999999".into()));
    let mine = make("mine", Some(std::process::id().to_string()));
    let other = make("none", None);
    let mut live = std::process::Command::new("sleep")
        .arg("30")
        .spawn()
        .unwrap();
    let alive_dir = make("alive", Some(live.id().to_string()));
    assert_eq!(remove_stale(root.path()), 1);
    assert!(!dead.exists());
    assert!(mine.exists() && other.exists() && alive_dir.exists());
    assert_eq!(std::fs::read_to_string(&target).unwrap(), "LOGIN");
    let _ = live.kill();
    let _ = live.wait();
}

#[tokio::test(flavor = "current_thread")]
async fn a_failure_text_never_holds_the_runs_secret_values_even_cut_at_the_limit() {
    local(async {
        let dir = TempDir::new("leak");
        let secret = "pass-phrase-12";
        let e = driver(
            dir.path(),
            &[("FAKE_MODE", "leak"), ("AIE_TEST_SECRET", secret)],
            |_| {},
        )
        .run(run_of(&Game::new(), &Signal::new()))
        .await
        .unwrap_err();
        assert!(!e.message.contains(secret), "{e}");
        assert!(!e.message.contains("pass-ph"), "a piece of the secret: {e}");
        assert!(e.message.contains("failed"), "{e}");
        // The helper itself: longest value first, a short one too, an empty one never.
        assert_eq!(
            scrub(
                "a super-secret-key and a",
                &["super-secret-key".into(), "a".into(), String::new()]
            ),
            "… … …nd …"
        );
    })
    .await;
}

#[cfg(unix)]
#[test]
fn which_gives_an_absolute_path_even_for_a_relative_path_entry() {
    use std::os::unix::fs::PermissionsExt;
    // (The tests run in the package folder: a relative entry is relative to it.)
    let rel = format!("tests/.which-{}", std::process::id());
    std::fs::create_dir_all(&rel).unwrap();
    std::fs::write(format!("{rel}/prog-x"), "#!/bin/sh\n").unwrap();
    std::fs::set_permissions(
        format!("{rel}/prog-x"),
        std::fs::Permissions::from_mode(0o755),
    )
    .unwrap();
    let found = which("prog-x", &rel);
    let _ = std::fs::remove_dir_all(&rel);
    let found = found.expect("found");
    assert!(found.is_absolute(), "{}", found.display());
    assert!(found.ends_with(format!("{rel}/prog-x")));
}

#[cfg(unix)]
#[test]
fn a_path_entry_others_can_write_to_is_not_searched() {
    use std::os::unix::fs::PermissionsExt;
    let base = std::env::temp_dir().join(format!("aie-path-{}", std::process::id()));
    let mk = |name: &str, mode: u32| {
        let d = base.join(name);
        std::fs::create_dir_all(&d).unwrap();
        let f = d.join("prog-y");
        std::fs::write(&f, "#!/bin/sh\n").unwrap();
        std::fs::set_permissions(&f, std::fs::Permissions::from_mode(0o755)).unwrap();
        std::fs::set_permissions(&d, std::fs::Permissions::from_mode(mode)).unwrap();
        d
    };
    let (open, closed, sticky) = (mk("open", 0o777), mk("closed", 0o755), mk("sticky", 0o1777));
    let p = |d: &Path| d.to_string_lossy().into_owned();
    assert_eq!(
        which("prog-y", &p(&open)),
        None,
        "world-writable entry skipped"
    );
    assert!(which("prog-y", &p(&closed)).is_some());
    assert_eq!(
        which("prog-y", &p(&sticky)),
        None,
        "sticky o+w is refused too"
    );
    let (found, skipped) = which_report("prog-y", &p(&open));
    assert!((found.is_none()) && skipped == [open.clone()]);
    let group = mk("group", 0o775);
    assert!(
        which("prog-y", &p(&group)).is_some(),
        "group-writable (umask 002) is fine"
    );
    // The unsafe entry doesn't hide a later safe one.
    let both = format!("{}:{}", p(&open), p(&closed));
    assert_eq!(which("prog-y", &both).unwrap(), closed.join("prog-y"));
    let _ = std::fs::remove_dir_all(&base);
}

#[tokio::test(flavor = "current_thread")]
async fn a_short_secret_is_removed_too_and_a_cut_of_the_tail_never_leaves_a_piece_of_one() {
    local(async {
        let dir = TempDir::new("leak2");
        // Three characters: shorter than any minimum a filter could have had.
        assert_eq!(scrub("pw=abc and abc", &["abc".into()]), "pw=… and …");
        // A secret at the front of a long stderr, whose start the tail's limit would cut off.
        let secret = "pass-phrase-12";
        let e = driver(
            dir.path(),
            &[("FAKE_MODE", "leak-front"), ("AIE_TEST_SECRET", secret)],
            |_| {},
        )
        .run(run_of(&Game::new(), &Signal::new()))
        .await
        .unwrap_err();
        for piece in ["pass-phrase-12", "phrase-12", "se-12", "e-12", "-12"] {
            assert!(!e.message.contains(piece), "{piece} leaked: {e}");
        }
        assert!(e.message.contains("failed"), "{e}");
    })
    .await;
}

#[cfg(unix)]
#[tokio::test(flavor = "current_thread")]
async fn opencode_does_not_run_when_its_login_folder_cant_be_made_private() {
    use std::os::unix::fs::PermissionsExt;
    local(async {
        if unsafe { libc::geteuid() } == 0 {
            return;
        }
        let root = TempDir::new("oc-root");
        let report = root.join("ran");
        // The folder above the login can't take a new folder: `login/opencode` can't be made, so nothing may start.
        std::fs::create_dir_all(root.join("conv")).unwrap();
        std::fs::create_dir_all(root.join("login")).unwrap();
        std::fs::set_permissions(root.join("login"), std::fs::Permissions::from_mode(0o500))
            .unwrap();
        let d = CliDriver::new(
            CliKind::OpenCode,
            CliOptions {
                command: Some(FAKE.into()),
                model: Some("opencode/x".into()),
                root: Some(root.path().into()),
                extra_env: [(
                    "FAKE_REPORT".to_string(),
                    report.to_string_lossy().into_owned(),
                )]
                .into(),
                ..Default::default()
            },
        );
        let e = d
            .run(run_of(&Game::new(), &Signal::new()))
            .await
            .unwrap_err();
        std::fs::set_permissions(root.join("login"), std::fs::Permissions::from_mode(0o700))
            .unwrap();
        assert!(e.message.contains("login folder"), "{e}");
        assert!(!report.exists(), "OpenCode was started anyway");
    })
    .await;
}

//! Behaviour and app settings, start with the OS, updates (read-only), the log file and stopping a running copy.
mod common;
use common::*;
use engineer_core::applog;
use engineer_core::config::*;
use engineer_core::credentials::Env;
use engineer_core::instance::{Claim, claim_instance_with, request_stop, running};
use engineer_core::settings::*;
use engineer_core::updates::*;
use serde_json::{Value, json};

fn config() -> Config {
    serde_json::from_value(json!({
        "provider": "local",
        "local": {"url": "http://127.0.0.1:9999", "model": "qwen3:4b", "context": 32768, "think": true},
        "openai": {"url": "https://api.openai.com/v1", "model": "gpt-5-mini", "context": 128000, "think": false},
        "apiKey": "", "model": "sonnet", "effort": "medium", "humor": 2,
        "rcon": {"host": "127.0.0.1", "port": 27015, "password": "x"}, "appId": "a",
        "cliProfiles": [{"name": "codex", "backend": "codex"}],
    }))
    .unwrap()
}

fn keyed() -> Env {
    Env::default().with("AI_ENGINEER_ANTHROPIC_API_KEY", "k")
}

#[test]
fn humor_and_effort_take_only_their_values() {
    let mut c = config();
    set_humor(&mut c, 0).unwrap();
    assert_eq!(c.manner.humor, Some(0));
    assert!(set_humor(&mut c, 4).is_err() && set_humor(&mut c, -1).is_err());
    // `effort` is the model in use's: a local server's only toggles reasoning.
    let env = keyed();
    assert!(set_effort(&mut c, &env, "high").is_err());
    c.active_profile = Some("codex".into());
    set_effort(&mut c, &env, "high").unwrap();
    assert!(set_effort(&mut c, &env, "extreme").is_err());
    let level = |c: &Config| {
        c.cli_profiles.as_ref().unwrap()[0]
            .level()
            .map(String::from)
    };
    assert_eq!(level(&c).as_deref(), Some("high"));
    set_effort(&mut c, &env, "default").unwrap();
    assert_eq!(level(&c), None);
    // (The general one, 0.2.79's, is left as it was.)
    assert_eq!(c.manner.effort, "medium");
}

#[test]
fn cheats_and_think_go_where_each_kind_of_model_keeps_them() {
    let env = keyed();
    let mut c = config();
    // A Claude model: the per-model maps; it has no think switch.
    set_profile_flag(&mut c, &env, "claude-opus", Flag::Cheats(true)).unwrap();
    assert!(c.profile_cheats.as_ref().unwrap()["claude-opus"]);
    assert!(set_profile_flag(&mut c, &env, "claude-opus", Flag::Think(true)).is_err());
    set_profile_flag(&mut c, &env, "claude-opus", Flag::Effort("low".into())).unwrap();
    assert_eq!(c.profile_effort.as_ref().unwrap()["claude-opus"], "low");
    // A coding CLI: its profile.
    set_profile_flag(&mut c, &env, "codex", Flag::Cheats(true)).unwrap();
    set_profile_flag(&mut c, &env, "codex", Flag::Effort("low".into())).unwrap();
    let p = &c.cli_profiles.as_ref().unwrap()[0];
    assert_eq!((p.cheats, p.effort.as_deref()), (Some(true), Some("low")));
    assert!(set_profile_flag(&mut c, &env, "codex", Flag::Think(false)).is_err());
    // The local model in use: the stored profile and the block in use change together.
    set_profile_flag(&mut c, &env, "local-qwen3-4b", Flag::Think(false)).unwrap();
    set_profile_flag(&mut c, &env, "local-qwen3-4b", Flag::Cheats(true)).unwrap();
    assert_eq!(
        (
            c.local.as_ref().unwrap().think,
            c.local.as_ref().unwrap().cheats
        ),
        (Some(false), Some(true))
    );
    let stored = c
        .profiles
        .as_ref()
        .unwrap()
        .iter()
        .find(|p| p.name == "local-qwen3-4b")
        .unwrap();
    assert_eq!((stored.think, stored.cheats), (false, Some(true)));
    // Local servers only toggle reasoning; an OpenAI-compatible one takes an effort.
    assert!(set_profile_flag(&mut c, &env, "local-qwen3-4b", Flag::Effort("low".into())).is_err());
    set_profile_flag(
        &mut c,
        &env,
        "openai-gpt-5-mini",
        Flag::Effort("high".into()),
    )
    .unwrap();
    assert_eq!(c.openai.as_ref().unwrap().effort.as_deref(), Some("high"));
    assert!(
        set_profile_flag(&mut c, &env, "nope", Flag::Cheats(true))
            .unwrap_err()
            .contains("no model called")
    );
    assert!(set_profile_flag(&mut c, &env, "codex", Flag::Effort("max".into())).is_err());
    let shown = behaviour_lines(&c, &env).join("\n");
    assert!(
        shown.contains("claude-opus: cheats on")
            && shown.contains("local-qwen3-4b: cheats on, think off"),
        "{shown}"
    );
}

#[test]
fn a_saved_change_comes_back_after_a_reload_without_secrets() {
    let fx = Fx::filled();
    fx.write(&migrated());
    let opts = fx.opts();
    let mut c = load_config(&ConfigOptions {
        read_only: true,
        slots: Some(vec![]),
        lenient: true,
        ..opts.clone()
    })
    .unwrap()
    .unwrap();
    set_humor(&mut c, 3).unwrap();
    set_profile_flag(&mut c, &opts.env(), "local-qwen", Flag::Cheats(true)).unwrap();
    let previous = Some(c.clone());
    save_config(
        &mut c,
        &SaveOptions {
            config: opts.clone(),
            previous,
            ..Default::default()
        },
    )
    .unwrap();
    let disk = fx.disk_json();
    assert_eq!(disk["humor"], 3);
    expect_secret_free(&fx.on_disk(), &[]);
    let again = load_config(&opts).unwrap().unwrap();
    assert_eq!(again.manner.humor, Some(3));
}

#[test]
fn the_apps_own_settings_default_and_round_trip() {
    let fx = Fx::new();
    let o = fx.opts();
    assert_eq!(
        load_app_settings(&o),
        AppSettings {
            updates: UpdatePolicy::Notify,
            ..Default::default()
        }
    );
    save_app_settings(
        &o,
        &AppSettings {
            updates: UpdatePolicy::Off,
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(
        load_app_settings(&o),
        AppSettings {
            updates: UpdatePolicy::Off,
            ..Default::default()
        }
    );
    // A damaged file is the defaults, not a crash.
    std::fs::write(app_settings_path(&o).unwrap(), "{nope").unwrap();
    assert_eq!(load_app_settings(&o).updates, UpdatePolicy::Notify);
    assert_eq!(UpdatePolicy::parse("Auto"), Some(UpdatePolicy::Auto));
    assert_eq!(UpdatePolicy::parse("sometimes"), None);
}

// Linux-only by design: the XDG autostart entry (Windows uses the registry Run key).
#[cfg(unix)]
#[test]
fn start_with_the_os_is_our_own_xdg_entry_never_next_to_a_systemd_service() {
    let home = TempDir::new("xdg");
    let exe = std::path::Path::new("/opt/ai engineer/ai-engineer");
    assert_eq!(linux_autostart_state(home.path()), Autostart::Disabled);
    assert_eq!(
        linux_autostart_set(home.path(), exe, true).unwrap(),
        Autostart::Enabled
    );
    let file = home.join("autostart/ai-engineer.desktop");
    let text = std::fs::read_to_string(&file).unwrap();
    assert!(
        text.contains("Exec=\"/opt/ai engineer/ai-engineer\"") && text.contains("Type=Application"),
        "{text}"
    );
    assert!(text.contains("Icon=ai-engineer\n"), "{text}");
    assert_eq!(linux_autostart_state(home.path()), Autostart::Enabled);
    assert_eq!(
        linux_autostart_set(home.path(), exe, false).unwrap(),
        Autostart::Disabled
    );
    assert!(!file.exists());
    // Off again when it is already off is fine.
    assert_eq!(
        linux_autostart_set(home.path(), exe, false).unwrap(),
        Autostart::Disabled
    );
    // A systemd user service already starts the app: no second start.
    let service = systemd_service_path(home.path());
    std::fs::create_dir_all(service.parent().unwrap()).unwrap();
    std::fs::write(&service, "[Service]\n").unwrap();
    let e = linux_autostart_set(home.path(), exe, true).unwrap_err();
    assert!(e.contains("systemd") && !file.exists(), "{e}");
    // A relative program path can't be started at login.
    std::fs::remove_file(&service).unwrap();
    assert!(linux_autostart_set(home.path(), std::path::Path::new("ai-engineer"), true).is_err());
    // XDG_CONFIG_HOME wins over ~/.config when it's absolute.
    assert_eq!(
        xdg_config_home(home.path(), Some("/x/cfg")),
        std::path::PathBuf::from("/x/cfg")
    );
    assert_eq!(
        xdg_config_home(home.path(), Some("rel")),
        home.path().join(".config")
    );
    assert_eq!(
        xdg_config_home(home.path(), None),
        home.path().join(".config")
    );
}

#[test]
fn update_versions_compare_and_drafts_and_prereleases_are_never_offered() {
    assert_eq!(parse_version("v1.2.3"), Some([1, 2, 3]));
    assert_eq!(parse_version("0.2.19-beta.1"), Some([0, 2, 19]));
    assert_eq!(parse_version("1.2"), None);
    assert_eq!(parse_version("nightly"), None);
    let rel = |tag: &str, extra: Value| {
        let mut v = json!({"tag_name": tag, "html_url": "https://github.com/Nico2433/ai-engineer-nayfall-version/releases/tag/x"});
        for (k, x) in extra.as_object().unwrap() {
            v[k] = x.clone();
        }
        v
    };
    assert!(check(&rel("v0.3.0", json!({})), "0.2.19").unwrap().newer);
    assert!(!check(&rel("v0.2.19", json!({})), "0.2.19").unwrap().newer);
    assert!(!check(&rel("v0.2.0", json!({})), "0.2.19").unwrap().newer);
    assert!(
        !check(&rel("v9.0.0", json!({"prerelease": true})), "0.2.19")
            .unwrap()
            .newer
    );
    assert!(
        !check(&rel("v9.0.0", json!({"draft": true})), "0.2.19")
            .unwrap()
            .newer
    );
    assert!(check(&rel("whatever", json!({})), "0.2.19").is_err());
    assert!(check(&json!({}), "0.2.19").is_err());
    // A link that isn't GitHub's is dropped.
    assert_eq!(
        check(
            &rel("v1.0.0", json!({"html_url": "http://evil.example/x"})),
            "0.2.19"
        )
        .unwrap()
        .url,
        ""
    );
    assert!(
        valid_repo(UPDATE_REPO)
            && !valid_repo("a/b/c")
            && !valid_repo("../x")
            && !valid_repo("a b/c")
    );
    assert_eq!(
        releases_url("o/r"),
        "https://api.github.com/repos/o/r/releases/latest"
    );
}

#[test]
fn the_log_file_rotates_tails_and_tells_the_latest_runs_activity() {
    let fx = Fx::new();
    let o = fx.opts();
    assert!(applog::tail(&o, 5).is_empty() && applog::activity(&o, 5).is_empty());
    applog::append(&o, "old run line");
    applog::session_start(&o);
    applog::append(&o, "a line\nwith a break");
    applog::append(&o, "second");
    assert_eq!(applog::tail(&o, 2), ["a line with a break", "second"]);
    assert_eq!(applog::activity(&o, 10), ["a line with a break", "second"]);
    assert_eq!(applog::activity(&o, 1), ["second"]);
    #[cfg(unix)]
    assert_eq!(mode(&applog::log_path(&o).unwrap()), 0o600);
    // Rotation: past the limit the file moves to .1 and a new one starts; the tail reads across both.
    let big = "x".repeat(1000);
    for _ in 0..(applog::MAX_BYTES / 1000 + 5) {
        applog::append(&o, &big);
    }
    applog::append(&o, "after rotation");
    assert!(
        applog::log_dir(&o)
            .unwrap()
            .join("ai-engineer.log.1")
            .exists()
    );
    assert_eq!(applog::tail(&o, 1), ["after rotation"]);
    assert!(
        std::fs::metadata(applog::log_path(&o).unwrap())
            .unwrap()
            .len()
            < applog::MAX_BYTES + 2000
    );
}

#[test]
fn a_second_copy_stops_the_running_one_only_with_its_token() {
    let fx = Fx::new();
    let o = fx.opts();
    let Claim::Held(guard) = claim_app(&o, 0) else {
        panic!("no claim")
    };
    let port = guard.port();
    let token = read_stop_token(&o).unwrap();
    #[cfg(unix)]
    assert_eq!(mode(&stop_token_path(&o).unwrap()), 0o600);
    // A second start finds it running, and the running copy can still be asked afterwards.
    assert!(matches!(claim_app(&o, port), Claim::Other));
    let (tell, told) = std::sync::mpsc::channel();
    guard.on_stop(move || tell.send(()).unwrap());
    assert!(running(port));
    assert!(request_stop(port, "wrong-token").is_err());
    assert!(!guard.stop_requested());
    let read = read_stop_token(&o).unwrap();
    assert_eq!(request_stop(port, &read), Ok(true));
    assert!(guard.stop_requested());
    let wait = std::time::Duration::from_secs(10);
    assert_eq!(told.recv_timeout(wait), Ok(()), "what ends the app runs");
    // A plain greeting (the other copy's start-up check) doesn't stop anything.
    let Claim::Held(second) = claim_instance_with(0, Some("t".into())) else {
        panic!("no claim")
    };
    assert!(running(second.port()) && !second.stop_requested());
    drop(guard);
    assert_eq!(request_stop(port, &token), Ok(false));
}

#[test]
fn an_app_settings_file_that_cant_be_read_is_kept_aside_and_said_and_a_newer_ones_fields_stay() {
    let dir = TempDir::new("app-settings-bad");
    let said = std::sync::Arc::new(std::sync::Mutex::new(vec![]));
    let sink = said.clone();
    let o = ConfigOptions {
        data_dir: Some(dir.path().into()),
        warn: Some(std::sync::Arc::new(move |l: &str| {
            sink.lock().unwrap().push(l.to_string())
        })),
        ..Default::default()
    };
    let file = app_settings_path(&o).unwrap();
    std::fs::write(
        &file,
        r#"{"updates":"off","startWithOs":true,"theme":"dark"}"#,
    )
    .unwrap();
    let mut app = load_app_settings(&o);
    app.updates = UpdatePolicy::Auto;
    save_app_settings(&o, &app).unwrap();
    let text = std::fs::read_to_string(&file).unwrap();
    assert!(text.contains("theme") && text.contains("auto"), "{text}");
    assert!(said.lock().unwrap().is_empty());
    std::fs::write(&file, "{ torn").unwrap();
    assert_eq!(load_app_settings(&o), AppSettings::default());
    save_app_settings(&o, &app).unwrap();
    let said = said.lock().unwrap();
    assert_eq!(said.len(), 1, "{said:?}");
    let kept = std::fs::read_dir(dir.path())
        .unwrap()
        .map(|e| e.unwrap().path())
        .find(|p| said[0].contains(&p.display().to_string()) && *p != file)
        .expect("the line names the file it was kept as");
    assert_eq!(std::fs::read_to_string(kept).unwrap(), "{ torn");
}

#[cfg(target_os = "linux")]
#[test]
fn the_login_entry_is_renewed_when_it_names_an_older_release_or_a_file_that_is_gone() {
    use engineer_core::settings::renew_autostart;
    let home = TempDir::new("renew");
    let file = |v: &str| {
        let p = home.path().join(format!("AI-Engineer-{v}-x86_64.AppImage"));
        std::fs::write(&p, v).unwrap();
        p
    };
    let (old, new) = (file("0.2.1"), file("0.3.0"));
    let entry = home.path().join("autostart/ai-engineer.desktop");
    let names = |p: &std::path::Path| {
        std::fs::read_to_string(&entry)
            .unwrap()
            .contains(&format!("Exec=\"{}\"", p.display()))
    };
    // Off stays off.
    assert!(!renew_autostart(home.path(), &new));
    assert!(!entry.exists());
    linux_autostart_set(home.path(), &old, true).unwrap();
    assert!(renew_autostart(home.path(), &new));
    assert!(names(&new));
    // An older copy run by hand doesn't take it back.
    assert!(!renew_autostart(home.path(), &old));
    assert!(names(&new));
    // The file it names is gone.
    std::fs::remove_file(&new).unwrap();
    assert!(renew_autostart(home.path(), &old));
    assert!(names(&old));
}

/// `%` begins a field code in a desktop entry's Exec: a path's own is doubled, and read back as one.
/// (A Linux entry: a Windows path is written with its backslashes escaped, and nothing there reads one.)
#[cfg(unix)]
#[test]
fn a_percent_sign_in_the_apps_path_stays_one() {
    let home = TempDir::new("percent");
    let folder = home.path().join("50%funny My%20Games a=b");
    std::fs::create_dir_all(&folder).unwrap();
    let app = folder.join("app");
    std::fs::write(&app, "x").unwrap();
    let entry = engineer_core::integration::desktop_file(&app);
    let quoted = app.display().to_string().replace('%', "%%");
    let line = format!("Exec=nice -n 0 \"{quoted}\"\n");
    assert!(entry.contains(&line), "{entry}");
    // Without one the entry is what it always was.
    let plain = home.path().join("plain folder/app");
    let entry = engineer_core::integration::desktop_file(&plain);
    assert!(
        entry.contains(&format!("Exec=\"{}\"\n", plain.display())),
        "{entry}"
    );
    linux_autostart_set(home.path(), &app, true).unwrap();
    // Read back as the same program, so nothing is rewritten; so is an entry an earlier build wrote with `env`.
    assert!(!renew_autostart(home.path(), &app));
    let file = home.path().join("autostart/ai-engineer.desktop");
    let written = std::fs::read_to_string(&file).unwrap();
    std::fs::write(&file, written.replace("Exec=nice -n 0 ", "Exec=env ")).unwrap();
    assert!(!renew_autostart(home.path(), &app));
}

/// What an AppImage sets is inherited by whatever it starts (a terminal, an editor): it isn't this app.
#[cfg(target_os = "linux")]
#[test]
fn another_programs_appimage_is_not_put_in_the_launcher_or_the_login_start() {
    let name = "another_programs_appimage_is_not_put_in_the_launcher_or_the_login_start";
    if std::env::var_os("AIE_STRAY_CHILD").is_none() {
        let mut child = std::process::Command::new(std::env::current_exe().unwrap());
        child.args(["--exact", name, "--nocapture"]);
        child
            .env("AIE_STRAY_CHILD", "1")
            .env("APPIMAGE", "/opt/Other-Editor.AppImage")
            .env("APPDIR", "/tmp/.mount_Other");
        assert!(child.status().unwrap().success());
        return;
    }
    let dir = TempDir::new("stray");
    let options = ConfigOptions {
        os_home: Some(dir.path().into()),
        data_dir: Some(dir.path().join("data")),
        ..Default::default()
    };
    let program = engineer_core::integration::desktop_program();
    assert!(
        !format!("{program:?}").contains("Other-Editor"),
        "{program:?}"
    );
    set_start_with_os(&options, true).unwrap();
    let file = dir.path().join(".config/autostart/ai-engineer.desktop");
    let entry = std::fs::read_to_string(file).unwrap();
    assert!(!entry.contains("Other-Editor"), "{entry}");
}

// (`/tmp/...` is no full path to Windows, which has no AppImage.)
#[cfg(unix)]
#[test]
fn an_appimage_is_ours_only_when_we_run_from_inside_it() {
    use engineer_core::updater_appimage::own_appimage;
    let p = std::path::Path::new;
    let image = p("/home/u/AI-Engineer.AppImage");
    let mounted = p("/tmp/.mount_x/usr/bin/ai-engineer-desktop");
    let installed = p("/usr/bin/ai-engineer-desktop");
    assert_eq!(
        own_appimage(image, p("/tmp/.mount_x"), mounted),
        Some(image.into())
    );
    assert_eq!(own_appimage(image, p("/tmp/.mount_x"), installed), None);
}

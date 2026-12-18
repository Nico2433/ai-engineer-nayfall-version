//! Port of app/test/credentials.test.ts. The store-helper child-process test has no Rust counterpart: the store runs
//! in-process on a thread with a timeout (no Bun child, no environment to filter).
mod common;
use common::*;
use engineer_core::credentials::*;
use engineer_core::store::MemStore;
use std::sync::Arc;
use std::time::{Duration, Instant};

const KEY: &str = concat!("sk", "-ant-secret-value-0123456789");

fn setup(env: &[(&str, &str)], timeout: Option<Duration>) -> (TempDir, Arc<MemStore>, Credentials) {
    let dir = TempDir::new("creds");
    let store = Arc::new(MemStore::default());
    let env = env.iter().fold(Env::default(), |e, (k, v)| e.with(k, v));
    let creds = Credentials::new(CredentialsOptions {
        store: store.clone(),
        dir: dir.0.clone(),
        env,
        timeout,
        write: WriteOptions::default(),
    });
    (dir, store, creds)
}

#[test]
fn names_are_per_install_backend_endpoint_and_generation() {
    assert_eq!(
        credential_name("app", Slot::Local, "http://a:1", None),
        "app/local/http://a:1"
    );
    assert_eq!(
        credential_name("app", Slot::Local, "http://a:1", Some("g1")),
        "app/local/http://a:1#g1"
    );
    assert_ne!(new_generation(), new_generation());
    let g = new_generation();
    let parts: Vec<usize> = g.split('-').map(str::len).collect();
    assert_eq!(parts, vec![8, 4, 4, 4, 12]);
    assert!(
        g.chars()
            .all(|c| c == '-' || c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
    );
}

#[test]
fn a_stored_credential_reads_back_a_missing_one_is_none_not_an_error() {
    let (_d, store, creds) = setup(&[], None);
    assert_eq!(creds.put("n", KEY), PutResult::Stored { existed: false });
    assert_eq!(store.value("n").as_deref(), Some(KEY));
    // The same value again is fine (an earlier attempt may have half-landed); another value under the name isn't.
    assert_eq!(creds.put("n", KEY), PutResult::Stored { existed: true });
    assert_eq!(creds.put("n", "other"), PutResult::Conflict);
    let r = creds.resolve("n", Slot::Anthropic, true);
    assert_eq!(
        (r.value.as_deref(), r.from, r.file_error),
        (Some(KEY), Some(From::Store), None)
    );
    assert_eq!(
        creds.resolve("missing", Slot::Openai, true),
        Resolved::default()
    );
}

#[test]
fn order_os_store_then_the_environment_when_allowed_then_credentials_json() {
    let (_d, store, creds) = setup(&[("AI_ENGINEER_OPENAI_API_KEY", "from-env")], None);
    creds.put_file("n", "from-file").unwrap();
    assert_eq!(
        creds.resolve("n", Slot::Openai, true).value.as_deref(),
        Some("from-env")
    );
    let r = creds.resolve("n", Slot::Openai, false);
    assert_eq!(
        (r.value.as_deref(), r.from, r.store_error),
        (Some("from-file"), Some(From::File), None)
    );
    store.put("n", "from-file");
    assert_eq!(
        creds.resolve("n", Slot::Openai, true).from,
        Some(From::Store)
    );
}

#[test]
fn a_store_that_disagrees_with_credentials_json_is_a_conflict_not_the_stores_value() {
    let (_d, store, creds) = setup(&[], None);
    creds.put_file("n", "in-file").unwrap();
    store.put("n", "in-store");
    assert_eq!(
        creds.resolve("n", Slot::Local, true),
        Resolved {
            conflict: true,
            ..Default::default()
        }
    );
}

#[test]
fn credentials_json_a_different_value_is_a_conflict_and_only_a_missing_file_is_empty() {
    let (_d, _s, creds) = setup(&[], None);
    assert_eq!(creds.put_file("n", "one").unwrap(), FilePut::Stored);
    assert_eq!(creds.put_file("n", "one").unwrap(), FilePut::Existed);
    assert_eq!(creds.put_file("n", "two").unwrap(), FilePut::Conflict);
    assert_eq!(
        creds.read_file().unwrap().get("n").map(String::as_str),
        Some("one")
    );
    #[cfg(unix)]
    assert_eq!(mode(&creds.file), 0o600);
    std::fs::write(&creds.file, "{not json").unwrap();
    assert!(creds.read_file().unwrap_err().contains("isn't valid JSON"));
    assert!(
        creds
            .put_file("m", "x")
            .unwrap_err()
            .contains("isn't valid JSON")
    );
    assert_eq!(std::fs::read_to_string(&creds.file).unwrap(), "{not json");
    std::fs::write(&creds.file, r#"{"n":5}"#).unwrap();
    assert!(
        creds
            .resolve("n", Slot::Local, false)
            .file_error
            .unwrap()
            .contains("isn't a list")
    );
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::write(&creds.file, "{}").unwrap();
        std::fs::set_permissions(&creds.file, std::fs::Permissions::from_mode(0o0)).unwrap();
        // Root reads anything: only check when the mode really blocks us.
        if std::fs::read(&creds.file).is_err() {
            assert!(creds.read_file().unwrap_err().contains("can't be read"));
        }
        std::fs::set_permissions(&creds.file, std::fs::Permissions::from_mode(0o600)).unwrap();
    }
    std::fs::remove_file(&creds.file).unwrap();
    assert!(creds.read_file().unwrap().is_empty());
}

#[test]
fn a_throwing_store_is_reported_and_falls_through_to_env_and_file() {
    let (_d, store, creds) = setup(&[("AI_ENGINEER_RCON_PASSWORD", "env-pass")], None);
    *store.fail.lock().unwrap() = Some("Secret Service is locked".into());
    let r = creds.resolve("n", Slot::Rcon, true);
    assert_eq!(
        (r.value.as_deref(), r.from, r.store_error.as_deref()),
        (
            Some("env-pass"),
            Some(From::Env),
            Some("Secret Service is locked")
        )
    );
    assert_eq!(
        creds.put("n", KEY),
        PutResult::Unavailable("Secret Service is locked".into())
    );
}

#[test]
fn a_read_back_mismatch_is_reported() {
    let (_d, store, creds) = setup(&[], None);
    *store.mangle_all.lock().unwrap() = true;
    assert_eq!(creds.put("n", "v"), PutResult::Mismatch);
}

#[test]
fn a_store_that_never_answers_is_bounded_reported_then_not_called_again() {
    let (_d, store, creds) = setup(
        &[("AI_ENGINEER_LOCAL_API_KEY", "env-key")],
        Some(Duration::from_millis(50)),
    );
    *store.hang.lock().unwrap() = Some(Duration::from_secs(3));
    let started = Instant::now();
    let found = creds.resolve("n", Slot::Local, true);
    assert_eq!(found.value.as_deref(), Some("env-key"));
    assert!(found.store_error.unwrap().contains("didn't answer"));
    assert!(matches!(creds.put("n", "k"), PutResult::Unavailable(_)));
    assert!(creds.remove("n").unwrap().contains("didn't answer"));
    assert!(started.elapsed() < Duration::from_secs(2));
    assert_eq!(*store.touched.lock().unwrap(), vec!["n".to_string()]);
}

#[test]
fn a_write_that_times_out_is_never_retried() {
    let (_d, store, creds) = setup(&[], Some(Duration::from_millis(50)));
    *store.hang_after_write.lock().unwrap() = Some(Duration::from_secs(3));
    assert!(matches!(creds.put("n", "k"), PutResult::Unavailable(_)));
    assert!(creds.remove("n").unwrap().contains("didn't answer"));
    assert_eq!(
        *store.touched.lock().unwrap(),
        vec!["n".to_string(), "n".to_string()]
    );
}

#[test]
fn write_private_writes_everything_and_tells_not_replaced_from_replaced_but_maybe_not_durable() {
    let dir = TempDir::new("wp");
    let path = dir.join("x.json");
    let big = format!("{}é", "x".repeat(8 * 1024 * 1024));
    write_private(&path, &big, &WriteOptions::default()).unwrap();
    assert_eq!(std::fs::read_to_string(&path).unwrap(), big);
    write_private(&path, "one", &WriteOptions::default()).unwrap();
    #[cfg(unix)]
    assert_eq!(mode(&path), 0o600);

    let not_renamed = write_private(
        &path,
        "two",
        &WriteOptions {
            rename: Some(|_, _| Err(std::io::Error::other("rename failed"))),
            ..Default::default()
        },
    )
    .unwrap_err();
    assert!(!not_renamed.renamed);
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "one");
    let names: Vec<String> = std::fs::read_dir(dir.path())
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(names, vec!["x.json".to_string()]);

    let uncertain = write_private(
        &path,
        "three",
        &WriteOptions {
            windows: Some(false),
            sync_dir: Some(|_| Err(std::io::Error::other("EIO"))),
            ..Default::default()
        },
    )
    .unwrap_err();
    assert!(uncertain.renamed);
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "three");
}

/// Not a check: rust/tools/winvm.sh runs it (`--ignored`) on Windows to see which ACL the real writer leaves on credentials.json and config.json.
#[test]
#[ignore = "probe for rust/tools/winvm.sh; writes credentials.json under AI_ENGINEER_HOME"]
fn probe_writes_credentials_json_under_ai_engineer_home() {
    let options = engineer_core::config::ConfigOptions::default();
    let creds = options.credentials().unwrap();
    creds.put_file("probe", "aie-test-not-a-key").unwrap();
    println!("wrote {}", creds.file.display());
    let config = options.config_file(true).unwrap();
    write_private(&config, "{}", &WriteOptions::default()).unwrap();
    println!("wrote {}", config.display());
}

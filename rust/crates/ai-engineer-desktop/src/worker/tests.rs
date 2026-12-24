use super::*;
use std::cell::Cell;

#[test]
fn the_window_keeps_one_catalog_while_the_settings_are_the_same_and_watches_the_signin_marker() {
    let made = std::cell::Cell::new(0);
    let make = |_: Config| {
        made.set(made.get() + 1);
        ModelCatalog::with_clock(
            Config::default(),
            Rc::new(ai_engineer::opencode::real_deps(ConfigOptions::default())),
        )
    };
    let config = Config::default();
    let (c1, cat1) = reused_or_made(None, &config, make);
    assert_eq!(made.get(), 1);
    let current = (c1, cat1.clone());
    let (_, same) = reused_or_made(Some(&current), &config, make);
    assert!(
        Rc::ptr_eq(&cat1, &same),
        "unchanged settings: the same catalog"
    );
    assert_eq!(made.get(), 1);
    let changed = Config {
        manner: Manner::new("high", None),
        ..Default::default()
    };
    let (_, other) = reused_or_made(Some(&current), &changed, make);
    assert!(!Rc::ptr_eq(&cat1, &other), "changed settings: a new one");
    assert_eq!(made.get(), 2);
}

#[tokio::test(flavor = "current_thread")]
async fn the_catalog_the_window_makes_watches_the_signin_marker_like_the_games_list() {
    let dir = std::env::temp_dir().join(format!("aie-wk-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let login = engineer_core::cli::driver::opencode_login(&dir.join("cli")).1;
    std::fs::create_dir_all(login.parent().unwrap()).unwrap();
    let opts = ConfigOptions {
        data_dir: Some(dir.clone()),
        // (No coding CLI is looked for: the look finds nothing and ends at once.)
        cli_path: Some(dir.join("none").to_string_lossy().into_owned()),
        ..Default::default()
    };
    let catalog = make_catalog(Config::default(), &opts);
    catalog.refresh().await;
    assert!(!catalog.stale(), "just looked");
    ai_engineer::opencode::touch_signin(ai_engineer::opencode::root_of(&opts).as_deref()).unwrap();
    assert!(
        catalog.stale(),
        "a sign-in made elsewhere makes the next look due"
    );
    catalog.refresh().await;
    assert!(!catalog.stale());
    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test(flavor = "current_thread")]
async fn the_sign_in_look_is_one_at_a_time_ends_at_its_deadline_and_stops_when_it_changed() {
    // Never changes: ends at the limit, and no two reads overlap.
    let (reading, overlaps, reads) = (Cell::new(false), Cell::new(0), Cell::new(0));
    let none = poll_until(
        async || {
            if reading.replace(true) {
                overlaps.set(overlaps.get() + 1);
            }
            tokio::time::sleep(Duration::from_millis(3)).await;
            reads.set(reads.get() + 1);
            reading.set(false);
            0
        },
        |v| *v != 0,
        Duration::from_millis(10),
        Duration::from_millis(120),
    )
    .await;
    assert!(none.is_none());
    assert_eq!(overlaps.get(), 0);
    assert!(reads.get() >= 3 && reads.get() <= 12, "{}", reads.get());
    // Changes on the third look: returned at once, no more looks.
    let n = Cell::new(0);
    let got = poll_until(
        async || {
            n.set(n.get() + 1);
            n.get()
        },
        |v| *v == 3,
        Duration::from_millis(5),
        Duration::from_secs(5),
    )
    .await;
    assert_eq!(got, Some(3));
    assert_eq!(n.get(), 3);
    assert_eq!(OPENCODE_POLL_FOR, Duration::from_secs(300));
}

use super::*;
use std::cell::Cell;

#[tokio::test(flavor = "current_thread")]
async fn a_sign_in_made_elsewhere_makes_the_next_look_due() {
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
    let catalog = ai_engineer::opencode::detection(Config::default(), &opts);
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

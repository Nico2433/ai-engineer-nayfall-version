//! Interruption, repair, rollback and one transaction at a time.
use super::*;

// ---- interruption, backup, recovery ----------------------------------------------------------------------------------

#[tokio::test]
async fn an_interrupted_switch_leaves_a_launchable_version_and_repair_restores_the_previous_one() {
    let (k, l) = staged("interrupt").await;
    assert_eq!(apply(&l, &k, Some(1)).unwrap_err(), "interrupted");
    assert!(l.interrupted());
    for n in ["ai-engineer", "ai-engineer-desktop"] {
        let t = text(&l, n);
        assert!(
            t.starts_with("new") || t.starts_with("old"),
            "{n} is a whole file of one version or the other: {t}"
        );
    }
    assert_eq!(
        l.installed().unwrap().version,
        "0.2.19",
        "the record moves last"
    );
    assert!(repair(&l, LINUX).unwrap());
    assert_eq!(text(&l, "ai-engineer"), "old ai-engineer");
    assert_eq!(text(&l, "ai-engineer-desktop"), "old ai-engineer-desktop");
    assert!(!l.interrupted() && l.pending().is_none());
    assert!(
        std::fs::read_dir(&l.bundle)
            .unwrap()
            .flatten()
            .all(|e| !e.file_name().to_string_lossy().contains(".tmp"))
    );
    assert!(!repair(&l, LINUX).unwrap(), "nothing left to repair");
}

#[tokio::test]
async fn the_next_switch_also_repairs_an_interrupted_one_first() {
    let (k, l) = staged("interrupt-next").await;
    apply(&l, &k, Some(1)).unwrap_err();
    let e = apply(&l, &k, None).unwrap_err();
    assert!(e.contains("Nothing is waiting"), "{e}");
    assert_eq!(text(&l, "ai-engineer"), "old ai-engineer");
    assert!(!l.interrupted());
}

#[tokio::test]
async fn a_damaged_or_missing_backup_is_never_restored_and_never_clears_the_journal() {
    // Damaged: the backup's file changed.
    let (k, l) = staged("backup-bad").await;
    apply(&l, &k, Some(1)).unwrap_err();
    let before = text(&l, "ai-engineer-desktop");
    std::fs::write(l.previous().join("ai-engineer-desktop"), "tampered backup").unwrap();
    let e = repair(&l, LINUX).unwrap_err();
    assert!(
        e.contains("backup is damaged") && e.contains("journal is kept"),
        "{e}"
    );
    assert!(l.interrupted());
    assert_eq!(
        text(&l, "ai-engineer-desktop"),
        before,
        "nothing was copied from a bad backup"
    );
    // Missing marker: the journal stays.
    let (k, l) = staged("backup-gone").await;
    apply(&l, &k, Some(1)).unwrap_err();
    std::fs::remove_file(l.previous().join(MARKER)).unwrap();
    let e = repair(&l, LINUX).unwrap_err();
    assert!(e.contains("record is missing") && l.interrupted(), "{e}");
    // A missing file of the backup.
    let (k, l) = staged("backup-file").await;
    apply(&l, &k, Some(1)).unwrap_err();
    std::fs::remove_file(l.previous().join("README.md")).unwrap();
    assert!(repair(&l, LINUX).is_err() && l.interrupted());
}

#[tokio::test]
async fn a_journal_is_bound_to_its_install_target_and_versions() {
    let (k, l) = staged("journal").await;
    apply(&l, &k, Some(1)).unwrap_err();
    let good: Value = serde_json::from_slice(&std::fs::read(l.journal_path()).unwrap()).unwrap();
    for (field, value, why) in [
        ("bundle", json!("/other/place"), "another install"),
        (
            "target",
            json!("x86_64-pc-windows-gnu"),
            "another install or platform",
        ),
        ("from", json!("0.9.9"), "isn't the version"),
    ] {
        let mut j = good.clone();
        j[field] = value;
        std::fs::write(l.journal_path(), serde_json::to_vec(&j).unwrap()).unwrap();
        let e = repair(&l, LINUX).unwrap_err();
        assert!(e.contains(why), "{field}: {e}");
        assert!(l.interrupted(), "{field}: the journal is kept");
    }
    std::fs::write(l.journal_path(), b"not json").unwrap();
    assert!(
        repair(&l, LINUX)
            .unwrap_err()
            .contains("journal can't be read")
    );
    std::fs::write(l.journal_path(), serde_json::to_vec(&good).unwrap()).unwrap();
    assert!(repair(&l, LINUX).unwrap());
}

#[tokio::test]
async fn the_backup_is_checked_against_the_installs_record_before_an_update_starts() {
    let (k, l) = staged("backup-source").await;
    std::fs::write(l.bundle.join("ai-engineer"), "locally modified").unwrap();
    let e = apply(&l, &k, None).unwrap_err();
    assert!(e.contains("doesn't match the install's record"), "{e}");
    assert!(l.pending().is_some() && !l.interrupted());
    assert_eq!(
        text(&l, "ai-engineer"),
        "locally modified",
        "nothing was replaced"
    );
    assert!(!l.previous().exists() && !l.work.join("previous.partial").exists());
}

#[tokio::test]
async fn an_update_interrupted_while_downloading_leaves_only_a_partial_folder_and_the_install_untouched()
 {
    struct Dies(Mem, std::cell::Cell<u32>);
    impl Fetcher for Dies {
        async fn get(&self, url: &str, max: u64) -> Result<Vec<u8>, String> {
            self.1.set(self.1.get() + 1);
            if self.1.get() > 4 {
                return Err("connection lost".into());
            }
            self.0.get(url, max).await
        }
    }
    let k = keys();
    let r = release(&k, "0.2.20", LINUX, "0.2.0", "new");
    let l = install("download");
    let e = stage(
        &Dies(r.fetch, std::cell::Cell::new(0)),
        &k.public,
        &r.json,
        REPO,
        &l,
        "0.2.19",
        LINUX,
    )
    .await
    .unwrap_err();
    assert!(e.contains("connection lost") && l.pending().is_none());
    assert_eq!(text(&l, "ai-engineer"), "old ai-engineer");
    assert!(
        !l.work.join("staging").join("0.2.20.partial").exists(),
        "cleaned up"
    );
}

// ---- rollback --------------------------------------------------------------------------------------------------------

#[tokio::test]
async fn rollback_puts_the_previous_bundle_back_and_refuses_when_there_is_none_or_it_is_damaged() {
    let k = keys();
    let l = install("rollback");
    assert!(
        schedule_rollback(&l, LINUX)
            .unwrap_err()
            .contains("no previous")
    );
    stage_ok(&k, &release(&k, "0.2.20", LINUX, "0.2.0", "new"), &l)
        .await
        .unwrap();
    apply(&l, &k, None).unwrap();
    assert_eq!(schedule_rollback(&l, LINUX).unwrap(), "0.2.19");
    let p = pending_json(&l);
    assert_eq!(
        (p["action"].as_str(), p["from"].as_str()),
        (Some("rollback"), Some("0.2.20"))
    );
    let said = apply(&l, &k, None).unwrap();
    assert!(said.contains("Went back from 0.2.20 to 0.2.19"), "{said}");
    assert_eq!(text(&l, "ai-engineer"), "old ai-engineer");
    assert_eq!(l.installed().unwrap().version, "0.2.19");
    assert!(l.pending().is_none() && !l.interrupted());
    // Now installed == previous: there is nothing older to go to.
    assert!(
        schedule_rollback(&l, LINUX)
            .unwrap_err()
            .contains("isn't older")
    );
    // A damaged backup is refused when asking, not discovered half way.
    let (k, l) = staged("rollback-bad").await;
    apply(&l, &k, None).unwrap();
    std::fs::write(l.previous().join("ai-engineer"), "tampered").unwrap();
    assert!(
        schedule_rollback(&l, LINUX)
            .unwrap_err()
            .contains("incomplete or damaged")
    );
    // Another platform's backup is refused.
    assert!(
        schedule_rollback(&l, "x86_64-pc-windows-gnu")
            .unwrap_err()
            .contains("another platform")
    );
}

#[tokio::test]
async fn a_rollback_scheduled_for_another_install_or_version_is_not_done_and_an_interrupted_one_is_finished_by_repair()
 {
    let (k, l) = staged("rollback-bound").await;
    apply(&l, &k, None).unwrap();
    schedule_rollback(&l, LINUX).unwrap();
    let good = pending_json(&l);
    for (field, value) in [
        ("version", json!("0.1.0")),
        ("from", json!("0.2.99")),
        ("bundle", json!("/x")),
    ] {
        let mut p = good.clone();
        p[field] = value;
        set_pending(&l, p);
        assert!(apply(&l, &k, None).is_err(), "{field}");
        assert_eq!(
            l.installed().unwrap().version,
            "0.2.20",
            "{field}: nothing happened"
        );
    }
    set_pending(&l, good);
    assert!(apply(&l, &k, Some(1)).is_err());
    assert!(repair(&l, LINUX).unwrap());
    assert_eq!(text(&l, "ai-engineer"), "old ai-engineer");
    assert_eq!(l.installed().unwrap().version, "0.2.19");
}

// ---- one transaction at a time ---------------------------------------------------------------------------------------

#[tokio::test]
async fn one_transaction_holds_an_os_lock_for_its_whole_life_and_there_is_nothing_stale_to_take_over()
 {
    let (k, l) = staged("lock").await;
    {
        let _held = TxLock::take(&l.work).unwrap();
        // Another holder (another open of the file, as another process would have) is refused, for every operation.
        assert!(TxLock::take(&l.work).unwrap_err().contains("in progress"));
        assert!(apply(&l, &k, None).unwrap_err().contains("in progress"));
        assert!(
            schedule_rollback(&l, LINUX)
                .unwrap_err()
                .contains("in progress")
        );
        assert!(repair(&l, LINUX).unwrap_err().contains("in progress"));
        let r = release(&k, "0.2.21", LINUX, "0.2.0", "n");
        assert!(
            stage_ok(&k, &r, &l)
                .await
                .unwrap_err()
                .contains("in progress")
        );
    }
    // Released with the value: taken again at once, and the file is still there (it was never the lock).
    drop(TxLock::take(&l.work).unwrap());
    assert!(l.work.join("lock").exists());
    // Text left in the file by a process that is gone (or by anyone) means nothing: only the OS's lock counts.
    #[cfg(unix)]
    let mut child = std::process::Command::new("true").spawn().unwrap();
    #[cfg(windows)]
    let mut child = std::process::Command::new("cmd")
        .args(["/C", "exit", "0"])
        .spawn()
        .unwrap();
    let dead = child.id();
    child.wait().unwrap();
    std::fs::write(l.work.join("lock"), dead.to_string()).unwrap();
    assert!(apply(&l, &k, None).is_ok(), "no stale lock to guess about");
    // A live process's pid written in the file doesn't block either: no heuristics.
    #[cfg(unix)]
    let mut sleeper = std::process::Command::new("sleep")
        .arg("30")
        .spawn()
        .unwrap();
    #[cfg(windows)]
    let mut sleeper = std::process::Command::new("ping")
        .args(["-n", "30", "127.0.0.1"])
        .stdout(std::process::Stdio::null())
        .spawn()
        .unwrap();
    std::fs::write(l.work.join("lock"), sleeper.id().to_string()).unwrap();
    assert!(repair(&l, LINUX).is_ok());
    sleeper.kill().unwrap();
    sleeper.wait().unwrap();
}

#[cfg(unix)]
#[test]
fn the_lock_file_is_never_followed_through_a_link_and_is_held_across_processes() {
    let d = temp("lockfile");
    std::os::unix::fs::symlink("/etc/hostname", d.join("lock")).unwrap();
    assert!(TxLock::take(&d).unwrap_err().contains("links are refused"));
    std::fs::remove_file(d.join("lock")).unwrap();
    // Another process holds the lock (flock inherited by a child that outlives our handle? no: a child opens and holds it itself).
    let held = TxLock::take(&d).unwrap();
    let child = std::process::Command::new("flock")
        .arg("--nonblock")
        .arg(d.join("lock"))
        .arg("true")
        .status();
    if let Ok(status) = child {
        assert!(
            !status.success(),
            "another process can't take the lock while we hold it"
        );
    }
    drop(held);
    if let Ok(status) = std::process::Command::new("flock")
        .arg("--nonblock")
        .arg(d.join("lock"))
        .arg("true")
        .status()
    {
        assert!(status.success(), "and can once we let go");
    }
}

#[test]
fn waiting_for_the_app_fails_closed_unless_it_has_really_exited() {
    #[cfg(unix)]
    let mut child = std::process::Command::new("sleep")
        .arg("30")
        .spawn()
        .unwrap();
    #[cfg(windows)]
    let mut child = std::process::Command::new("ping")
        .args(["-n", "30", "127.0.0.1"])
        .stdout(std::process::Stdio::null())
        .spawn()
        .unwrap();
    let pid = child.id();
    assert!(pid_alive(pid));
    assert!(!wait_gone_ms(pid, 300), "still running: the wait says no");
    child.kill().unwrap();
    child.wait().unwrap();
    assert!(wait_gone_ms(pid, 2000), "gone: the wait says yes");
    assert!(!pid_alive(pid));
}

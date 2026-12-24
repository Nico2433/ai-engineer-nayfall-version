//! What is on disk is not trusted: pending work, the helper and the folders.
use super::*;

// ---- pending.json is not trusted -------------------------------------------------------------------------------------

#[tokio::test]
async fn pending_is_a_strict_action_a_canonical_version_and_bound_to_this_install() {
    let (k, l) = staged("pending").await;
    let good = pending_json(&l);
    // An unknown action doesn't parse: nothing is waiting.
    let mut p = good.clone();
    p["action"] = json!("../../bin/sh");
    set_pending(&l, p);
    assert!(l.pending().is_none());
    assert!(
        apply(&l, &k, None)
            .unwrap_err()
            .contains("Nothing is waiting")
    );
    // A version that isn't plain, or is a path, is refused.
    for bad in ["0.2.20-x", "../../etc", "0.2.20/../..", "v0.2.20"] {
        let mut p = good.clone();
        p["version"] = json!(bad);
        set_pending(&l, p);
        assert!(
            apply(&l, &k, None).unwrap_err().contains("plain version"),
            "{bad}"
        );
    }
    // Another install folder, another platform, another installed version, an unknown field: not done.
    for (field, value) in [
        ("bundle", json!("/somewhere/else")),
        ("target", json!("x86_64-pc-windows-gnu")),
        ("from", json!("0.1.0")),
        ("extra", json!(1)),
    ] {
        let mut p = good.clone();
        p[field] = value;
        set_pending(&l, p);
        assert!(apply(&l, &k, None).is_err(), "{field}");
        assert_eq!(
            text(&l, "ai-engineer"),
            "old ai-engineer",
            "{field}: nothing installed"
        );
    }
    // Restored, it goes through.
    set_pending(&l, good);
    assert!(apply(&l, &k, None).is_ok());
}

#[tokio::test]
async fn the_helper_is_a_hash_checked_copy_of_the_installed_console_program_in_the_private_folder()
{
    let (_k, l) = staged("helper").await;
    let (h, sha) = prepare_helper(&l, LINUX, HelperFrom::Installed).unwrap();
    assert!(h.starts_with(l.helper_dir()) && h.is_file());
    assert_eq!(sha, sha256_hex(b"old ai-engineer"));
    assert_eq!(
        std::fs::read_to_string(&h).unwrap(),
        "old ai-engineer",
        "the INSTALLED release's program, not the staged one"
    );
    // A second preparation removes the first helper.
    let (h2, _) = prepare_helper(&l, LINUX, HelperFrom::Installed).unwrap();
    assert!(!h.exists() && h2.is_file());
    // Changed between being checked and being started: not started.
    std::fs::write(&h2, "swapped").unwrap();
    let e = spawn_switch(&l, &h2, &sha, false).unwrap_err();
    assert!(e.contains("changed after it was checked"), "{e}");
    assert!(!h2.exists(), "and removed");
    // An installed program that no longer matches the install's record is not used to run an update.
    std::fs::write(l.bundle.join("ai-engineer"), "changed").unwrap();
    assert!(
        prepare_helper(&l, LINUX, HelperFrom::Installed)
            .unwrap_err()
            .contains("doesn't match its record")
    );
    // The updater mode refuses to run from anywhere but that folder (this test binary isn't there), and with another install's folder.
    let e = run_switch(l.bundle.clone(), l.work.clone(), 1, false).unwrap_err();
    assert!(
        e.contains("only runs from the update folder's helper"),
        "{e}"
    );
    let e = run_switch(
        l.bundle.clone(),
        l.work.with_file_name("0123456789abcdef"),
        1,
        false,
    );
    assert!(e.is_err());
}

#[tokio::test]
async fn a_repair_helper_comes_from_the_verified_backup_even_when_the_install_is_half_replaced() {
    let (k, l) = staged("helper-repair").await;
    apply(&l, &k, Some(1)).unwrap_err();
    // The first program is already the new one while the record still says the old: the installed copy can't be the helper...
    assert_eq!(text(&l, "ai-engineer"), "new ai-engineer");
    assert!(prepare_helper(&l, LINUX, HelperFrom::Installed).is_err());
    // ...the backup's can.
    let (h, sha) = prepare_helper(&l, LINUX, HelperFrom::Backup).unwrap();
    assert_eq!(std::fs::read_to_string(&h).unwrap(), "old ai-engineer");
    assert_eq!(sha, sha256_hex(b"old ai-engineer"));
    assert!(!h.starts_with(&l.bundle), "and not inside the bundle");
    // A damaged backup is not a source.
    std::fs::write(l.previous().join("ai-engineer"), "tampered").unwrap();
    assert!(prepare_helper(&l, LINUX, HelperFrom::Backup).is_err());
    // Nothing interrupted: nothing to start.
    let (_k2, l2) = staged("helper-repair-none").await;
    assert_eq!(spawn_repair(&l2), Ok(false));
}

#[tokio::test]
async fn everything_kept_for_an_install_lives_under_its_identity_and_is_checked_against_it() {
    let (k, l) = staged("identity").await;
    // The identity is a hash of the canonical folder and the target; the work folder is named by it.
    assert_eq!(l.id, install_id(&l.bundle, current_target()));
    assert_eq!(l.work.file_name().unwrap().to_str().unwrap(), l.id);
    assert_eq!(l.id.len(), 16);
    // Two installs sharing one updates folder don't share a thing.
    let other = InstallLayout::new(
        l.bundle.with_file_name("bundle-2"),
        l.work.parent().unwrap().to_path_buf(),
    );
    assert_ne!(other.id, l.id);
    assert_ne!(other.work, l.work);
    assert!(other.pending().is_none() && other.previous_version().is_none());
    // `from_work` accepts only this install's own folder.
    assert!(InstallLayout::from_work(l.bundle.clone(), l.work.clone()).is_ok());
    assert!(InstallLayout::from_work(l.bundle.clone(), other.work.clone()).is_err());
    // A pending action or a journal with another identity is not done.
    let mut p = pending_json(&l);
    assert_eq!(p["id"], json!(l.id));
    p["id"] = json!("ffffffffffffffff");
    set_pending(&l, p);
    assert!(
        apply(&l, &k, None)
            .unwrap_err()
            .contains("doesn't belong to this install")
    );
    // A backup whose identity file is missing or names another install is not used.
    let (k, l) = staged("identity-backup").await;
    apply(&l, &k, None).unwrap();
    std::fs::write(l.previous().join("identity"), "ffffffffffffffff").unwrap();
    assert!(
        schedule_rollback(&l, LINUX)
            .unwrap_err()
            .contains("another install")
    );
    std::fs::remove_file(l.previous().join("identity")).unwrap();
    assert!(
        schedule_rollback(&l, LINUX)
            .unwrap_err()
            .contains("no identity")
    );
    // The same for recovery: the journal stays.
    let (k, l) = staged("identity-recover").await;
    apply(&l, &k, Some(1)).unwrap_err();
    std::fs::write(l.previous().join("identity"), "ffffffffffffffff").unwrap();
    let e = repair(&l, LINUX).unwrap_err();
    assert!(e.contains("another install") && l.interrupted(), "{e}");
    // A journal of another identity.
    let (k, l) = staged("identity-journal").await;
    apply(&l, &k, Some(1)).unwrap_err();
    let mut j: Value = serde_json::from_slice(&std::fs::read(l.journal_path()).unwrap()).unwrap();
    j["id"] = json!("ffffffffffffffff");
    std::fs::write(l.journal_path(), serde_json::to_vec(&j).unwrap()).unwrap();
    assert!(repair(&l, LINUX).unwrap_err().contains("another install") && l.interrupted());
}

// ---- the file system -------------------------------------------------------------------------------------------------

#[cfg(unix)]
#[tokio::test]
async fn update_state_is_private_links_are_refused_and_the_install_folder_must_be_the_users_alone()
{
    use std::os::unix::fs::{PermissionsExt, symlink};
    let (k, l) = staged("fs").await;
    let mode = |p: &Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode(&l.work), 0o700);
    assert_eq!(mode(&l.work.join("staging")), 0o700);
    assert_eq!(mode(&l.staging("0.2.20")), 0o700);
    assert_eq!(mode(&l.pending_path()), 0o600);
    // A staged file replaced by a link is not followed.
    let f = l.staging("0.2.20").join("ai-engineer");
    std::fs::remove_file(&f).unwrap();
    symlink("/etc/hostname", &f).unwrap();
    let e = apply(&l, &k, None).unwrap_err();
    assert!(
        e.contains("regular file") || e.contains("links are refused"),
        "{e}"
    );
    assert_eq!(text(&l, "ai-engineer"), "old ai-engineer");
    // pending.json as a link reads as nothing.
    std::fs::remove_file(l.pending_path()).unwrap();
    symlink("/etc/hostname", l.pending_path()).unwrap();
    assert!(l.pending().is_none());
    // The install folder: group/world writable is refused, 0755 is fine.
    let l2 = install("fs-mode");
    std::fs::set_permissions(&l2.bundle, std::fs::Permissions::from_mode(0o775)).unwrap();
    assert!(
        trusted_install_dir(&l2.bundle)
            .unwrap_err()
            .contains("can be changed by other users")
    );
    std::fs::set_permissions(&l2.bundle, std::fs::Permissions::from_mode(0o777)).unwrap();
    assert!(l2.verify().is_err());
    std::fs::set_permissions(&l2.bundle, std::fs::Permissions::from_mode(0o755)).unwrap();
    assert!(trusted_install_dir(&l2.bundle).is_ok());
    // The install folder itself as a link is refused.
    let link = l2.bundle.with_file_name("bundle-link");
    symlink(&l2.bundle, &link).unwrap();
    assert!(
        trusted_install_dir(&link)
            .unwrap_err()
            .contains("links are refused")
    );
    // `update secure` makes it the user's alone.
    secure_install_dir(&l2.bundle).unwrap();
    assert_eq!(mode(&l2.bundle), 0o700);
    // A work folder that is a link is refused.
    let l3 = install("fs-work");
    let elsewhere = temp("fs-elsewhere");
    std::fs::create_dir_all(l3.work.parent().unwrap()).unwrap();
    symlink(&elsewhere, &l3.work).unwrap();
    assert!(l3.verify().unwrap_err().contains("link"));
}

#[cfg(unix)]
#[test]
fn the_helpers_whole_chain_must_be_the_users_not_just_the_folders_the_updater_makes() {
    use std::os::unix::fs::PermissionsExt;
    let bundle = install("chain").bundle;
    // The settings folder is its own folder, apart from the install's.
    let config = temp("chain-config");
    let l = InstallLayout::new(bundle, config.join("updates"));
    assert!(l.verify().is_ok());
    // The settings folder (above the updates folder) writable by others: refused, though every folder we made is private.
    std::fs::set_permissions(&config, std::fs::Permissions::from_mode(0o777)).unwrap();
    let e = l.verify().unwrap_err();
    assert!(
        e.contains("settings folder isn't safe") && e.contains("can be changed by other users"),
        "{e}"
    );
    std::fs::set_permissions(&config, std::fs::Permissions::from_mode(0o775)).unwrap();
    assert!(l.verify().is_err(), "group-writable too");
    std::fs::set_permissions(&config, std::fs::Permissions::from_mode(0o755)).unwrap();
    assert!(l.verify().is_ok());
    // A folder above that, swappable by others and not sticky.
    let outer = temp("chain-outer");
    let inner = outer.join("a").join("b");
    std::fs::create_dir_all(&inner).unwrap();
    std::fs::set_permissions(&outer, std::fs::Permissions::from_mode(0o777)).unwrap();
    assert!(
        trusted_chain(&inner)
            .unwrap_err()
            .contains("can be changed by other users")
    );
    std::fs::set_permissions(&outer, std::fs::Permissions::from_mode(0o1777)).unwrap();
    assert!(trusted_chain(&inner).is_ok(), "sticky (like /tmp) is fine");
    std::fs::set_permissions(&outer, std::fs::Permissions::from_mode(0o755)).unwrap();
}

#[cfg(unix)]
#[test]
fn update_secure_refuses_anything_that_is_not_a_self_managed_bundle_before_touching_permissions() {
    use std::os::unix::fs::PermissionsExt;
    let mode = |p: &Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
    // No bundle record: refused, mode unchanged.
    let d = temp("secure-nomarker");
    std::fs::set_permissions(&d, std::fs::Permissions::from_mode(0o755)).unwrap();
    let e = secure_bundle(&d).unwrap_err();
    assert!(
        e.contains("isn't an installed release bundle") && mode(&d) == 0o755,
        "{e}"
    );
    // A system path: refused first (even with a record it would be), mode unchanged.
    assert!(
        secure_bundle(Path::new("/usr/bin"))
            .unwrap_err()
            .contains("package manager")
    );
    assert!(secure_bundle(Path::new("/does/not/exist")).is_err());
    // A real bundle: made the user's alone.
    let l = install("secure-ok");
    std::fs::set_permissions(&l.bundle, std::fs::Permissions::from_mode(0o755)).unwrap();
    secure_bundle(&l.bundle).unwrap();
    assert_eq!(mode(&l.bundle), 0o700);
    // A link to a bundle is resolved to the bundle itself, not followed into changing the link's folder.
    let l2 = install("secure-link");
    let link = l2.bundle.with_file_name("link-to-bundle");
    std::os::unix::fs::symlink(&l2.bundle, &link).unwrap();
    secure_bundle(&link).unwrap();
    assert_eq!(mode(&l2.bundle), 0o700);
}

#[cfg(unix)]
#[test]
fn files_are_created_exclusively_and_never_through_a_link() {
    let d = temp("excl");
    let f = d.join("a");
    create_new(&f, Mode::Private).unwrap();
    assert_eq!(
        create_new(&f, Mode::Private).unwrap_err().kind(),
        std::io::ErrorKind::AlreadyExists
    );
    std::os::unix::fs::symlink(d.join("target-that-does-not-exist"), d.join("b")).unwrap();
    assert!(
        create_new(&d.join("b"), Mode::Private).is_err(),
        "a dangling link is not created through"
    );
    assert!(!d.join("target-that-does-not-exist").exists());
    // write_atomic leaves no temporary file behind.
    crate::fsx::write_atomic(&d.join("c"), b"hi", Mode::Private).unwrap();
    assert_eq!(std::fs::read(d.join("c")).unwrap(), b"hi");
    assert!(
        std::fs::read_dir(&d)
            .unwrap()
            .flatten()
            .all(|e| !e.file_name().to_string_lossy().ends_with(".tmp"))
    );
}

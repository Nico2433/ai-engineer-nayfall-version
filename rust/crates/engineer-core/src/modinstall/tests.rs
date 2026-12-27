use super::*;
use std::io::{Read, Write};

fn temp(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("aie-modinstall-{}-{tag}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

#[test]
fn install_replaces_old_copies_enables_and_leaves_other_mods() {
    let d = temp("replace");
    std::fs::create_dir_all(d.join("ai-engineer-nayfall")).unwrap();
    std::fs::write(
        d.join("ai-engineer-nayfall/info.json"),
        r#"{"name":"ai-engineer-nayfall","version":"0.0.1"}"#,
    )
    .unwrap();
    std::fs::write(d.join("ai-engineer-nayfall_0.1.0.zip"), b"old").unwrap();
    std::fs::create_dir_all(d.join("ai-engineer-nayfall_0.1.1")).unwrap();
    std::fs::write(d.join("ai-engineer-extras_1.0.0.zip"), b"other").unwrap();
    std::fs::write(d.join("ai-engineering_1.0.0.zip"), b"other").unwrap();
    std::fs::write(d.join("mod-settings.dat"), b"settings").unwrap();
    std::fs::write(
        d.join("mod-list.json"),
        r#"{"mods":[{"name":"base","enabled":true},{"name":"ai-engineer-nayfall","enabled":false},{"name":"other","enabled":true}]}"#,
    )
    .unwrap();
    let done = install(&d).unwrap();
    assert_eq!(done.target, d.join(zip_name()));
    assert_eq!(done.removed.len(), 3);
    assert_eq!(std::fs::read(&done.target).unwrap(), MOD_ZIP);
    assert!(!d.join("ai-engineer-nayfall").exists());
    assert!(!d.join("ai-engineer-nayfall_0.1.0.zip").exists());
    assert!(!d.join("ai-engineer-nayfall_0.1.1").exists());
    for keep in ["ai-engineer-extras_1.0.0.zip", "ai-engineering_1.0.0.zip"] {
        assert_eq!(std::fs::read(d.join(keep)).unwrap(), b"other");
    }
    assert_eq!(
        std::fs::read(d.join("mod-settings.dat")).unwrap(),
        b"settings"
    );
    let list: Value =
        serde_json::from_str(&std::fs::read_to_string(d.join("mod-list.json")).unwrap()).unwrap();
    assert_eq!(
        list,
        json!({"mods":[{"name":"base","enabled":true},{"name":"ai-engineer-nayfall","enabled":true},{"name":"other","enabled":true}]})
    );
    // No temporary file is left behind.
    let names: Vec<String> = std::fs::read_dir(&d)
        .unwrap()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    assert!(!names.iter().any(|n| n.starts_with(".aie-")), "{names:?}");
    // Again: the same result, nothing to remove but itself.
    let again = install(&d).unwrap();
    assert!(again.already && again.removed.is_empty());
    assert_eq!(status(&d).installed, vec![crate::VERSION.to_string()]);
    assert!(!status(&d).mismatch());
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn install_creates_a_missing_list_and_appends_to_one_without_us() {
    let d = temp("list");
    install(&d).unwrap();
    let list: Value =
        serde_json::from_str(&std::fs::read_to_string(d.join("mod-list.json")).unwrap()).unwrap();
    assert_eq!(
        list,
        json!({"mods":[{"name":"base","enabled":true},{"name":"ai-engineer-nayfall","enabled":true}]})
    );
    std::fs::write(
        d.join("mod-list.json"),
        r#"{"mods":[{"name":"base","enabled":true},{"name":"x","enabled":false}]}"#,
    )
    .unwrap();
    install(&d).unwrap();
    let s = status(&d);
    assert_eq!(s.enabled, Some(true));
    let list: Value =
        serde_json::from_str(&std::fs::read_to_string(d.join("mod-list.json")).unwrap()).unwrap();
    assert_eq!(list["mods"][1], json!({"name":"x","enabled":false}));
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn install_refuses_a_missing_folder_and_a_damaged_list_before_touching_anything() {
    let d = temp("refuse");
    let missing = d.join("nope");
    assert!(
        install(&missing)
            .unwrap_err()
            .contains("No Factorio mods folder")
    );
    assert!(!missing.exists());
    std::fs::write(d.join("mod-list.json"), "{ not json").unwrap();
    std::fs::write(d.join("ai-engineer-nayfall_0.1.0.zip"), b"old").unwrap();
    assert!(install(&d).unwrap_err().contains("isn't a valid mod list"));
    assert_eq!(
        std::fs::read(d.join("ai-engineer-nayfall_0.1.0.zip")).unwrap(),
        b"old"
    );
    assert_eq!(
        std::fs::read_to_string(d.join("mod-list.json")).unwrap(),
        "{ not json"
    );
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn status_reports_versions_and_mismatch() {
    let d = temp("status");
    assert!(status(&d).installed.is_empty());
    assert!(!status(&d).mismatch());
    std::fs::write(d.join("ai-engineer-nayfall_0.2.9.zip"), b"x").unwrap();
    std::fs::write(d.join("ai-engineer-nayfall_0.2.10.zip"), b"x").unwrap();
    let s = status(&d);
    assert_eq!(s.installed_version(), Some("0.2.10"));
    assert!(s.mismatch());
    assert!(status_text(&s).contains("protocol mismatch"));
    assert!(!status(&d.join("nope")).dir_exists);
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn write_zip_goes_to_a_file_or_into_a_folder() {
    let d = temp("zip");
    let into = write_zip(&d).unwrap();
    assert_eq!(into, d.join(zip_name()));
    let file = d.join("friends.zip");
    assert_eq!(write_zip(&file).unwrap(), file);
    assert_eq!(std::fs::read(&file).unwrap(), MOD_ZIP);
    let _ = std::fs::remove_dir_all(&d);
}

/// (name, inflated bytes) of every entry, read from the central directory.
fn entries(zip: &[u8]) -> Vec<(String, Vec<u8>)> {
    let u16at = |o: usize| u16::from_le_bytes([zip[o], zip[o + 1]]) as usize;
    let u32at = |o: usize| u32::from_le_bytes(zip[o..o + 4].try_into().unwrap()) as usize;
    let end = zip.len() - 22;
    assert_eq!(u32at(end), 0x0605_4b50);
    let (count, mut at) = (u16at(end + 10), u32at(end + 16));
    let mut out = Vec::new();
    for _ in 0..count {
        assert_eq!(u32at(at), 0x0201_4b50);
        assert_eq!(u16at(at + 10), 8, "deflated");
        let (packed, size) = (u32at(at + 20), u32at(at + 24));
        let (n, x, c) = (u16at(at + 28), u16at(at + 30), u16at(at + 32));
        let local = u32at(at + 42);
        let name = String::from_utf8(zip[at + 46..at + 46 + n].to_vec()).unwrap();
        assert_eq!(u32at(local), 0x0403_4b50);
        let start = local + 30 + u16at(local + 26) + u16at(local + 28);
        let mut data = Vec::new();
        flate2::read::DeflateDecoder::new(&zip[start..start + packed])
            .read_to_end(&mut data)
            .unwrap();
        assert_eq!(data.len(), size, "{name}");
        out.push((name, data));
        at += 46 + n + x + c;
    }
    out
}

/// As build.rs compresses, so the whole archive can be rebuilt byte for byte.
fn deflate(data: &[u8]) -> Vec<u8> {
    let mut enc = flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::best());
    enc.write_all(data).unwrap();
    enc.finish().unwrap()
}

fn tree(dir: &Path, root: &Path, out: &mut Vec<String>) {
    for e in std::fs::read_dir(dir).unwrap().flatten() {
        let p = e.path();
        if p.is_dir() {
            tree(&p, root, out);
        } else {
            out.push(
                p.strip_prefix(root)
                    .unwrap()
                    .to_string_lossy()
                    .replace('\\', "/"),
            );
        }
    }
}

#[test]
fn the_embedded_zip_is_the_mod_in_package_mod_ts_layout() {
    let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
    let folder = format!("ai-engineer-nayfall_{}", crate::VERSION);
    let got = entries(MOD_ZIP);
    let names: Vec<&str> = got.iter().map(|(n, _)| n.as_str()).collect();
    let mut sorted = names.clone();
    sorted.sort();
    assert_eq!(names, sorted, "entries sorted");
    let mut want: Vec<String> = Vec::new();
    tree(&repo.join("mod"), &repo.join("mod"), &mut want);
    // And the one member that is no file of the tree: the migration named after them.
    let files = want
        .iter()
        .map(|f| (f.clone(), std::fs::read(repo.join("mod").join(f)).unwrap()))
        .collect();
    let (stamp, empty) = crate::stamp::migration(&files);
    want.push(stamp.clone());
    let mut want: Vec<String> = want.into_iter().map(|f| format!("{folder}/{f}")).collect();
    want.push(format!("{folder}/LICENSE"));
    want.sort();
    assert_eq!(names, want.iter().map(String::as_str).collect::<Vec<_>>());
    for (name, bytes) in &got {
        let rel = name.strip_prefix(&format!("{folder}/")).unwrap();
        if rel == stamp {
            assert_eq!(bytes, empty);
            continue;
        }
        let path = if rel == "LICENSE" {
            repo.join("LICENSE")
        } else {
            repo.join("mod").join(rel)
        };
        assert_eq!(bytes, &std::fs::read(path).unwrap(), "{name}");
    }
    let info = got.iter().find(|(n, _)| n.ends_with("/info.json")).unwrap();
    let v: Value = serde_json::from_slice(&info.1).unwrap();
    assert_eq!(v["version"], crate::VERSION);
    assert_eq!(
        MOD_ZIP,
        crate::zipwrite::zip_deflated(&got, deflate),
        "deterministic"
    );
}

fn names(d: &Path) -> Vec<String> {
    let mut n: Vec<String> = std::fs::read_dir(d)
        .unwrap()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    n.sort();
    n
}

#[test]
fn only_exact_names_of_the_right_type_are_ours() {
    let d = temp("names");
    // Ours: a version folder, a version zip, the `ai-engineer` folder.
    std::fs::create_dir_all(d.join("ai-engineer-nayfall")).unwrap();
    std::fs::create_dir_all(d.join("ai-engineer-nayfall_1.2.3")).unwrap();
    std::fs::write(d.join("ai-engineer-nayfall_1.2.4.zip"), b"x").unwrap();
    // Not ours: loose digits and dots, extra parts, other types, other names.
    let keep_files = [
        "ai-engineer-nayfall_1.2.zip",
        "ai-engineer-nayfall_1..2.zip",
        "ai-engineer-nayfall_1.2.3.4.zip",
        "ai-engineer-nayfall_.1.2.zip",
        "ai-engineer-nayfall_1.2.3.zip.bak",
        "ai-engineer-nayfall_1.2.3x.zip",
        "ai-engineer-nayfall_...zip",
        "ai-engineer-nayfall_1.2.5", // a file where a folder is expected
    ];
    for f in keep_files {
        std::fs::write(d.join(f), b"keep").unwrap();
    }
    std::fs::create_dir_all(d.join("ai-engineer-nayfall_1.2.6.zip")).unwrap(); // a folder where a file is expected
    std::fs::create_dir_all(d.join("ai-engineer-nayfall_1.2")).unwrap();
    let done = install(&d).unwrap();
    assert_eq!(
        done.removed
            .iter()
            .map(|p| p.file_name().unwrap().to_string_lossy().into_owned())
            .collect::<Vec<_>>(),
        [
            "ai-engineer-nayfall",
            "ai-engineer-nayfall_1.2.3",
            "ai-engineer-nayfall_1.2.4.zip"
        ]
    );
    for f in keep_files {
        assert_eq!(std::fs::read(d.join(f)).unwrap(), b"keep", "{f}");
    }
    assert!(d.join("ai-engineer-nayfall_1.2.6.zip").is_dir());
    assert!(d.join("ai-engineer-nayfall_1.2").is_dir());
    assert_eq!(status(&d).installed, vec![crate::VERSION.to_string()]);
    let _ = std::fs::remove_dir_all(&d);
}

#[cfg(unix)]
#[test]
fn a_link_with_our_name_is_removed_itself_and_its_target_is_left_alone() {
    use std::os::unix::fs::symlink;
    let d = temp("links");
    let outside = temp("links-outside");
    std::fs::create_dir_all(outside.join("real")).unwrap();
    std::fs::write(outside.join("real/info.json"), b"{}").unwrap();
    std::fs::write(outside.join("victim.zip"), b"victim").unwrap();
    symlink(outside.join("real"), d.join("ai-engineer-nayfall")).unwrap();
    symlink(
        outside.join("victim.zip"),
        d.join("ai-engineer-nayfall_0.1.0.zip"),
    )
    .unwrap();
    // The old, predictable temporary name is no longer written through.
    symlink(
        outside.join("victim.zip"),
        d.join(format!("{}.aie-tmp", zip_name())),
    )
    .unwrap();
    install(&d).unwrap();
    assert!(d.join("ai-engineer-nayfall").symlink_metadata().is_err());
    assert!(
        d.join("ai-engineer-nayfall_0.1.0.zip")
            .symlink_metadata()
            .is_err()
    );
    assert_eq!(
        std::fs::read(outside.join("victim.zip")).unwrap(),
        b"victim"
    );
    assert_eq!(
        std::fs::read(outside.join("real/info.json")).unwrap(),
        b"{}"
    );
    assert_eq!(std::fs::read(d.join(zip_name())).unwrap(), MOD_ZIP);
    let _ = std::fs::remove_dir_all(&d);
    let _ = std::fs::remove_dir_all(&outside);
}

#[test]
fn temporary_files_are_exclusive_with_random_names_and_cleaned_up() {
    let d = temp("temp");
    let a = Temp::create(&d, b"a").unwrap();
    let b = Temp::create(&d, b"b").unwrap();
    assert_ne!(a.path, b.path);
    assert_eq!(std::fs::read(&a.path).unwrap(), b"a");
    let (pa, pb) = (a.path.clone(), b.path.clone());
    drop(a);
    assert!(!pa.exists(), "dropped unless renamed into place");
    b.persist(&d.join("final")).unwrap();
    assert!(!pb.exists());
    assert_eq!(std::fs::read(d.join("final")).unwrap(), b"b");
    assert!(Temp::create(&d.join("missing"), b"x").is_err());
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn a_failure_after_publishing_puts_everything_back() {
    for stage in [Stage::PublishZip, Stage::PublishList] {
        let d = temp(&format!("rollback-{stage:?}"));
        std::fs::create_dir_all(d.join("ai-engineer-nayfall")).unwrap();
        std::fs::write(d.join("ai-engineer-nayfall/info.json"), b"{}").unwrap();
        std::fs::write(d.join("ai-engineer-nayfall_0.1.0.zip"), b"old").unwrap();
        // A copy under the new zip's own name (a reinstall of this version).
        std::fs::write(d.join(zip_name()), b"same-name").unwrap();
        let list = r#"{"mods":[{"name":"base","enabled":true},{"name":"ai-engineer-nayfall","enabled":false}]}"#;
        std::fs::write(d.join("mod-list.json"), list).unwrap();
        let before = names(&d);
        let err = install_with(&d, MOD_ZIP, &mut |s| {
            if s == stage {
                Err("disk full".into())
            } else {
                Ok(())
            }
        })
        .unwrap_err();
        assert_eq!(err.text, "disk full");
        assert_eq!(
            names(&d),
            before,
            "{stage:?}: nothing left behind, nothing lost"
        );
        assert_eq!(
            std::fs::read(d.join("ai-engineer-nayfall_0.1.0.zip")).unwrap(),
            b"old"
        );
        assert_eq!(std::fs::read(d.join(zip_name())).unwrap(), b"same-name");
        assert_eq!(
            std::fs::read(d.join("ai-engineer-nayfall/info.json")).unwrap(),
            b"{}"
        );
        assert_eq!(
            std::fs::read_to_string(d.join("mod-list.json")).unwrap(),
            list
        );
        let _ = std::fs::remove_dir_all(&d);
    }
}

#[test]
fn saving_the_zip_into_a_folder_reuses_an_identical_file_and_never_overwrites_another() {
    let d = temp("unique");
    let first = write_zip(&d).unwrap();
    assert_eq!(first, d.join(zip_name()));
    assert_eq!(write_zip(&d).unwrap(), first, "identical: reused");
    assert_eq!(names(&d).len(), 1, "{:?}", names(&d));
    std::fs::write(&first, b"someone else's file").unwrap();
    let second = write_zip(&d).unwrap();
    assert_eq!(
        second,
        d.join(format!("ai-engineer-nayfall_{} (2).zip", crate::VERSION))
    );
    assert_eq!(std::fs::read(&first).unwrap(), b"someone else's file");
    assert_eq!(std::fs::read(&second).unwrap(), MOD_ZIP);
    assert_eq!(
        write_zip(&d).unwrap(),
        second,
        "the (2) copy is identical: reused"
    );
    std::fs::write(&second, b"also different").unwrap();
    let third = write_zip(&d).unwrap();
    assert_eq!(
        third,
        d.join(format!("ai-engineer-nayfall_{} (3).zip", crate::VERSION))
    );
    assert!(
        !names(&d).iter().any(|n| n.starts_with(".aie-")),
        "{:?}",
        names(&d)
    );
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn a_reinstall_keeps_the_current_zip_visible_until_the_atomic_replace() {
    let d = temp("visible");
    std::fs::write(d.join(zip_name()), b"current").unwrap();
    let target = d.join(zip_name());
    let seen = std::cell::RefCell::new(Vec::new());
    install_with(&d, MOD_ZIP, &mut |s| {
        if s != Stage::Probe {
            seen.borrow_mut().push((s, std::fs::read(&target).ok()));
        }
        Ok(())
    })
    .unwrap();
    // Before the zip was published the old file was still in place; afterwards it is the new one.
    assert_eq!(
        seen.borrow()[0],
        (Stage::PublishZip, Some(b"current".to_vec()))
    );
    assert_eq!(
        seen.borrow()[1],
        (Stage::PublishList, Some(MOD_ZIP.to_vec()))
    );
    assert!(
        !names(&d).iter().any(|n| n.starts_with(".aie-")),
        "{:?}",
        names(&d)
    );
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn a_rollback_names_what_it_could_not_put_back() {
    let d = temp("stuck");
    std::fs::write(d.join("ai-engineer-nayfall_0.1.0.zip"), b"old").unwrap();
    let dir = d.clone();
    let err = install_with(&d, MOD_ZIP, &mut |s| {
        if s == Stage::PublishList {
            // Someone removes the backup before the failure: it can't be restored, and the error says so.
            for n in names(&dir).iter().filter(|n| n.starts_with(".aie-old-")) {
                std::fs::remove_dir_all(dir.join(n)).unwrap();
            }
            return Err("disk full".into());
        }
        Ok(())
    })
    .unwrap_err();
    let err = err.say(false, false).0;
    assert!(err.starts_with("disk full; couldn't put back:"), "{err}");
    assert!(err.contains("ai-engineer-nayfall_0.1.0.zip"), "{err}");
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn only_one_install_runs_at_a_time_and_a_stale_lock_is_taken_over() {
    let d = temp("lock");
    let lock = d.join(".aie-install.lock");
    std::fs::write(&lock, format!("{} {}", std::process::id(), now_secs())).unwrap();
    let err = install(&d).unwrap_err();
    assert!(err.contains("Another install is running"), "{err}");
    assert!(lock.exists(), "a live lock isn't touched");
    assert!(!d.join(zip_name()).exists());
    // A lock of a process that is gone, or very old, is stale.
    let stale = if cfg!(unix) {
        format!("2147483646 {}", now_secs())
    } else {
        format!("1 {}", now_secs() - 2 * STALE_AFTER_SECS)
    };
    std::fs::write(&lock, stale).unwrap();
    install(&d).unwrap();
    assert!(!lock.exists(), "released");
    assert!(d.join(zip_name()).exists());
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn an_entry_that_only_differs_in_case_from_the_new_zip_is_refused() {
    let d = temp("case");
    let odd = d.join(zip_name().to_uppercase());
    std::fs::write(&odd, b"someone's").unwrap();
    let err = install(&d).unwrap_err();
    assert!(
        err.contains("already exists") && err.contains("move or remove"),
        "{err}"
    );
    assert_eq!(std::fs::read(&odd).unwrap(), b"someone's");
    assert!(!d.join("mod-list.json").exists());
    assert!(
        !names(&d).iter().any(|n| n.starts_with(".aie-")),
        "{:?}",
        names(&d)
    );
    let _ = std::fs::remove_dir_all(&d);
}

#[cfg(any(target_os = "linux", windows))]
#[test]
fn the_no_replace_rename_never_replaces() {
    let d = temp("noreplace");
    std::fs::write(d.join("a"), b"a").unwrap();
    std::fs::write(d.join("b"), b"b").unwrap();
    let err = rename_noreplace(&d.join("a"), &d.join("b")).unwrap_err();
    assert_eq!(err.kind(), std::io::ErrorKind::AlreadyExists);
    assert_eq!(std::fs::read(d.join("b")).unwrap(), b"b");
    rename_noreplace(&d.join("a"), &d.join("c")).unwrap();
    assert_eq!(std::fs::read(d.join("c")).unwrap(), b"a");
    assert!(!d.join("a").exists());
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn the_original_mod_is_disabled_and_never_deleted() {
    let d = temp("original");
    std::fs::create_dir_all(d.join("ai-engineer")).unwrap();
    std::fs::write(d.join("ai-engineer/info.json"), b"{}").unwrap();
    std::fs::write(d.join("ai-engineer_0.2.0.zip"), b"original").unwrap();
    std::fs::write(
        d.join("mod-list.json"),
        r#"{"mods":[{"name":"base","enabled":true},{"name":"ai-engineer","enabled":true}]}"#,
    )
    .unwrap();
    let done = install(&d).unwrap();
    assert!(done.disabled_original);
    assert!(done.removed.is_empty());
    assert_eq!(
        std::fs::read(d.join("ai-engineer/info.json")).unwrap(),
        b"{}"
    );
    assert_eq!(
        std::fs::read(d.join("ai-engineer_0.2.0.zip")).unwrap(),
        b"original"
    );
    let list: Value =
        serde_json::from_str(&std::fs::read_to_string(d.join("mod-list.json")).unwrap()).unwrap();
    assert_eq!(
        list,
        json!({"mods":[{"name":"base","enabled":true},{"name":"ai-engineer","enabled":false},{"name":"ai-engineer-nayfall","enabled":true}]})
    );
    assert!(install_text(&done).contains("original AI Engineer was disabled"));
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn the_same_version_with_other_bytes_is_another_build() {
    let d = temp("build");
    install(&d).unwrap();
    assert!(!status(&d).mismatch());
    let zip = d.join(zip_name());
    let mut other = MOD_ZIP.to_vec();
    *other.last_mut().unwrap() ^= 1;
    // Same size, another time: looked at again.
    std::fs::write(&zip, &other).unwrap();
    let later = std::time::SystemTime::now() + std::time::Duration::from_secs(5);
    let set = |t| {
        std::fs::File::options()
            .write(true)
            .open(&zip)
            .unwrap()
            .set_modified(t)
            .unwrap()
    };
    set(later);
    assert!(status(&d).mismatch(), "same size");
    assert!(status_text(&status(&d)).contains("another build"));
    std::fs::write(&zip, b"shorter").unwrap();
    assert!(status(&d).mismatch());
    std::fs::write(&zip, MOD_ZIP).unwrap();
    assert!(!status(&d).mismatch());
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn installing_what_is_already_there_writes_nothing() {
    let d = temp("already");
    install(&d).unwrap();
    let old = std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_000_000);
    for f in [zip_name(), "mod-list.json".into()] {
        std::fs::File::options()
            .write(true)
            .open(d.join(f))
            .unwrap()
            .set_modified(old)
            .unwrap();
    }
    let again = install(&d).unwrap();
    for f in [zip_name(), "mod-list.json".into()] {
        assert_eq!(
            std::fs::metadata(d.join(&f)).unwrap().modified().unwrap(),
            old,
            "{f}"
        );
    }
    assert!(again.removed.is_empty(), "{:?}", again.removed);
    assert!(install_text(&again).contains("already installed"));
    let _ = std::fs::remove_dir_all(&d);
}

/// As Factorio holds a mod's zip: others may read it, nobody may replace or delete it.
#[cfg(windows)]
fn held(path: &Path) -> std::fs::File {
    use std::os::windows::fs::OpenOptionsExt;
    std::fs::File::options()
        .read(true)
        .share_mode(1)
        .open(path)
        .unwrap()
}

#[cfg(windows)]
#[test]
fn a_zip_held_open_is_refused_in_words_and_nothing_is_left_behind() {
    // This version's zip (another build), then an older version's.
    for name in [zip_name(), format!("{MOD_NAME}_0.2.79.zip")] {
        let d = temp(&format!("held-{name}"));
        std::fs::write(d.join(&name), b"the old build").unwrap();
        let before = names(&d);
        let open = held(&d.join(&name));
        install_with(&d, MOD_ZIP, &mut |s| panic!("{s:?}: it went past the look")).unwrap_err();
        assert_eq!(names(&d), before, "{name}");
        let err = install(&d).unwrap_err();
        assert!(err.contains("Nothing was changed"), "{err}");
        assert!(!err.contains("os error"), "{err}");
        assert_eq!(names(&d), before, "{name}");
        drop(open);
        assert_eq!(std::fs::read(d.join(&name)).unwrap(), b"the old build");
        install(&d).unwrap();
        assert_eq!(names(&d), [zip_name(), "mod-list.json".into()]);
        let _ = std::fs::remove_dir_all(&d);
    }
}

#[cfg(windows)]
#[test]
fn a_held_zip_with_the_same_bytes_is_already_installed() {
    let d = temp("held-same");
    install(&d).unwrap();
    let open = held(&d.join(zip_name()));
    install(&d).unwrap();
    assert_eq!(names(&d), [zip_name(), "mod-list.json".into()]);
    drop(open);
    let _ = std::fs::remove_dir_all(&d);
}

#[cfg(windows)]
#[test]
fn a_read_only_zip_of_ours_is_replaced() {
    let d = temp("readonly");
    let zip = d.join(zip_name());
    std::fs::write(&zip, b"the old build").unwrap();
    let mut p = std::fs::metadata(&zip).unwrap().permissions();
    p.set_readonly(true);
    std::fs::set_permissions(&zip, p).unwrap();
    install(&d).unwrap();
    assert_eq!(std::fs::read(&zip).unwrap(), MOD_ZIP);
    assert_eq!(names(&d), [zip_name(), "mod-list.json".into()]);
    let _ = std::fs::remove_dir_all(&d);
}

/// Nothing in the mods folder may be what Factorio reads as a mod under a name that isn't one: it wouldn't start.
fn the_game_would_start(d: &Path) {
    for name in names(d) {
        let ours = name.starts_with(".aie") || name.contains(MOD_NAME);
        let mods_own = name
            .strip_prefix(&format!("{MOD_NAME}_"))
            .and_then(|r| r.strip_suffix(".zip"))
            .is_some_and(is_version);
        assert!(!ours || !name.ends_with(".zip") || mods_own, "{name}");
        assert!(
            !name.starts_with(".aie") || !d.join(&name).join("info.json").exists(),
            "{name}"
        );
    }
}

#[test]
fn a_refusal_at_any_stage_leaves_the_folder_as_it_was_and_is_said_for_the_person() {
    let d = temp("refused");
    std::fs::write(d.join(zip_name()), b"the old build").unwrap();
    std::fs::write(d.join(format!("{MOD_NAME}_0.2.79.zip")), b"older").unwrap();
    std::fs::create_dir_all(d.join(MOD_NAME)).unwrap();
    std::fs::write(d.join(MOD_NAME).join("info.json"), b"{}").unwrap();
    let before = names(&d);
    let target = d.join(zip_name());
    for at in [Stage::Probe, Stage::PublishZip, Stage::PublishList] {
        for (windows, running, says) in [
            (true, true, "Factorio is open and is using the mod"),
            (true, false, "Another program may be using it"),
            (false, true, "Check that you can write to the mods folder"),
        ] {
            let err = install_with(&d, MOD_ZIP, &mut |s| {
                the_game_would_start(&d);
                if s == at {
                    Err(Fail::io(
                        &target,
                        std::io::ErrorKind::PermissionDenied.into(),
                    ))
                } else {
                    Ok(())
                }
            })
            .unwrap_err();
            let (words, raw) = err.say(running, windows);
            assert!(words.contains(says), "{words}");
            assert!(words.ends_with("Nothing was changed."), "{words}");
            assert!(raw.unwrap().contains(&zip_name()));
            assert_eq!(names(&d), before, "{at:?}");
            assert_eq!(std::fs::read(&target).unwrap(), b"the old build");
        }
    }
    install(&d).unwrap();
    assert_eq!(names(&d), [zip_name(), "mod-list.json".into()]);
    let _ = std::fs::remove_dir_all(&d);
}

fn loose(entry: &str) -> String {
    format!(".aie-old-{}-{entry}", "0a".repeat(16))
}

#[test]
fn looking_at_the_folder_removes_what_stops_the_game_and_nothing_else() {
    let d = temp("leftover");
    let (zip, folder) = (loose(&zip_name()), loose(MOD_NAME));
    let keep = [".aie-old-notes.zip".to_string(), loose("other_1.0.0.zip")];
    for f in keep.iter().chain([&zip]) {
        std::fs::write(d.join(f), b"x").unwrap();
    }
    std::fs::create_dir_all(d.join(&folder)).unwrap();
    std::fs::write(d.join(&folder).join("info.json"), b"mine").unwrap();
    assert!(status(&d).leftover.is_empty());
    assert!(!d.join(&zip).exists() && !d.join(&folder).exists());
    for f in &keep {
        assert!(d.join(f).exists(), "{f}");
    }
    // The folder isn't deleted: it is where the game doesn't look, until an installation works.
    let holder = names(&d)
        .into_iter()
        .find(|n| d.join(n).is_dir())
        .expect("a holder");
    let kept = d.join(&holder).join(format!("{folder}.aside"));
    assert_eq!(std::fs::read(kept.join("info.json")).unwrap(), b"mine");
    install(&d).unwrap();
    assert!(!d.join(&holder).exists());
    let _ = std::fs::remove_dir_all(&d);
}

#[cfg(windows)]
#[test]
fn a_leftover_that_cant_be_deleted_is_named() {
    let d = temp("leftover-held");
    let zip = loose(&zip_name());
    std::fs::write(d.join(&zip), b"x").unwrap();
    let open = held(&d.join(&zip));
    let s = status(&d);
    assert_eq!(s.leftover, [zip.as_str()]);
    assert!(s.blocker().unwrap().contains(&zip));
    assert!(status_text(&s).contains("delete it with Factorio closed"));
    drop(open);
    assert!(status(&d).leftover.is_empty());
    assert!(names(&d).is_empty());
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn a_second_copy_of_the_zip_isnt_written_into_a_mods_folder() {
    let d = temp("friends-in-mods");
    install(&d).unwrap();
    std::fs::write(d.join(zip_name()), b"another build").unwrap();
    assert!(write_zip(&d).unwrap_err().contains("mods folder"));
    the_game_would_start(&d);
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn the_words_follow_what_is_installed_and_whether_a_game_is_open() {
    let mut s = status(Path::new("/nowhere"));
    (s.running, s.installed) = (false, vec![crate::VERSION.into()]);
    assert_eq!((s.warning(), s.running_note()), (None, None));
    s.other_build = true;
    assert!(
        s.warning()
            .unwrap()
            .contains("another build than this app's")
    );
    s.running = true;
    assert!(s.running_note().unwrap().starts_with("Factorio is open"));
}

#[test]
fn a_copy_with_a_higher_number_is_replaced_and_said_and_its_pin_goes() {
    let d = temp("higher");
    let higher = "ai-engineer-nayfall_999.0.0.zip";
    std::fs::write(d.join(higher), b"test build").unwrap();
    std::fs::write(
        d.join("mod-list.json"),
        r#"{"mods":[{"name":"ai-engineer-nayfall","enabled":true,"version":"999.0.0"},{"name":"other","enabled":true,"version":"1.0.0"}]}"#,
    )
    .unwrap();
    let before = status(&d);
    assert!(before.mismatch());
    let warning = before.warning().unwrap();
    assert!(
        warning.contains("999.0.0 is installed, a higher number"),
        "{warning}"
    );
    let done = install(&d).unwrap();
    assert_eq!(done.replaced_newer, vec!["999.0.0".to_string()]);
    assert!(!d.join(higher).exists());
    let said = format!(
        "999.0.0 (a higher number than this app's: a test build, or a newer release) is replaced by {}.",
        crate::VERSION
    );
    assert!(installed_words(&done, false).contains(&said));
    assert!(install_text(&done).contains(&said));
    let list: Value =
        serde_json::from_str(&std::fs::read_to_string(d.join("mod-list.json")).unwrap()).unwrap();
    assert_eq!(
        list,
        json!({"mods":[{"name":"ai-engineer-nayfall","enabled":true},{"name":"other","enabled":true,"version":"1.0.0"}]})
    );
    assert!(!status(&d).mismatch());
    // A pin alone, left by hand.
    std::fs::write(
        d.join("mod-list.json"),
        r#"{"mods":[{"name":"ai-engineer-nayfall","enabled":true,"version":"999.0.0"}]}"#,
    )
    .unwrap();
    let pinned = status(&d).warning().unwrap();
    assert!(
        pinned.contains("pins the mod to version 999.0.0"),
        "{pinned}"
    );
    install(&d).unwrap();
    assert!(!status(&d).mismatch());
    let _ = std::fs::remove_dir_all(&d);
}

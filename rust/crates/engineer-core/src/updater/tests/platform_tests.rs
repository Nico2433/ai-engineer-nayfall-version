//! Where updating is on, per platform.
use super::*;

// ---- where updating is on --------------------------------------------------------------------------------------------

#[test]
fn only_a_self_managed_user_owned_bundle_updates_itself() {
    assert!(is_system_path(Path::new("/usr/bin")));
    assert!(is_system_path(Path::new("/opt/ai-engineer")));
    assert!(is_system_path(Path::new("/nix/store/abc-ai-engineer/bin")));
    assert!(is_system_path(Path::new(
        r"\\?\C:\Program Files\AI Engineer"
    )));
    assert!(!is_system_path(Path::new(
        "/home/me/.local/share/ai-engineer/app"
    )));
    assert!(!is_system_path(Path::new(
        r"C:\Users\me\AppData\Local\AI Engineer"
    )));
    let why = InstallLayout::detect(&ConfigOptions::default()).unwrap_err();
    assert!(
        why.contains("isn't an installed release bundle") || why.contains("package manager"),
        "{why}"
    );
}

#[test]
fn the_target_and_file_names_follow_the_platform() {
    assert_eq!(
        exe_name("ai-engineer", "x86_64-pc-windows-gnu"),
        "ai-engineer.exe"
    );
    assert_eq!(exe_name("ai-engineer", LINUX), "ai-engineer");
    assert_eq!(
        manifest_asset(LINUX),
        "manifest-x86_64-unknown-linux-gnu.json"
    );
    assert!(["x86_64-unknown-linux-gnu", "x86_64-pc-windows-gnu"].contains(&current_target()));
}

// ---- the whole chain, established or refused -------------------------------------------------------------------------

#[test]
fn a_relative_or_unresolvable_settings_folder_is_refused_not_guessed() {
    // A relative path is not a trusted chain, whatever it points at.
    let rel = InstallLayout::new(
        install("rel").bundle,
        PathBuf::from("relative-home/updates"),
    );
    let e = rel.verify().unwrap_err();
    assert!(e.contains("isn't an absolute path"), "{e}");
    assert!(
        trusted_chain(Path::new("relative-home"))
            .unwrap_err()
            .contains("isn't an absolute path")
    );
    // canonical_dir turns a relative folder into the absolute one, and refuses one that can't be resolved or is empty.
    let d = temp("rel-home");
    // (Unix only: a relative path to a folder is built from the root, which has no single Windows spelling.)
    #[cfg(unix)]
    {
        let here = std::env::current_dir().unwrap();
        let relative = d.strip_prefix("/").unwrap();
        let up: PathBuf = std::iter::repeat_n("..", here.components().count() - 1).collect();
        assert_eq!(
            canonical_dir(&up.join(relative)).unwrap(),
            d.canonicalize().unwrap()
        );
    }
    assert!(
        canonical_dir(&d.join("not-there"))
            .unwrap_err()
            .contains("can't be resolved")
    );
    assert!(canonical_dir(Path::new("")).is_err());
    // A path with `..` or a link in it is not canonical, so it is not the chain that was judged.
    let inner = d.join("a");
    std::fs::create_dir_all(&inner).unwrap();
    assert!(
        trusted_chain(&inner.join("..").join("a"))
            .unwrap_err()
            .contains("canonical")
    );
}

#[cfg(unix)]
#[test]
fn a_group_writable_ancestor_anywhere_up_the_chain_is_refused() {
    use std::os::unix::fs::PermissionsExt;
    let outer = temp("grp");
    let deep = outer.join("a").join("b").join("c");
    std::fs::create_dir_all(&deep).unwrap();
    assert!(trusted_chain(&deep).is_ok());
    for (dir, mode) in [
        (outer.clone(), 0o775),
        (outer.join("a"), 0o770 | 0o020),
        (outer.join("a").join("b"), 0o777),
    ] {
        let before = std::fs::metadata(&dir).unwrap().permissions().mode();
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(mode)).unwrap();
        let e = trusted_chain(&deep).unwrap_err();
        assert!(
            e.contains("can be changed by other users") && e.contains(&dir.display().to_string()),
            "{mode:o}: {e}"
        );
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(before & 0o7777)).unwrap();
    }
    assert!(trusted_chain(&deep).is_ok());
}

#[cfg(unix)]
#[test]
fn an_ancestor_that_cannot_be_examined_is_untrusted_not_skipped() {
    let me = 1000;
    let ok = |_: &Path| -> std::io::Result<(u32, u32)> { Ok((me, 0o755)) };
    assert!(check_unix_chain(Path::new("/h/u/.config"), me, &ok).is_ok());
    // The metadata of one ancestor fails (permission denied, a race): refused, and the message names it.
    let broken = |p: &Path| -> std::io::Result<(u32, u32)> {
        if p == Path::new("/h") {
            Err(std::io::Error::from(std::io::ErrorKind::PermissionDenied))
        } else {
            Ok((me, 0o755))
        }
    };
    let e = check_unix_chain(Path::new("/h/u/.config"), me, &broken).unwrap_err();
    assert!(
        e.contains("/h can't be examined") && e.contains("isn't trusted"),
        "{e}"
    );
    // The folder itself failing is refused too.
    let none = |_: &Path| -> std::io::Result<(u32, u32)> {
        Err(std::io::Error::from(std::io::ErrorKind::NotFound))
    };
    assert!(check_unix_chain(Path::new("/h/u"), me, &none).is_err());
    // Another user's folder, a world-writable non-sticky one: refused; root's and a sticky one: fine.
    let other = |p: &Path| -> std::io::Result<(u32, u32)> {
        Ok(if p == Path::new("/h") {
            (2000, 0o755)
        } else {
            (me, 0o755)
        })
    };
    assert!(
        check_unix_chain(Path::new("/h/u"), me, &other)
            .unwrap_err()
            .contains("can be changed by other users")
    );
    let rootdir = |p: &Path| -> std::io::Result<(u32, u32)> {
        Ok(if p == Path::new("/") {
            (0, 0o755)
        } else if p == Path::new("/tmp") {
            (0, 0o1777)
        } else {
            (me, 0o700)
        })
    };
    assert!(check_unix_chain(Path::new("/tmp/x"), me, &rootdir).is_ok());
}

pub(super) fn ace(kind: u8, flags: u8, mask: u32, sid: &str) -> AceInfo {
    AceInfo {
        kind,
        flags,
        mask,
        sid: sid.into(),
    }
}

pub(super) const ME: &str = "S-1-5-21-111-222-333-1001";

pub(super) const SYSTEM: &str = "S-1-5-18";

pub(super) const ADMINS: &str = "S-1-5-32-544";

pub(super) const TRUSTED_INSTALLER: &str =
    "S-1-5-80-956008885-3418522649-1831038044-1853292631-2271478464";

pub(super) const USERS: &str = "S-1-5-32-545";

pub(super) const AUTH_USERS: &str = "S-1-5-11";

pub(super) const EVERYONE: &str = "S-1-1-0";

pub(super) const CREATOR_OWNER: &str = "S-1-3-0";

pub(super) const FULL: u32 = 0x1F_01FF;

pub(super) const READ_EXEC: u32 = 0x1200A9;

#[test]
fn the_windows_acl_evaluation_allows_only_the_user_and_the_system_administrators() {
    // A typical user's profile folder: the user, SYSTEM and Administrators full, nothing else.
    let profile = [
        ace(0, 0x3, FULL, SYSTEM),
        ace(0, 0x3, FULL, ADMINS),
        ace(0, 0x3, FULL, ME),
    ];
    assert_eq!(acl_problem(ME, ME, &profile), None);
    // TrustedInstaller may own and hold full control (Program Files and friends).
    assert_eq!(
        acl_problem(
            TRUSTED_INSTALLER,
            ME,
            &[ace(0, 0x3, FULL, TRUSTED_INSTALLER)]
        ),
        None
    );
    assert_eq!(
        acl_problem(
            ADMINS,
            ME,
            &[ace(0, 0, FULL, ADMINS), ace(0, 0x3, READ_EXEC, USERS)]
        ),
        None,
        "read and execute for Users is fine"
    );
    // The stock C:\ entries: Authenticated Users may add subfolders to *this folder only* and get Modify on children only
    // (inherit-only): neither can replace what is already there.
    let stock_root = [
        ace(0, 0x3, FULL, SYSTEM),
        ace(0, 0x3, FULL, ADMINS),
        ace(0, 0, 0x4, AUTH_USERS),
        ace(0, 0xB, 0x1301BF, AUTH_USERS),
        ace(0, 0x0B, 0x1200A9, USERS),
    ];
    assert_eq!(acl_problem(TRUSTED_INSTALLER, ME, &stock_root), None);
    // CREATOR OWNER inherit-only (the usual one), and CREATOR OWNER that applies (it means the owner, who is trusted).
    assert_eq!(
        acl_problem(
            ME,
            ME,
            &[
                ace(0, 0xB, FULL, CREATOR_OWNER),
                ace(0, 0, FULL, CREATOR_OWNER)
            ]
        ),
        None
    );
}

#[test]
fn the_windows_acl_evaluation_refuses_anyone_else_who_can_replace_the_folder_or_change_who_can() {
    let base = || {
        vec![
            ace(0, 0x3, FULL, SYSTEM),
            ace(0, 0x3, FULL, ADMINS),
            ace(0, 0x3, FULL, ME),
        ]
    };
    // Each of the rights that lets someone remove, replace, or re-permission the folder, for Users, Authenticated Users, Everyone.
    for (name, mask) in [
        ("DELETE", 0x1_0000u32),
        ("WRITE_DAC", 0x4_0000),
        ("WRITE_OWNER", 0x8_0000),
        ("FILE_DELETE_CHILD", 0x40),
        ("GENERIC_WRITE", 0x4000_0000),
        ("GENERIC_ALL", 0x1000_0000),
        ("Modify", 0x1301BF),
        ("full control", FULL),
    ] {
        for sid in [USERS, AUTH_USERS, EVERYONE, "S-1-5-21-111-222-333-1002"] {
            let mut aces = base();
            aces.push(ace(0, 0, mask, sid));
            let p = acl_problem(ME, ME, &aces);
            assert!(
                p.as_deref().is_some_and(|t| t.contains(sid)),
                "{name} for {sid}: {p:?}"
            );
        }
    }
    // Adding subfolders, inherited by subfolders, is refused (this-folder-only was allowed above).
    for flags in [0x1u8, 0x2, 0x3] {
        let mut aces = base();
        aces.push(ace(0, flags, 0x4, AUTH_USERS));
        assert!(acl_problem(ME, ME, &aces).is_some(), "flags {flags:#x}");
    }
    // Owned by another user or by the Users group: the owner can rewrite the ACL.
    assert!(
        acl_problem("S-1-5-21-111-222-333-1002", ME, &base())
            .unwrap()
            .contains("owned by")
    );
    assert!(
        acl_problem(USERS, ME, &base())
            .unwrap()
            .contains("owned by")
    );
    // An entry kind that can't be judged (an object or callback ACE) means "can't establish".
    let mut aces = base();
    aces.push(ace(5, 0, 0, ""));
    assert!(
        acl_problem(ME, ME, &aces)
            .unwrap()
            .contains("can't be judged")
    );
    // A deny entry doesn't excuse a grant that is there.
    let mut aces = base();
    aces.push(ace(1, 0, 0x4_0000, USERS));
    aces.push(ace(0, 0, 0x4_0000, USERS));
    assert!(acl_problem(ME, ME, &aces).is_some());
    // Inherit-only grants to others don't apply to this folder.
    let mut aces = base();
    aces.push(ace(0, 0xB, FULL, USERS));
    assert_eq!(acl_problem(ME, ME, &aces), None);
}

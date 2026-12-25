//! What only Windows can say of the private folders (release.yml runs it there): an open one is closed with what it holds, and what a
//! link in it points at is left alone.
#![cfg(windows)]
use engineer_core::fsx::{acl_snapshot, ensure_private_dir, verify_private_dir};

/// An open folder with a file, a folder and a link to a file outside: closed with what it holds, the link's target as it was.
#[test]
fn an_open_folder_is_closed_with_what_it_holds_and_the_target_of_a_link_in_it_is_left_alone() {
    let name = |tag: &str| {
        std::env::temp_dir().join(format!("aie-{tag}-{}", uuid::Uuid::new_v4().simple()))
    };
    let (root, outside) = (name("close"), name("close-out"));
    // Plain folders: they take what the temporary folder hands down (more than this user alone).
    std::fs::create_dir_all(root.join("conv/home")).unwrap();
    std::fs::create_dir_all(&outside).unwrap();
    std::fs::write(root.join("conv/home/session"), "x").unwrap();
    std::fs::write(outside.join("login"), "x").unwrap();
    let linked =
        std::os::windows::fs::symlink_file(outside.join("login"), root.join("conv/home/login"))
            .is_ok();
    let target_before = acl_snapshot(&outside.join("login")).unwrap();
    assert!(
        verify_private_dir(&root.join("conv")).is_err(),
        "the folder started private: nothing is proved"
    );

    ensure_private_dir(&root.join("conv/home"), &root).unwrap();

    // The folders pass the same check a new one passes (owner, protected, this user's one entry).
    verify_private_dir(&root.join("conv")).unwrap();
    verify_private_dir(&root.join("conv/home")).unwrap();
    // The file that was there holds one entry too, this user's with full control.
    let (_, user, entries) = acl_snapshot(&root.join("conv/home/session")).unwrap();
    assert_eq!(entries.len(), 1, "{entries:?}");
    assert_eq!(
        (entries[0].0, entries[0].2, entries[0].3.as_str()),
        (0, 0x1f01ff, user.as_str()),
        "{entries:?}"
    );
    // What is made in it afterwards is this user's alone as well.
    std::fs::write(root.join("conv/home/later"), "x").unwrap();
    let (_, _, later) = acl_snapshot(&root.join("conv/home/later")).unwrap();
    assert!(later.iter().all(|e| e.3 == user), "{later:?}");
    // The file a link in it points at is as it was (a machine that may make no links proves nothing here).
    assert_eq!(acl_snapshot(&outside.join("login")).unwrap(), target_before);
    assert!(
        linked,
        "no link could be made here: the last line proved nothing"
    );
    let _ = std::fs::remove_dir_all(&root);
    let _ = std::fs::remove_dir_all(&outside);
}

//! The signed path and what it refuses.
use super::*;

// ---- the signed path -------------------------------------------------------------------------------------------------

#[tokio::test]
async fn a_signed_update_is_staged_then_switched_and_the_previous_bundle_is_kept_and_recorded() {
    let k = keys();
    let r = release(&k, "0.2.20", LINUX, "0.2.0", "new");
    let l = install("happy");
    assert_eq!(stage_ok(&k, &r, &l).await.unwrap(), "0.2.20");
    assert_eq!(l.pending().unwrap().action, Action::Update);
    assert_eq!(
        text(&l, "ai-engineer"),
        "old ai-engineer",
        "staging installs nothing"
    );
    let said = apply(&l, &k, None).unwrap();
    assert!(said.contains("0.2.19") && said.contains("0.2.20"), "{said}");
    assert_eq!(text(&l, "ai-engineer"), "new ai-engineer");
    assert_eq!(text(&l, "ai-engineer-desktop"), "new ai-engineer-desktop");
    let m = l.installed().unwrap();
    assert_eq!(m.version, "0.2.20");
    assert_eq!(
        m.files["ai-engineer"],
        sha256_hex(b"new ai-engineer"),
        "the record follows the new files"
    );
    assert_eq!(l.previous_version().as_deref(), Some("0.2.19"));
    assert_eq!(
        std::fs::read_to_string(l.previous().join("ai-engineer")).unwrap(),
        "old ai-engineer"
    );
    assert!(l.pending().is_none() && !l.interrupted() && !l.staging("0.2.20").exists());
    assert!(TxLock::take(&l.work).is_ok(), "the lock is released");
}

#[test]
fn the_placeholder_key_refuses_everything_and_a_wrong_key_refuses_the_signature() {
    let k = keys();
    let other = keys();
    let sig = sign(&k, b"{}");
    assert!(
        verify_manifest("", b"{}", &sig)
            .unwrap_err()
            .contains("placeholder")
    );
    assert!(
        verify_manifest(&other.public, b"{}", &sig)
            .unwrap_err()
            .contains("signature")
    );
    assert!(
        verify_manifest("not a key", b"{}", &sig)
            .unwrap_err()
            .contains("valid minisign key")
    );
    assert!(
        verify_manifest(&k.public, b"{}", "garbage")
            .unwrap_err()
            .contains("can't be read")
    );
    // The key built into the app is one the verifier reads (Ed25519), and a signature by any other key is refused.
    assert!(
        verify_manifest(UPDATE_PUBLIC_KEY, b"{}", "garbage")
            .unwrap_err()
            .contains("can't be read")
    );
}

#[tokio::test]
async fn a_manifest_signed_by_someone_else_or_changed_after_signing_is_not_staged() {
    let k = keys();
    let l = install("sig");
    let r = release(&keys(), "0.2.20", LINUX, "0.2.0", "evil");
    assert!(
        stage_ok(&k, &r, &l)
            .await
            .unwrap_err()
            .contains("signature")
    );
    let mut r = release(&k, "0.2.20", LINUX, "0.2.0", "new");
    let name = url(&manifest_asset(LINUX));
    let edited = String::from_utf8(r.fetch.0[&name].clone())
        .unwrap()
        .replace("\"version\": \"0.2.20\"", "\"version\": \"0.2.21\"");
    r.fetch.0.insert(name, edited.into_bytes());
    assert!(
        stage_ok(&k, &r, &l)
            .await
            .unwrap_err()
            .contains("signature")
    );
    assert!(l.pending().is_none() && !l.work.join("staging").join("0.2.20").exists());
}

#[tokio::test]
async fn wrong_target_downgrade_same_version_and_too_old_an_install_are_refused() {
    let k = keys();
    let l = install("rules");
    let r = release(&k, "0.2.20", "x86_64-pc-windows-gnu", "0.2.0", "w");
    assert!(
        stage_ok(&k, &r, &l)
            .await
            .unwrap_err()
            .contains("is for x86_64-pc-windows-gnu")
    );
    for v in ["0.2.18", "0.2.19", "0.1.0"] {
        let e = stage_ok(&k, &release(&k, v, LINUX, "0.0.1", "old"), &l)
            .await
            .unwrap_err();
        assert!(
            e.contains("not newer") && e.contains("rollback"),
            "{v}: {e}"
        );
    }
    assert!(
        stage_ok(&k, &release(&k, "0.3.0", LINUX, "0.2.25", "new"), &l)
            .await
            .unwrap_err()
            .contains("0.2.25 or newer")
    );
    assert!(l.pending().is_none());
}

#[test]
fn a_version_is_x_y_z_and_nothing_else_because_it_becomes_a_folder_name() {
    for good in ["0.2.20", "10.0.1", "0.0.0"] {
        assert!(strict_version(good).is_some(), "{good}");
    }
    for bad in [
        "v0.2.20",
        "0.2.20-evil",
        "0.2.20+1",
        "0.2",
        "0.2.20.1",
        "01.2.3",
        "0.2.20/../x",
        "../0.2.1",
        "0.2.",
        "",
        "0.2.-1",
        " 0.2.20",
        "0.2.20\n",
    ] {
        assert!(strict_version(bad).is_none(), "{bad:?}");
    }
    let k = keys();
    for bad in ["0.2.20-evil", "0.2.20/../../x", "v0.2.20"] {
        let m = Manifest {
            schema: 1,
            version: bad.into(),
            target: LINUX.into(),
            min_version: "0.1.0".into(),
            files: vec![],
        };
        let bytes = serde_json::to_vec(&m).unwrap();
        assert!(
            verify_manifest(&k.public, &bytes, &sign(&k, &bytes))
                .unwrap_err()
                .contains("plain version"),
            "{bad}"
        );
    }
}

#[tokio::test]
async fn what_the_release_offers_must_be_what_the_app_expects() {
    let k = keys();
    let l = install("shape");
    let mut r = release(&k, "0.2.20", LINUX, "0.2.0", "new");
    r.json["assets"][0]["browser_download_url"] = json!("https://evil.example/ai-engineer");
    assert!(
        stage_ok(&k, &r, &l)
            .await
            .unwrap_err()
            .contains("isn't hosted")
    );
    let mut r = release(&k, "0.2.20", LINUX, "0.2.0", "new");
    r.json["tag_name"] = json!("v0.2.30");
    assert!(stage_ok(&k, &r, &l).await.unwrap_err().contains("disagree"));
    let mut r = release(&k, "0.2.20", LINUX, "0.2.0", "new");
    r.json["prerelease"] = json!(true);
    assert!(
        stage_ok(&k, &r, &l)
            .await
            .unwrap_err()
            .contains("pre-release")
    );
    let mut m: Manifest = serde_json::from_slice(
        &release(&k, "0.2.20", LINUX, "0.2.0", "n").fetch.0[&url(&manifest_asset(LINUX))],
    )
    .unwrap();
    m.files[0].name = "../escape".into();
    let bytes = serde_json::to_vec(&m).unwrap();
    assert!(
        verify_manifest(&k.public, &bytes, &sign(&k, &bytes))
            .unwrap_err()
            .contains("isn't part of a bundle")
    );
    m.files[0].name = "ai-engineer".into();
    m.files.pop();
    m.files.pop();
    let bytes = serde_json::to_vec(&m).unwrap();
    assert!(
        verify_manifest(&k.public, &bytes, &sign(&k, &bytes))
            .unwrap_err()
            .contains("no ai-engineer-desktop")
    );
    // An install whose record has no inventory can't be backed up or checked: it doesn't update.
    let bare = install("bare");
    std::fs::write(
        bare.bundle.join(MARKER),
        r#"{"version":"0.2.19","target":"x86_64-unknown-linux-gnu"}"#,
    )
    .unwrap();
    assert!(
        stage_ok(&k, &release(&k, "0.2.20", LINUX, "0.2.0", "n"), &bare)
            .await
            .unwrap_err()
            .contains("no valid bundle record")
    );
}

#[test]
fn redirects_of_a_release_asset_go_only_to_the_release_asset_hosts() {
    assert!(allowed_redirect_host("objects.githubusercontent.com"));
    assert!(allowed_redirect_host(
        "release-assets.githubusercontent.com"
    ));
    for bad in [
        "raw.githubusercontent.com",
        "evil.githubusercontent.com",
        "githubusercontent.com",
        "github.com",
        "objects.githubusercontent.com.evil.example",
        "gist.githubusercontent.com",
    ] {
        assert!(!allowed_redirect_host(bad), "{bad}");
    }
}

// ---- tamper: caught as the bytes are copied --------------------------------------------------------------------------

#[tokio::test]
async fn a_tampered_download_is_refused_and_leaves_nothing_staged() {
    let k = keys();
    let l = install("tamper");
    let mut r = release(&k, "0.2.20", LINUX, "0.2.0", "new");
    let a = url("ai-engineer-0.2.20");
    let len = r.fetch.0[&a].len();
    r.fetch.0.insert(a.clone(), vec![b'x'; len]);
    assert!(stage_ok(&k, &r, &l).await.unwrap_err().contains("checksum"));
    assert!(
        l.pending().is_none()
            && !l.staging("0.2.20").exists()
            && !l.work.join("staging/0.2.20.partial").exists()
    );
    r.fetch.0.insert(a, b"short".to_vec());
    assert!(stage_ok(&k, &r, &l).await.is_err());
}

#[tokio::test]
async fn a_file_changed_after_staging_is_caught_while_it_is_copied_and_the_previous_version_is_put_back()
 {
    let (k, l) = staged("tamper-staged").await;
    // The size is the manifest's, the content isn't: the first file goes in, the second fails its hash as it is written.
    let f = l.staging("0.2.20").join("ai-engineer-desktop");
    let n = std::fs::read(&f).unwrap().len();
    std::fs::write(&f, vec![b'y'; n]).unwrap();
    let e = apply(&l, &k, None).unwrap_err();
    assert!(
        e.contains("checksum") && e.contains("previous version was put back"),
        "{e}"
    );
    assert_eq!(text(&l, "ai-engineer"), "old ai-engineer");
    assert_eq!(text(&l, "ai-engineer-desktop"), "old ai-engineer-desktop");
    assert_eq!(l.installed().unwrap().version, "0.2.19");
    assert!(!l.interrupted() && l.pending().is_none());
    // A different size is refused before anything is touched.
    let (k, l) = staged("tamper-size").await;
    std::fs::write(l.staging("0.2.20").join("ai-engineer"), b"x").unwrap();
    assert!(apply(&l, &k, None).unwrap_err().contains("wrong size"));
    assert!(!l.previous().exists(), "no backup was even started");
}

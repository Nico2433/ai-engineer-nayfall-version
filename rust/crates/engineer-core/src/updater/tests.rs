//! The updater against a TEST keypair made in memory (no private key is stored anywhere): the signed happy path, every
//! refusal (key, signature, target, version, tamper), what is pending and where it points, the file-system rules, the
//! interrupted switch, the backup's checks, rollback, and the lock.
use super::*;
use serde_json::json;
use std::collections::HashMap;

const REPO: &str = "Nico2433/ai-engineer-nayfall-version";
const LINUX: &str = "x86_64-unknown-linux-gnu";

struct Keys {
    public: String,
    secret: minisign::SecretKey,
    pk: minisign::PublicKey,
}

fn keys() -> Keys {
    let kp = minisign::KeyPair::generate_unencrypted_keypair().unwrap();
    Keys {
        public: kp.pk.to_base64(),
        secret: kp.sk,
        pk: kp.pk,
    }
}

fn sign(k: &Keys, data: &[u8]) -> String {
    minisign::sign(
        Some(&k.pk),
        &k.secret,
        std::io::Cursor::new(data),
        Some("test"),
        Some("test key"),
    )
    .unwrap()
    .to_string()
}

struct Mem(HashMap<String, Vec<u8>>);
impl Fetcher for Mem {
    async fn get(&self, url: &str, max: u64) -> Result<Vec<u8>, String> {
        let b = self
            .0
            .get(url)
            .cloned()
            .ok_or_else(|| format!("404 {url}"))?;
        if b.len() as u64 > max {
            return Err("too big".into());
        }
        Ok(b)
    }
}

fn url(name: &str) -> String {
    format!("https://github.com/{REPO}/releases/download/v9/{name}")
}

struct Release {
    json: Value,
    fetch: Mem,
}

/// A release of `version` for `target`, signed by `k`, with the files' content `body`.
fn release(k: &Keys, version: &str, target: &str, min: &str, body: &str) -> Release {
    let mut files = vec![];
    let mut fetch = HashMap::new();
    let mut assets = vec![];
    for base in ["ai-engineer", "ai-engineer-desktop", "README.md"] {
        let name = if base == "README.md" {
            base.to_string()
        } else {
            exe_name(base, target)
        };
        let bytes = format!("{body} {name}").into_bytes();
        let asset = format!("{name}-{version}");
        files.push(FileEntry {
            name: name.clone(),
            sha256: sha256_hex(&bytes),
            size: bytes.len() as u64,
            asset: asset.clone(),
        });
        fetch.insert(url(&asset), bytes);
        assets.push(json!({"name": asset, "browser_download_url": url(&asset)}));
    }
    let m = Manifest {
        schema: 1,
        version: version.into(),
        target: target.into(),
        min_version: min.into(),
        files,
    };
    let mname = manifest_asset(LINUX);
    let mbytes = serde_json::to_vec_pretty(&m).unwrap();
    fetch.insert(url(&mname), mbytes.clone());
    fetch.insert(
        url(&format!("{mname}.minisig")),
        sign(k, &mbytes).into_bytes(),
    );
    assets.push(json!({"name": mname, "browser_download_url": url(&mname)}));
    assets.push(json!({"name": format!("{mname}.minisig"), "browser_download_url": url(&format!("{mname}.minisig"))}));
    Release {
        json: json!({"tag_name": format!("v{version}"), "assets": assets}),
        fetch: Mem(fetch),
    }
}

fn temp(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("aie-updater-{tag}-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// An installed 0.2.19 bundle (with its record of every file's hash) and an empty work folder.
fn install(tag: &str) -> InstallLayout {
    let root = temp(tag);
    let bundle = root.join("bundle");
    std::fs::create_dir_all(&bundle).unwrap();
    // Windows wants the install folder's protected owner-only ACL (what `update secure` sets).
    #[cfg(windows)]
    crate::fsx::make_dir_private(&bundle).unwrap();
    let mut files = BTreeMap::new();
    for n in ["ai-engineer", "ai-engineer-desktop", "README.md"] {
        let body = format!("old {n}");
        std::fs::write(bundle.join(n), &body).unwrap();
        files.insert(n.to_string(), sha256_hex(body.as_bytes()));
    }
    write_marker(
        &bundle,
        &Marker {
            version: "0.2.19".into(),
            target: LINUX.into(),
            files,
        },
    )
    .unwrap();
    InstallLayout::new(bundle, root.join("work"))
}

fn text(l: &InstallLayout, n: &str) -> String {
    std::fs::read_to_string(l.bundle.join(n)).unwrap()
}

async fn stage_ok(k: &Keys, r: &Release, l: &InstallLayout) -> Result<String, String> {
    stage(&r.fetch, &k.public, &r.json, REPO, l, "0.2.19", LINUX).await
}

fn apply(l: &InstallLayout, k: &Keys, stop: Option<usize>) -> Result<String, String> {
    apply_pending(l, &k.public, LINUX, stop)
}

async fn staged(tag: &str) -> (Keys, InstallLayout) {
    let k = keys();
    let l = install(tag);
    stage_ok(&k, &release(&k, "0.2.20", LINUX, "0.2.0", "new"), &l)
        .await
        .unwrap();
    (k, l)
}

fn pending_json(l: &InstallLayout) -> Value {
    serde_json::from_slice(&std::fs::read(l.pending_path()).unwrap()).unwrap()
}

fn set_pending(l: &InstallLayout, v: Value) {
    std::fs::write(l.pending_path(), serde_json::to_vec(&v).unwrap()).unwrap();
}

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

fn ace(kind: u8, flags: u8, mask: u32, sid: &str) -> AceInfo {
    AceInfo {
        kind,
        flags,
        mask,
        sid: sid.into(),
    }
}

const ME: &str = "S-1-5-21-111-222-333-1001";
const SYSTEM: &str = "S-1-5-18";
const ADMINS: &str = "S-1-5-32-544";
const TRUSTED_INSTALLER: &str = "S-1-5-80-956008885-3418522649-1831038044-1853292631-2271478464";
const USERS: &str = "S-1-5-32-545";
const AUTH_USERS: &str = "S-1-5-11";
const EVERYONE: &str = "S-1-1-0";
const CREATOR_OWNER: &str = "S-1-3-0";
const FULL: u32 = 0x1F_01FF;
const READ_EXEC: u32 = 0x1200A9;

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

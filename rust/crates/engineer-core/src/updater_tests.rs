//! The updater against a TEST keypair made in memory (no private key is stored anywhere): the signed happy path, every
//! refusal (key, signature, target, version, tamper), the interrupted switch and the way back.
use super::*;
use serde_json::json;
use std::collections::HashMap;

const REPO: &str = "Nico2433/ai-engineer";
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
        let name = exe_name(base, target);
        let name = if base == "README.md" {
            base.to_string()
        } else {
            name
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
    let mbytes = serde_json::to_vec_pretty(&m).unwrap();
    let mname = manifest_asset(LINUX);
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

/// An installed 0.2.19 bundle and an empty work directory.
fn install(tag: &str) -> InstallLayout {
    let root = temp(tag);
    let bundle = root.join("bundle");
    std::fs::create_dir_all(&bundle).unwrap();
    for n in ["ai-engineer", "ai-engineer-desktop", "README.md"] {
        std::fs::write(bundle.join(n), format!("old {n}")).unwrap();
    }
    write_marker(
        &bundle,
        &Marker {
            version: "0.2.19".into(),
            target: LINUX.into(),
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

#[tokio::test]
async fn a_signed_update_is_staged_then_switched_and_the_previous_bundle_is_kept() {
    let k = keys();
    let r = release(&k, "0.2.20", LINUX, "0.2.0", "new");
    let l = install("happy");
    assert_eq!(stage_ok(&k, &r, &l).await.unwrap(), "0.2.20");
    assert_eq!(l.pending().unwrap().action, "update");
    assert_eq!(
        text(&l, "ai-engineer"),
        "old ai-engineer",
        "staging installs nothing"
    );
    let said = apply_pending(&l, &k.public, LINUX, None).unwrap();
    assert!(said.contains("0.2.19") && said.contains("0.2.20"), "{said}");
    assert_eq!(text(&l, "ai-engineer"), "new ai-engineer");
    assert_eq!(text(&l, "ai-engineer-desktop"), "new ai-engineer-desktop");
    assert_eq!(l.installed().unwrap().version, "0.2.20");
    assert_eq!(l.previous_version().as_deref(), Some("0.2.19"));
    assert_eq!(
        std::fs::read_to_string(l.previous().join("ai-engineer")).unwrap(),
        "old ai-engineer"
    );
    assert!(l.pending().is_none() && !l.journal_path().exists() && !l.staging("0.2.20").exists());
}

#[test]
fn the_placeholder_key_refuses_everything_and_a_wrong_key_refuses_the_signature() {
    let k = keys();
    let other = keys();
    let m = b"{}";
    let sig = sign(&k, m);
    assert!(
        verify_manifest("", m, &sig)
            .unwrap_err()
            .contains("placeholder")
    );
    assert!(
        verify_manifest(&other.public, m, &sig)
            .unwrap_err()
            .contains("signature")
    );
    assert!(
        verify_manifest("not a key", m, &sig)
            .unwrap_err()
            .contains("valid minisign key")
    );
    assert!(
        verify_manifest(&k.public, m, "garbage")
            .unwrap_err()
            .contains("can't be read")
    );
    // The real constant in the source is the placeholder.
    assert!(UPDATE_PUBLIC_KEY.is_empty());
}

#[tokio::test]
async fn a_manifest_signed_by_someone_else_or_changed_after_signing_is_not_staged() {
    let k = keys();
    let attacker = keys();
    let l = install("sig");
    let r = release(&attacker, "0.2.20", LINUX, "0.2.0", "evil");
    assert!(
        stage_ok(&k, &r, &l)
            .await
            .unwrap_err()
            .contains("signature")
    );
    // The manifest was edited after it was signed (a file's checksum swapped).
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
        let r = release(&k, v, LINUX, "0.0.1", "old");
        let e = stage_ok(&k, &r, &l).await.unwrap_err();
        assert!(
            e.contains("not newer") && e.contains("rollback"),
            "{v}: {e}"
        );
    }
    let r = release(&k, "0.3.0", LINUX, "0.2.25", "new");
    assert!(
        stage_ok(&k, &r, &l)
            .await
            .unwrap_err()
            .contains("0.2.25 or newer")
    );
    assert!(l.pending().is_none());
}

#[tokio::test]
async fn a_tampered_file_is_refused_when_downloaded_and_again_when_switching() {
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
    // A different size is caught before the checksum.
    r.fetch.0.insert(a, b"short".to_vec());
    assert!(stage_ok(&k, &r, &l).await.is_err());
    // Staged fine, then a file is changed on disk before the switch.
    let r = release(&k, "0.2.20", LINUX, "0.2.0", "new");
    stage_ok(&k, &r, &l).await.unwrap();
    let f = l.staging("0.2.20").join("ai-engineer-desktop");
    let n = std::fs::read(&f).unwrap().len();
    std::fs::write(&f, vec![b'y'; n]).unwrap();
    assert!(
        apply_pending(&l, &k.public, LINUX, None)
            .unwrap_err()
            .contains("checksum")
    );
    assert_eq!(
        text(&l, "ai-engineer"),
        "old ai-engineer",
        "nothing was installed"
    );
    assert_eq!(l.installed().unwrap().version, "0.2.19");
}

#[tokio::test]
async fn what_the_release_offers_must_be_what_the_app_expects() {
    let k = keys();
    let l = install("shape");
    // Hosted somewhere else.
    let mut r = release(&k, "0.2.20", LINUX, "0.2.0", "new");
    r.json["assets"][0]["browser_download_url"] = json!("https://evil.example/ai-engineer");
    assert!(
        stage_ok(&k, &r, &l)
            .await
            .unwrap_err()
            .contains("isn't hosted")
    );
    // The tag and the manifest disagree.
    let mut r = release(&k, "0.2.20", LINUX, "0.2.0", "new");
    r.json["tag_name"] = json!("v0.2.30");
    assert!(stage_ok(&k, &r, &l).await.unwrap_err().contains("disagree"));
    // A pre-release is never installed.
    let mut r = release(&k, "0.2.20", LINUX, "0.2.0", "new");
    r.json["prerelease"] = json!(true);
    assert!(
        stage_ok(&k, &r, &l)
            .await
            .unwrap_err()
            .contains("pre-release")
    );
    // A manifest that names a file outside the bundle.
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
}

#[tokio::test]
async fn an_interrupted_switch_leaves_a_launchable_version_and_recovery_restores_the_previous_one()
{
    let k = keys();
    let r = release(&k, "0.2.20", LINUX, "0.2.0", "new");
    let l = install("interrupt");
    stage_ok(&k, &r, &l).await.unwrap();
    // Dies after the first file (files are ordered as the manifest lists them).
    assert_eq!(
        apply_pending(&l, &k.public, LINUX, Some(1)).unwrap_err(),
        "interrupted"
    );
    assert!(l.journal_path().exists());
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
        "the marker moves last"
    );
    // The next look puts the previous version back whole.
    assert!(recover(&l).unwrap());
    assert_eq!(text(&l, "ai-engineer"), "old ai-engineer");
    assert_eq!(text(&l, "ai-engineer-desktop"), "old ai-engineer-desktop");
    assert!(!l.journal_path().exists() && l.pending().is_none());
    // And no stray temporary files are left in the bundle.
    assert!(
        std::fs::read_dir(&l.bundle)
            .unwrap()
            .flatten()
            .all(|e| !e.file_name().to_string_lossy().contains(".new"))
    );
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
    assert!(e.contains("connection lost"));
    assert!(l.pending().is_none());
    assert_eq!(text(&l, "ai-engineer"), "old ai-engineer");
    assert!(
        !l.work.join("staging").join("0.2.20.partial").exists(),
        "cleaned up"
    );
}

#[tokio::test]
async fn rollback_puts_the_previous_bundle_back_and_refuses_when_there_is_none() {
    let k = keys();
    let l = install("rollback");
    assert!(schedule_rollback(&l).unwrap_err().contains("no previous"));
    stage_ok(&k, &release(&k, "0.2.20", LINUX, "0.2.0", "new"), &l)
        .await
        .unwrap();
    apply_pending(&l, &k.public, LINUX, None).unwrap();
    assert_eq!(schedule_rollback(&l).unwrap(), "0.2.19");
    let said = apply_pending(&l, &k.public, LINUX, None).unwrap();
    assert!(said.contains("Went back from 0.2.20 to 0.2.19"), "{said}");
    assert_eq!(text(&l, "ai-engineer"), "old ai-engineer");
    assert_eq!(l.installed().unwrap().version, "0.2.19");
    assert!(l.pending().is_none() && !l.journal_path().exists());
    // The previous bundle is still there, so a rollback can be asked again.
    assert_eq!(l.previous_version().as_deref(), Some("0.2.19"));
    // An incomplete previous bundle is refused.
    std::fs::remove_file(l.previous().join("ai-engineer")).unwrap();
    assert!(schedule_rollback(&l).unwrap_err().contains("incomplete"));
}

#[tokio::test]
async fn an_interrupted_rollback_is_finished_by_recovery() {
    let k = keys();
    let l = install("rollback-int");
    stage_ok(&k, &release(&k, "0.2.20", LINUX, "0.2.0", "new"), &l)
        .await
        .unwrap();
    apply_pending(&l, &k.public, LINUX, None).unwrap();
    schedule_rollback(&l).unwrap();
    assert!(apply_pending(&l, &k.public, LINUX, Some(1)).is_err());
    assert!(recover(&l).unwrap());
    assert_eq!(text(&l, "ai-engineer"), "old ai-engineer");
    assert_eq!(l.installed().unwrap().version, "0.2.19");
}

#[test]
fn only_a_self_managed_user_writable_bundle_updates_itself() {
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
    // This test binary is no bundle (no marker next to it): updates are off, with the reason.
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

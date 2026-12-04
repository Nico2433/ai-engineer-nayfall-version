//! Self-update of an AppImage (`$APPIMAGE` set): the release's `AI-Engineer-<version>-x86_64.AppImage` and its `.minisig`
//! are downloaded, the signature is verified against the built-in key (`UPDATE_PUBLIC_KEY`; empty = refused, as for bundles),
//! and the file is written next to the running one (exclusive temp + rename, executable), never over a link.
//!
//! The AppImage has no manifest, so the signature's *trusted comment* (also covered by the signature) binds the file to its
//! version: `ai-engineer <version> appimage-x86_64`, which must equal the release tag's version (a replayed old signed file
//! can't pass as a new one). Downloads use the same fetcher as bundles: GitHub's release host first, redirects only to its
//! release-asset hosts. The running AppImage is not touched when the new file has another name (it stays as the way back).
use crate::updater::{Fetcher, MAX_FILE, MAX_SIGNATURE, asset_url, strict_version};
use crate::updater_fs::{is_link, trusted_chain, write_atomic};
use serde_json::Value;
use std::path::{Path, PathBuf};

/// The running AppImage file, when this process is one.
pub fn running_appimage() -> Option<PathBuf> {
    std::env::var_os("APPIMAGE")
        .filter(|a| !a.is_empty())
        .map(PathBuf::from)
}

pub fn appimage_asset(version: &str) -> String {
    format!("AI-Engineer-{version}-x86_64.AppImage")
}

/// What the signature must say about the file it signs.
pub fn trusted_comment(version: &str) -> String {
    format!("ai-engineer {version} appimage-x86_64")
}

/// Downloads, verifies and saves the release's AppImage next to `running`; returns its version and path.
pub async fn install_appimage<F: Fetcher>(
    fetcher: &F,
    public_key: &str,
    release: &Value,
    repo: &str,
    running: &Path,
    current: &str,
) -> Result<(String, PathBuf), String> {
    if release["draft"] == true || release["prerelease"] == true {
        return Err("The latest release is a draft or pre-release: not installing it.".into());
    }
    let key = public_key.trim();
    if key.is_empty() {
        return Err("This build has no update key built in (it is a placeholder until the owner creates real keys), so updates are refused.".into());
    }
    let pk = minisign_verify::PublicKey::from_base64(key).map_err(|_| {
        "The update key built into this app isn't a valid minisign key.".to_string()
    })?;
    let version = release["tag_name"]
        .as_str()
        .map(|t| t.trim_start_matches('v'))
        .filter(|v| strict_version(v).is_some())
        .ok_or("The release's tag isn't a plain version (x.y.z).")?
        .to_string();
    let (new, old) = (strict_version(&version), strict_version(current));
    if new.is_none() || old.is_none() || new <= old {
        return Err("The release isn't newer than this app: not installing it.".into());
    }
    let target = destination(running, &version)?;
    let name = appimage_asset(&version);
    let sig = fetcher
        .get(
            &asset_url(release, &format!("{name}.minisig"), repo)?,
            MAX_SIGNATURE,
        )
        .await?;
    let sig = minisign_verify::Signature::decode(&String::from_utf8_lossy(&sig))
        .map_err(|_| "The AppImage's signature can't be read.".to_string())?;
    let bytes = fetcher
        .get(&asset_url(release, &name, repo)?, MAX_FILE)
        .await?;
    pk.verify(&bytes, &sig, false).map_err(|_| {
        "The AppImage's signature is not valid for this app's key: not installing.".to_string()
    })?;
    if sig.trusted_comment() != trusted_comment(&version) {
        return Err(
            "The AppImage's signature is for a different version or file: not installing.".into(),
        );
    }
    // Checked again after the (long) download.
    let target_again = destination(running, &version)?;
    if target_again != target {
        return Err("The AppImage's folder changed during the download: not installing.".into());
    }
    write_atomic(&target, &bytes, true)?;
    Ok((version, target))
}

/// Where the new AppImage goes: the running file's folder, named after the version; the running file must be a plain
/// `.AppImage` file in a folder only this user can change.
fn destination(running: &Path, version: &str) -> Result<PathBuf, String> {
    let name = running.file_name().and_then(|n| n.to_str()).unwrap_or("");
    if !running.is_absolute() || !name.ends_with(".AppImage") {
        return Err("The AppImage's own path isn't one this app updates in place.".into());
    }
    let meta = std::fs::symlink_metadata(running)
        .map_err(|e| format!("Can't look at the running AppImage: {e}"))?;
    if is_link(&meta) || !meta.is_file() {
        return Err("The running AppImage is a link or not a plain file: not updating it.".into());
    }
    let dir = running.parent().ok_or("The AppImage has no folder.")?;
    trusted_chain(dir).map_err(|e| format!("Not updating: {e}"))?;
    Ok(dir.join(appimage_asset(version)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::collections::HashMap;

    const REPO: &str = "Nico2433/ai-engineer";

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

    fn sign(kp: &minisign::KeyPair, data: &[u8], comment: &str) -> String {
        minisign::sign(
            Some(&kp.pk),
            &kp.sk,
            std::io::Cursor::new(data),
            Some(comment),
            Some("test key"),
        )
        .unwrap()
        .to_string()
    }

    fn url(v: &str, n: &str) -> String {
        format!("https://github.com/{REPO}/releases/download/v{v}/{n}")
    }

    /// A fake release `v<version>` serving `bytes`, signed with `kp` saying `comment`.
    fn fake(kp: &minisign::KeyPair, version: &str, bytes: &[u8], comment: &str) -> (Value, Mem) {
        let n = appimage_asset(version);
        let mut m = HashMap::new();
        m.insert(url(version, &n), bytes.to_vec());
        m.insert(
            url(version, &format!("{n}.minisig")),
            sign(kp, bytes, comment).into_bytes(),
        );
        let assets: Vec<Value> = [n.clone(), format!("{n}.minisig")]
            .iter()
            .map(|a| json!({"name": a, "browser_download_url": url(version, a)}))
            .collect();
        (
            json!({"tag_name": format!("v{version}"), "assets": assets}),
            Mem(m),
        )
    }

    fn running(tag: &str) -> (PathBuf, PathBuf) {
        let dir =
            std::env::temp_dir().join(format!("ai-ai-{tag}-{}", uuid::Uuid::new_v4().simple()));
        std::fs::create_dir_all(&dir).unwrap();
        let dir = dir.canonicalize().unwrap();
        let file = dir.join("AI-Engineer-0.2.38-x86_64.AppImage");
        std::fs::write(&file, b"old").unwrap();
        (dir, file)
    }

    fn kp() -> minisign::KeyPair {
        minisign::KeyPair::generate_unencrypted_keypair().unwrap()
    }

    #[tokio::test]
    async fn a_signed_appimage_is_saved_next_to_the_running_one_executable_and_the_old_one_stays() {
        let (dir, file) = running("ok");
        let k = kp();
        let (rel, f) = fake(&k, "0.2.39", b"new appimage", &trusted_comment("0.2.39"));
        let (v, p) = install_appimage(&f, &k.pk.to_base64(), &rel, REPO, &file, "0.2.38")
            .await
            .unwrap();
        assert_eq!(v, "0.2.39");
        assert_eq!(p, dir.join("AI-Engineer-0.2.39-x86_64.AppImage"));
        assert_eq!(std::fs::read(&p).unwrap(), b"new appimage");
        assert_eq!(std::fs::read(&file).unwrap(), b"old");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(
                std::fs::metadata(&p).unwrap().permissions().mode() & 0o100,
                0o100
            );
        }
        let left: Vec<_> = std::fs::read_dir(&dir)
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect();
        assert_eq!(left.len(), 2, "no temp file is left: {left:?}");
    }

    #[tokio::test]
    async fn the_placeholder_key_wrong_key_tamper_and_a_replayed_signature_are_refused() {
        let (dir, file) = running("bad");
        let (k, other) = (kp(), kp());
        let (rel, f) = fake(&k, "0.2.39", b"new", &trusted_comment("0.2.39"));
        let go = |key: String, rel: Value, f: Mem| {
            let file = file.clone();
            async move { install_appimage(&f, &key, &rel, REPO, &file, "0.2.38").await }
        };
        let e = go(String::new(), rel.clone(), Mem(f.0.clone()))
            .await
            .unwrap_err();
        assert!(e.contains("no update key"), "{e}");
        let e = go(other.pk.to_base64(), rel.clone(), Mem(f.0.clone()))
            .await
            .unwrap_err();
        assert!(e.contains("not valid for this app's key"), "{e}");
        let mut t = Mem(f.0.clone());
        *t.0.get_mut(&url("0.2.39", &appimage_asset("0.2.39")))
            .unwrap() = b"evil".to_vec();
        assert!(go(k.pk.to_base64(), rel.clone(), t).await.is_err());
        // an old release's signed file served under a new tag: its signature says another version
        let (_, mut old) = fake(&k, "0.2.37", b"old signed", &trusted_comment("0.2.37"));
        let n = appimage_asset("0.2.39");
        let (bytes, sig) = (
            old.0[&url("0.2.37", &appimage_asset("0.2.37"))].clone(),
            old.0[&url("0.2.37", &format!("{}.minisig", appimage_asset("0.2.37")))].clone(),
        );
        old.0.insert(url("0.2.39", &n), bytes);
        old.0.insert(url("0.2.39", &format!("{n}.minisig")), sig);
        let e = go(k.pk.to_base64(), rel, old).await.unwrap_err();
        assert!(e.contains("different version"), "{e}");
        assert_eq!(
            std::fs::read_dir(&dir).unwrap().count(),
            1,
            "nothing was written"
        );
    }

    #[tokio::test]
    async fn only_a_newer_final_release_hosted_on_the_repo_is_taken() {
        let (_dir, file) = running("ver");
        let k = kp();
        let key = k.pk.to_base64();
        for v in ["0.2.38", "0.2.37"] {
            let (rel, f) = fake(&k, v, b"x", &trusted_comment(v));
            assert!(
                install_appimage(&f, &key, &rel, REPO, &file, "0.2.38")
                    .await
                    .is_err(),
                "{v}"
            );
        }
        let (mut rel, f) = fake(&k, "0.2.39", b"x", &trusted_comment("0.2.39"));
        rel["prerelease"] = json!(true);
        assert!(
            install_appimage(&f, &key, &rel, REPO, &file, "0.2.38")
                .await
                .is_err()
        );
        let (mut rel, f) = fake(&k, "0.2.39", b"x", &trusted_comment("0.2.39"));
        rel["assets"][0]["browser_download_url"] = json!("https://evil.example/a.AppImage");
        let e = install_appimage(&f, &key, &rel, REPO, &file, "0.2.38")
            .await
            .unwrap_err();
        assert!(e.contains("isn't hosted"), "{e}");
    }

    #[tokio::test]
    async fn a_running_path_that_is_a_link_or_not_an_appimage_is_refused() {
        let (dir, _file) = running("path");
        let k = kp();
        let (rel, f) = fake(&k, "0.2.39", b"x", &trusted_comment("0.2.39"));
        let key = k.pk.to_base64();
        let other = dir.join("tool");
        std::fs::write(&other, b"x").unwrap();
        assert!(
            install_appimage(&f, &key, &rel, REPO, &other, "0.2.38")
                .await
                .is_err()
        );
        assert!(
            install_appimage(&f, &key, &rel, REPO, Path::new("rel.AppImage"), "0.2.38")
                .await
                .is_err()
        );
        #[cfg(unix)]
        {
            let link = dir.join("link.AppImage");
            std::os::unix::fs::symlink(&_file, &link).unwrap();
            assert!(
                install_appimage(&f, &key, &rel, REPO, &link, "0.2.38")
                    .await
                    .is_err()
            );
        }
    }
}

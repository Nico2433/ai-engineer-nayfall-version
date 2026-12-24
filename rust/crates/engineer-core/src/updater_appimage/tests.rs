use super::*;
use serde_json::json;
use std::collections::HashMap;

const REPO: &str = "Nico2433/ai-engineer-nayfall-version";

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
    let dir = std::env::temp_dir().join(format!("ai-ai-{tag}-{}", uuid::Uuid::new_v4().simple()));
    std::fs::create_dir_all(&dir).unwrap();
    let dir = crate::updater_fs::canonical_dir(&dir).unwrap();
    let file = dir.join("AI-Engineer-0.2.38-x86_64.AppImage");
    std::fs::write(&file, b"old").unwrap();
    (dir, file)
}

fn kp() -> minisign::KeyPair {
    minisign::KeyPair::generate_unencrypted_keypair().unwrap()
}

fn vars(pairs: &[(&str, &str)]) -> Vec<(String, String)> {
    pairs
        .iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect()
}

fn passed(c: &std::process::Command) -> std::collections::BTreeMap<String, String> {
    c.get_envs()
        .filter_map(|(k, v)| {
            Some((
                k.to_string_lossy().into_owned(),
                v?.to_string_lossy().into_owned(),
            ))
        })
        .collect()
}

// Unix-only by design: the environment cleaning is for a Linux AppImage's mount (Windows starts the new file as it is).
#[cfg(unix)]
#[test]
fn the_restart_drops_the_old_mount_from_the_environment_and_the_path() {
    let c = relaunch_command(
        Path::new("/home/u/AI.AppImage"),
        &vars(&[
            ("APPIMAGE", "/home/u/old.AppImage"),
            ("APPDIR", "/tmp/.mount_aiAbc"),
            ("OWD", "/x"),
            ("ARGV0", "y"),
            ("LD_LIBRARY_PATH", "/tmp/.mount_aiAbc/usr/lib"),
            (
                "PATH",
                "/tmp/.mount_aiAbc/usr/bin:/usr/bin:/tmp/.mount_other/bin:/bin",
            ),
            ("XDG_DATA_DIRS", "/tmp/.mount_aiAbc/usr/share:/usr/share"),
            ("HOME", "/home/u"),
            ("LC_ALL", "C"),
            ("AI_ENGINEER_RCON_PASSWORD", "pw"),
            ("TERMINAL", "kitty"),
            ("HTTPS_PROXY", "http://p:3128"),
            ("SSL_CERT_FILE", "/tmp/.mount_aiAbc/etc/ca.pem"),
            ("MESA_LOADER_DRIVER_OVERRIDE", "x"),
            ("SECRET", "no"),
        ]),
    );
    let got = passed(&c);
    assert_eq!(got["PATH"], "/usr/bin:/bin");
    assert_eq!(got["XDG_DATA_DIRS"], "/usr/share");
    assert_eq!(got["HOME"], "/home/u");
    assert_eq!(got["LC_ALL"], "C");
    assert_eq!(got["AI_ENGINEER_RCON_PASSWORD"], "pw");
    assert_eq!(got["TERMINAL"], "kitty");
    assert_eq!(got["HTTPS_PROXY"], "http://p:3128");
    assert!(
        !got.contains_key("SSL_CERT_FILE"),
        "a path inside the old mount is dropped"
    );
    for gone in [
        "APPIMAGE",
        "APPDIR",
        "OWD",
        "ARGV0",
        "LD_LIBRARY_PATH",
        "SECRET",
    ] {
        assert!(!got.contains_key(gone), "{gone} was passed on");
    }
    let c = relaunch_command(
        Path::new("/a.AppImage"),
        &vars(&[("PATH", "/tmp/.mount_x/bin")]),
    );
    assert_eq!(passed(&c)["PATH"], "/usr/local/bin:/usr/bin:/bin");
}

// Unix-only by design: it reads a Linux /proc/self/mountinfo.
#[cfg(unix)]
#[test]
fn appimage_is_believed_only_for_this_executable_under_a_real_mount() {
    let img = Path::new("/home/u/AI.AppImage");
    let mounts =
        "36 25 0:30 / /tmp/other rw - tmpfs x rw\n99 25 0:31 / /run/appdir rw - squashfs x ro\n";
    let t = |dir: &str, exe: &str, m: &str| {
        trusted_appimage(img, Path::new(dir), Path::new(exe), m).is_some()
    };
    assert!(
        !t("/run/appdir", "/usr/bin/x", mounts),
        "exe outside the mount"
    );
    assert!(t("/run/appdir", "/run/appdir/usr/bin/x", mounts));
    assert!(
        !t("/run/nope", "/run/nope/usr/bin/x", mounts),
        "not a mount"
    );
    assert!(
        !t("/tmp/.mount_aiX", "/tmp/.mount_aiX/usr/bin/x", ""),
        "no mountinfo line, no trust"
    );
    assert!(t(
        "/run/my app",
        "/run/my app/usr/bin/x",
        "1 2 0:1 / /run/my\\040app rw - squashfs x ro\n"
    ));
    assert!(!t("/tmp/evil", "/tmp/evil/usr/bin/x", ""));
}

#[tokio::test]
async fn a_signed_appimage_is_saved_next_to_the_running_one_executable_and_the_old_one_stays() {
    let (dir, file) = running("ok");
    let k = kp();
    let (rel, f) = fake(
        &k,
        "0.2.39",
        b"new appimage",
        &trusted_comment("0.2.39", "0.2.19", false),
    );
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
    // The old file, the new one and its signature.
    assert_eq!(left.len(), 3, "no temp file is left: {left:?}");
}

#[tokio::test]
async fn the_placeholder_key_wrong_key_tamper_and_a_replayed_signature_are_refused() {
    let (dir, file) = running("bad");
    let (k, other) = (kp(), kp());
    let (rel, f) = fake(
        &k,
        "0.2.39",
        b"new",
        &trusted_comment("0.2.39", "0.2.19", false),
    );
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
    let (_, mut old) = fake(
        &k,
        "0.2.37",
        b"old signed",
        &trusted_comment("0.2.37", "0.2.19", false),
    );
    let n = appimage_asset("0.2.39");
    let (bytes, sig) = (
        old.0[&url("0.2.37", &appimage_asset("0.2.37"))].clone(),
        old.0[&url("0.2.37", &format!("{}.minisig", appimage_asset("0.2.37")))].clone(),
    );
    old.0.insert(url("0.2.39", &n), bytes);
    old.0.insert(url("0.2.39", &format!("{n}.minisig")), sig);
    let e = go(k.pk.to_base64(), rel.clone(), old).await.unwrap_err();
    assert!(e.contains("different version"), "{e}");
    assert_eq!(
        std::fs::read_dir(&dir).unwrap().count(),
        1,
        "nothing was written"
    );
    // a pre-release signature, and a floor above this install, are refused
    let (_, f) = fake(
        &k,
        "0.2.39",
        b"x",
        &trusted_comment("0.2.39", "0.2.19", true),
    );
    assert!(
        go(k.pk.to_base64(), rel.clone(), f)
            .await
            .unwrap_err()
            .contains("pre-release")
    );
    let (_, f) = fake(
        &k,
        "0.2.39",
        b"x",
        &trusted_comment("0.2.39", "0.2.39", false),
    );
    assert!(
        go(k.pk.to_base64(), rel, f)
            .await
            .unwrap_err()
            .contains("too old")
    );
}

#[tokio::test]
async fn only_a_newer_final_release_hosted_on_the_repo_is_taken() {
    let (_dir, file) = running("ver");
    let k = kp();
    let key = k.pk.to_base64();
    for v in ["0.2.38", "0.2.37"] {
        let (rel, f) = fake(&k, v, b"x", &trusted_comment(v, "0.2.19", false));
        assert!(
            install_appimage(&f, &key, &rel, REPO, &file, "0.2.38")
                .await
                .is_err(),
            "{v}"
        );
    }
    let (mut rel, f) = fake(
        &k,
        "0.2.39",
        b"x",
        &trusted_comment("0.2.39", "0.2.19", false),
    );
    rel["prerelease"] = json!(true);
    assert!(
        install_appimage(&f, &key, &rel, REPO, &file, "0.2.38")
            .await
            .is_err()
    );
    let (mut rel, f) = fake(
        &k,
        "0.2.39",
        b"x",
        &trusted_comment("0.2.39", "0.2.19", false),
    );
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
    let (rel, f) = fake(
        &k,
        "0.2.39",
        b"x",
        &trusted_comment("0.2.39", "0.2.19", false),
    );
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

/// A fake release `v<version>` of the Windows file, signed by `kp` saying `comment`.
fn fake_exe(kp: &minisign::KeyPair, version: &str, bytes: &[u8], comment: &str) -> (Value, Mem) {
    let n = SingleFile::WindowsExe.asset(version);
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

#[tokio::test]
async fn a_signed_windows_exe_is_saved_next_to_the_running_one_under_its_versioned_name_and_the_old_one_stays()
 {
    let dir = std::env::temp_dir().join(format!("ai-exe-{}", uuid::Uuid::new_v4().simple()));
    std::fs::create_dir_all(&dir).unwrap();
    let dir = crate::updater_fs::canonical_dir(&dir).unwrap();
    let running = dir.join("AI-Engineer-0.2.38-windows.exe");
    std::fs::write(&running, b"old").unwrap();
    #[cfg(windows)]
    crate::fsx::make_dir_private(&dir).unwrap();
    assert!(
        windows_single_exe(&running),
        "no bundle.json beside it: a one-file install"
    );
    let k = kp();
    let key = k.pk.to_base64();
    let ok = trusted_comment_for(SingleFile::WindowsExe, "0.2.39", "0.2.19", false);
    let (rel, f) = fake_exe(&k, "0.2.39", b"new exe", &ok);
    let (v, path) = install_single(
        SingleFile::WindowsExe,
        &f,
        &key,
        &rel,
        REPO,
        &running,
        "0.2.38",
    )
    .await
    .unwrap();
    assert_eq!(v, "0.2.39");
    assert_eq!(path, dir.join("AI-Engineer-0.2.39-windows.exe"));
    assert_eq!(std::fs::read(&path).unwrap(), b"new exe");
    assert_eq!(
        std::fs::read(&running).unwrap(),
        b"old",
        "the running file is the way back"
    );
    // An AppImage's signature (or any other kind's) doesn't pass for the Windows file, and an AppImage path isn't one for it.
    let wrong = trusted_comment("0.2.39", "0.2.19", false);
    let (rel, f) = fake_exe(&k, "0.2.39", b"new exe", &wrong);
    // (The good copy saved above would be taken without a download.)
    std::fs::remove_file(&path).unwrap();
    assert!(
        install_single(
            SingleFile::WindowsExe,
            &f,
            &key,
            &rel,
            REPO,
            &running,
            "0.2.38"
        )
        .await
        .unwrap_err()
        .contains("different version, file or pre-release")
    );
    let appimage = dir.join("x.AppImage");
    std::fs::write(&appimage, b"x").unwrap();
    assert!(
        install_single(
            SingleFile::WindowsExe,
            &f,
            &key,
            &rel,
            REPO,
            &appimage,
            "0.2.38"
        )
        .await
        .is_err()
    );
    // A folder with a bundle record is a bundle, not a one-file install.
    std::fs::write(dir.join("bundle.json"), b"{}").unwrap();
    assert!(!windows_single_exe(&running));
}

#[tokio::test]
async fn a_saved_file_that_still_verifies_is_not_downloaded_again() {
    let (dir, file) = running("again");
    let k = kp();
    let pk = k.pk.to_base64();
    let comment = trusted_comment("0.2.39", "0.2.19", false);
    let (rel, f) = fake(&k, "0.2.39", b"new appimage", &comment);
    let saved = dir.join(appimage_asset("0.2.39"));
    install_appimage(&f, &pk, &rel, REPO, &file, "0.2.38")
        .await
        .unwrap();
    // A later start: nothing can be fetched, and nothing has to be.
    let nothing = Mem(HashMap::new());
    let got = install_appimage(&nothing, &pk, &rel, REPO, &file, "0.2.38").await;
    assert_eq!(got, Ok(("0.2.39".to_string(), saved.clone())));
    // A file that no longer matches its signature is fetched again.
    std::fs::write(&saved, b"tampered").unwrap();
    install_appimage(&f, &pk, &rel, REPO, &file, "0.2.38")
        .await
        .unwrap();
    assert_eq!(std::fs::read(&saved).unwrap(), b"new appimage");
}

#[tokio::test]
async fn the_next_start_hands_over_to_a_saved_newer_file_once() {
    let (dir, file) = running("handover");
    let k = kp();
    let pk = k.pk.to_base64();
    let kind = SingleFile::AppImage;
    let next = || saved_for_start(kind, &pk, &file, "0.2.38");
    assert_eq!(next(), None, "nothing saved");
    let comment = trusted_comment("0.2.39", "0.2.19", false);
    let (rel, f) = fake(&k, "0.2.39", b"new appimage", &comment);
    install_appimage(&f, &pk, &rel, REPO, &file, "0.2.38")
        .await
        .unwrap();
    // A file with a newer name and no signature of its own is nobody's.
    std::fs::write(dir.join(appimage_asset("0.2.41")), b"unsigned").unwrap();
    assert_eq!(next(), Some(dir.join(appimage_asset("0.2.39"))));
    // Once: the old file stays the way back if the new one doesn't work.
    assert_eq!(next(), None);
}

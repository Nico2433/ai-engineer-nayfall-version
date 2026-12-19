//! Self-update of a single-file install: an AppImage (`$APPIMAGE` set) or, on Windows, the one `AI-Engineer-<version>-windows.exe`
//! (a program with no `bundle.json` beside it; `SingleFile`). The text below says AppImage; the Windows file works the same, with
//! its own asset name and `windows-x86_64` in the signed comment. Self-update of an AppImage: the release's `AI-Engineer-<version>-x86_64.AppImage` and its `.minisig`
//! are downloaded, the signature is verified against the built-in key (`UPDATE_PUBLIC_KEY`; empty = refused, as for bundles),
//! and the file is written next to the running one (exclusive temp + rename, executable), never over a link.
//!
//! The AppImage has no manifest, so the signature's *trusted comment* (also covered by the signature) binds the file to its
//! version and the oldest version that may update straight to it: `ai-engineer <version> appimage-x86_64 min=<x.y.z>`, which
//! must equal the release tag's version (a replayed old signed file can't pass as a new one). A pre-release is signed with
//! `... min=<x.y.z> pre` and is never accepted as a stable update. Downloads use the same fetcher as bundles: GitHub's release host first, redirects only to its
//! release-asset hosts. The running AppImage is not touched when the new file has another name (it stays as the way back).
use crate::fsx::{self, Mode, is_link};
use crate::updater::{Fetcher, MAX_FILE, MAX_SIGNATURE, asset_url, strict_version};
use crate::updater_fs::trusted_chain;
use serde_json::Value;
use std::path::{Path, PathBuf};

/// The two kinds of one-file install.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SingleFile {
    AppImage,
    WindowsExe,
}

impl SingleFile {
    /// The release asset for `version`.
    pub fn asset(self, version: &str) -> String {
        match self {
            SingleFile::AppImage => format!("AI-Engineer-{version}-x86_64.AppImage"),
            SingleFile::WindowsExe => format!("AI-Engineer-{version}-windows.exe"),
        }
    }
    /// What the signed comment names (`ai-engineer <version> <label> min=...`).
    fn label(self) -> &'static str {
        match self {
            SingleFile::AppImage => "appimage-x86_64",
            SingleFile::WindowsExe => "windows-x86_64",
        }
    }
    /// The running file's name ends like this.
    fn extension(self) -> &'static str {
        match self {
            SingleFile::AppImage => ".AppImage",
            SingleFile::WindowsExe => ".exe",
        }
    }
    pub fn noun(self) -> &'static str {
        match self {
            SingleFile::AppImage => "AppImage",
            SingleFile::WindowsExe => "program file",
        }
    }
}

/// The running one-file install and its kind: the AppImage, or on Windows an `.exe` that has no `bundle.json` beside it (a
/// bundle's programs update as a bundle; a development build has no update key and says so).
pub fn running_single_file() -> Option<(PathBuf, SingleFile)> {
    if let Some(p) = running_appimage() {
        return Some((p, SingleFile::AppImage));
    }
    #[cfg(windows)]
    {
        let exe = std::env::current_exe().ok()?;
        return windows_single_exe(&exe).then_some((exe, SingleFile::WindowsExe));
    }
    #[cfg(not(windows))]
    None
}

/// Whether `exe` is a one-file Windows install: an `AI-Engineer...exe` (the release's name, or "AI Engineer.exe" renamed by hand)
/// whose folder holds no bundle record. A test program or a program of some other name is never taken for one.
pub fn windows_single_exe(exe: &Path) -> bool {
    let is_exe = exe
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("exe"));
    let name = exe
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let ours = name.starts_with("ai-engineer") || name.starts_with("ai engineer");
    is_exe
        && ours
        && exe
            .parent()
            .is_some_and(|d| !d.join("bundle.json").exists())
}

/// The running AppImage file, when this process really is one: `$APPIMAGE` is only believed when this executable is under
/// `$APPDIR` and `$APPDIR` is a mount point in /proc/self/mountinfo, so a stray environment can't aim updates (or the
/// restart) at some other file.
pub fn running_appimage() -> Option<PathBuf> {
    #[cfg(target_os = "linux")]
    {
        let appimage = std::env::var_os("APPIMAGE").filter(|a| !a.is_empty())?;
        let appdir = std::env::var_os("APPDIR").filter(|a| !a.is_empty())?;
        let exe = std::env::current_exe().ok()?;
        let mounts = std::fs::read_to_string("/proc/self/mountinfo").unwrap_or_default();
        trusted_appimage(Path::new(&appimage), Path::new(&appdir), &exe, &mounts)
    }
    #[cfg(not(target_os = "linux"))]
    {
        None
    }
}

/// The decision behind `running_appimage`, on plain data (`mountinfo` is the text of /proc/self/mountinfo).
pub fn trusted_appimage(
    appimage: &Path,
    appdir: &Path,
    exe: &Path,
    mountinfo: &str,
) -> Option<PathBuf> {
    let exe = exe.canonicalize().unwrap_or_else(|_| exe.to_path_buf());
    let appdir = appdir
        .canonicalize()
        .unwrap_or_else(|_| appdir.to_path_buf());
    if !appdir.is_absolute() || !exe.starts_with(&appdir) {
        return None;
    }
    // Only the kernel's own list of mounts is believed (an extract-and-run AppImage has no mount, so it doesn't self-update).
    let mounted = mountinfo.lines().any(|l| {
        l.split(' ')
            .nth(4)
            .is_some_and(|m| Path::new(&unescape_mountinfo(m)) == appdir)
    });
    mounted.then(|| appimage.to_path_buf())
}

/// mountinfo writes space, tab, newline and backslash in a path as `\NNN` (octal): back to the characters.
fn unescape_mountinfo(field: &str) -> String {
    let b = field.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'\\'
            && i + 3 < b.len()
            && b[i + 1..=i + 3].iter().all(|c| (b'0'..=b'7').contains(c))
        {
            let n = (b[i + 1] - b'0') as u32 * 64
                + (b[i + 2] - b'0') as u32 * 8
                + (b[i + 3] - b'0') as u32;
            if n < 256 {
                out.push(n as u8);
                i += 4;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

pub fn appimage_asset(version: &str) -> String {
    SingleFile::AppImage.asset(version)
}

/// What the signature must say about the file it signs (`pre` marks a pre-release's file).
pub fn trusted_comment(version: &str, min: &str, pre: bool) -> String {
    trusted_comment_for(SingleFile::AppImage, version, min, pre)
}

pub fn trusted_comment_for(kind: SingleFile, version: &str, min: &str, pre: bool) -> String {
    format!(
        "ai-engineer {version} {} min={min}{}",
        kind.label(),
        if pre { " pre" } else { "" }
    )
}

/// The signed comment must be the final form for `version` and carry a `min` this app has reached.
fn check_comment(
    kind: SingleFile,
    comment: &str,
    version: &str,
    current: &str,
) -> Result<(), String> {
    let prefix = format!("ai-engineer {version} {} min=", kind.label());
    let min = comment
        .strip_prefix(&prefix)
        .and_then(strict_version)
        .ok_or_else(|| format!("The {}'s signature is for a different version, file or pre-release: not installing.", kind.noun()))?;
    let Some(cur) = strict_version(current) else {
        return Err(
            "This is a development build (its version isn't x.y.z): it doesn't update itself."
                .into(),
        );
    };
    if cur < min {
        return Err(format!(
            "This version is too old to update straight to the new one: download the new {} by hand.",
            kind.noun()
        ));
    }
    Ok(())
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
    install_single(
        SingleFile::AppImage,
        fetcher,
        public_key,
        release,
        repo,
        running,
        current,
    )
    .await
}

/// The same for either kind of one-file install: downloads, verifies and saves the release's file next to `running` (under
/// its own versioned name, so the running file stays as the way back); returns its version and path.
pub async fn install_single<F: Fetcher>(
    kind: SingleFile,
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
    let target = destination(kind, running, &version)?;
    let name = kind.asset(&version);
    let sig = fetcher
        .get(
            &asset_url(release, &format!("{name}.minisig"), repo)?,
            MAX_SIGNATURE,
        )
        .await?;
    let sig = minisign_verify::Signature::decode(&String::from_utf8_lossy(&sig))
        .map_err(|_| format!("The {}'s signature can't be read.", kind.noun()))?;
    let bytes = fetcher
        .get(&asset_url(release, &name, repo)?, MAX_FILE)
        .await?;
    pk.verify(&bytes, &sig, false).map_err(|_| {
        format!(
            "The {}'s signature is not valid for this app's key: not installing.",
            kind.noun()
        )
    })?;
    check_comment(kind, sig.trusted_comment(), &version, current)?;
    // Checked again after the (long) download.
    let target_again = destination(kind, running, &version)?;
    if target_again != target {
        return Err(format!(
            "The {}'s folder changed during the download: not installing.",
            kind.noun()
        ));
    }
    // The rename replaces `target` whole. If that is the running file itself (same version name) the running process keeps
    // its open, unlinked inode, so replacing it is safe on Linux; a different name leaves the running file untouched (and
    // Windows could not replace a running program anyway, which is why the name always carries the version).
    if target == running {
        return Err(format!(
            "The new {} would replace the running one: not installing.",
            kind.noun()
        ));
    }
    fsx::write_atomic(&target, &bytes, Mode::PrivateExec)?;
    Ok((version, target))
}

/// Variables the restarted app may keep; everything else (notably `APPIMAGE`, `APPDIR`, `OWD`, `ARGV0`, `LD_*`, `MESA_*`,
/// `LIBGL_*`, `__GLX_*`) is dropped. Also kept by prefix: `LC_*` and `AI_ENGINEER_*` (keys, RCON password, settings home).
const KEEP_ENV: &[&str] = &[
    "HOME",
    "USER",
    "LOGNAME",
    "LANG",
    "LANGUAGE",
    "TERM",
    "TERMINAL",
    "SHELL",
    "TZ",
    "DISPLAY",
    "WAYLAND_DISPLAY",
    "XAUTHORITY",
    "XDG_RUNTIME_DIR",
    "XDG_SESSION_TYPE",
    "XDG_SESSION_DESKTOP",
    "XDG_CURRENT_DESKTOP",
    "DESKTOP_SESSION",
    "XDG_CONFIG_HOME",
    "XDG_DATA_HOME",
    "XDG_CACHE_HOME",
    "XDG_STATE_HOME",
    "XDG_DATA_DIRS",
    "XDG_CONFIG_DIRS",
    "DBUS_SESSION_BUS_ADDRESS",
    "XCURSOR_THEME",
    "XCURSOR_SIZE",
    "XMODIFIERS",
    "GTK_IM_MODULE",
    "QT_IM_MODULE",
    "SSH_AUTH_SOCK",
    "SSL_CERT_FILE",
    "SSL_CERT_DIR",
    "HTTP_PROXY",
    "HTTPS_PROXY",
    "ALL_PROXY",
    "NO_PROXY",
    "http_proxy",
    "https_proxy",
    "all_proxy",
    "no_proxy",
    "PATH",
];

/// Kept variables whose value is a path or list of paths: entries under the old mount are removed.
const PATHY: &[&str] = &[
    "PATH",
    "XDG_DATA_DIRS",
    "XDG_CONFIG_DIRS",
    "SSL_CERT_FILE",
    "SSL_CERT_DIR",
    "SSH_AUTH_SOCK",
    "XAUTHORITY",
    "XDG_RUNTIME_DIR",
];

/// `list` (a PATH-like `a:b:c`) without any entry inside the old AppImage mount (`appdir`) or the runtime's `/tmp/.mount_*`.
fn strip_mount(list: &str, appdir: Option<&str>) -> String {
    list.split(':')
        .filter(|e| {
            !e.is_empty()
                && !e.starts_with("/tmp/.mount_")
                && !appdir.is_some_and(|d| !d.is_empty() && Path::new(e).starts_with(d))
        })
        .collect::<Vec<_>>()
        .join(":")
}

/// The command that starts the saved AppImage with a clean environment: only `KEEP_ENV` (plus `LC_*`, `AI_ENGINEER_*`) is
/// passed on, and PATH-like values (`PATHY`) lose every entry under the old mount, so nothing in the old (temporary, possibly hijackable) mount
/// leads the new process. `vars` is the current process's environment.
pub fn relaunch_command(new: &Path, vars: &[(String, String)]) -> std::process::Command {
    // Windows has no mount to leave behind: the new program is started with this one's environment.
    if cfg!(windows) {
        return std::process::Command::new(new);
    }
    let appdir = vars
        .iter()
        .find(|(k, _)| k == "APPDIR")
        .map(|(_, v)| v.as_str());
    let mut cmd = std::process::Command::new(new);
    cmd.env_clear();
    let mut path = None;
    for (k, v) in vars {
        if !(KEEP_ENV.contains(&k.as_str())
            || k.starts_with("LC_")
            || k.starts_with("AI_ENGINEER_"))
        {
            continue;
        }
        if PATHY.contains(&k.as_str()) {
            let kept = strip_mount(v, appdir);
            if k == "PATH" {
                path = Some(kept).filter(|p| !p.is_empty());
            } else if !kept.is_empty() {
                cmd.env(k, kept);
            }
        } else {
            cmd.env(k, v);
        }
    }
    cmd.env(
        "PATH",
        path.unwrap_or_else(|| "/usr/local/bin:/usr/bin:/bin".into()),
    );
    cmd
}

/// Where the new AppImage goes: the running file's folder, named after the version; the running file must be a plain
/// `.AppImage` file in a folder only this user can change.
fn destination(kind: SingleFile, running: &Path, version: &str) -> Result<PathBuf, String> {
    let name = running.file_name().and_then(|n| n.to_str()).unwrap_or("");
    let right_name = name
        .to_ascii_lowercase()
        .ends_with(&kind.extension().to_ascii_lowercase());
    if !running.is_absolute() || !right_name {
        return Err(format!(
            "The {}'s own path isn't one this app updates in place.",
            kind.noun()
        ));
    }
    let meta = std::fs::symlink_metadata(running)
        .map_err(|e| format!("Can't look at the running {}: {e}", kind.noun()))?;
    if is_link(&meta) || !meta.is_file() {
        return Err(format!(
            "The running {} is a link or not a plain file: not updating it.",
            kind.noun()
        ));
    }
    let dir = running
        .parent()
        .ok_or_else(|| format!("The {} has no folder.", kind.noun()))?;
    trusted_chain(dir).map_err(|e| format!("Not updating: {e}"))?;
    Ok(dir.join(kind.asset(version)))
}

#[cfg(test)]
mod tests {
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
        let dir =
            std::env::temp_dir().join(format!("ai-ai-{tag}-{}", uuid::Uuid::new_v4().simple()));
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
        let mounts = "36 25 0:30 / /tmp/other rw - tmpfs x rw\n99 25 0:31 / /run/appdir rw - squashfs x ro\n";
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
        assert_eq!(left.len(), 2, "no temp file is left: {left:?}");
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
    fn fake_exe(
        kp: &minisign::KeyPair,
        version: &str,
        bytes: &[u8],
        comment: &str,
    ) -> (Value, Mem) {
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
}

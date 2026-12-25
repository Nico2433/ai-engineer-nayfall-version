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

/// The AppImage file that started this program, for the launcher and the login start: `$APPIMAGE` only when this executable
/// is under `$APPDIR` (mounted, or unpacked by `--appimage-extract-and-run`). Started from another program's AppImage, the
/// variables are that program's.
pub fn launched_from() -> Option<PathBuf> {
    let var = |name| {
        std::env::var_os(name)
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
    };
    let exe = std::env::current_exe().ok()?;
    own_appimage(&var("APPIMAGE")?, &var("APPDIR")?, &exe)
}

/// The decision behind `launched_from`, on plain data.
pub fn own_appimage(appimage: &Path, appdir: &Path, exe: &Path) -> Option<PathBuf> {
    let real = |p: &Path| p.canonicalize().unwrap_or_else(|_| p.to_path_buf());
    let appdir = real(appdir);
    (appimage.is_absolute() && appdir.is_absolute() && real(exe).starts_with(&appdir))
        .then(|| appimage.to_path_buf())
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

/// `file` with `suffix` added to its name.
fn beside(file: &Path, suffix: &str) -> PathBuf {
    let mut name = file.as_os_str().to_owned();
    name.push(suffix);
    name.into()
}

/// The version in a release file's name.
pub fn release_version(file: &Path) -> Option<[u64; 3]> {
    let name = file.file_name()?.to_str()?.strip_prefix("AI-Engineer-")?;
    strict_version(name.split_once('-')?.0)
}

/// Whether `file` is release `version`, as the signature kept beside it says.
fn verified(
    kind: SingleFile,
    key: &minisign_verify::PublicKey,
    file: &Path,
    version: &str,
    current: &str,
) -> bool {
    let signature = beside(file, ".minisig");
    let plain = |p: &Path, max: u64| {
        std::fs::symlink_metadata(p).is_ok_and(|m| !is_link(&m) && m.is_file() && m.len() <= max)
    };
    if !plain(file, MAX_FILE) || !plain(&signature, MAX_SIGNATURE) {
        return false;
    }
    let (Ok(text), Ok(bytes)) = (std::fs::read_to_string(signature), std::fs::read(file)) else {
        return false;
    };
    minisign_verify::Signature::decode(&text).is_ok_and(|s| {
        key.verify(&bytes, &s, false).is_ok()
            && check_comment(kind, s.trusted_comment(), version, current).is_ok()
    })
}

/// The newer file saved beside `running` that a start should hand over to (the owner left updates on automatic). Each
/// one is handed over to once: if it doesn't work, the old file stays the way back.
pub fn saved_for_start(
    kind: SingleFile,
    public_key: &str,
    running: &Path,
    current: &str,
) -> Option<PathBuf> {
    let key = minisign_verify::PublicKey::from_base64(public_key.trim()).ok()?;
    let now = strict_version(current)?;
    let mut newer: Vec<[u64; 3]> = std::fs::read_dir(running.parent()?)
        .ok()?
        .flatten()
        .filter_map(|e| release_version(&e.path()))
        .filter(|v| *v > now)
        .collect();
    newer.sort();
    for [a, b, c] in newer.into_iter().rev() {
        let version = format!("{a}.{b}.{c}");
        let file = destination(kind, running, &version).ok()?;
        if verified(kind, &key, &file, &version, current) {
            let tried = std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(beside(&file, ".tried"));
            return tried.is_ok().then_some(file);
        }
    }
    None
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
    // Downloaded at an earlier start: not fetched again.
    if verified(kind, &pk, &target, &version, current) {
        return Ok((version, target));
    }
    let name = kind.asset(&version);
    let signature = fetcher
        .get(
            &asset_url(release, &format!("{name}.minisig"), repo)?,
            MAX_SIGNATURE,
        )
        .await?;
    let sig = minisign_verify::Signature::decode(&String::from_utf8_lossy(&signature))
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
    fsx::write_atomic(&beside(&target, ".minisig"), &signature, Mode::Private)?;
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
mod tests;

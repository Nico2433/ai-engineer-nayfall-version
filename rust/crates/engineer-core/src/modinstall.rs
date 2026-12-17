//! Installing the Factorio mod this app version ships with (port of the former scripts/install-mod.ts + package-mod.ts). The zip is built
//! by build.rs and embedded; installing removes older copies of the mod only, writes the zip atomically and enables it in
//! mod-list.json. Other mods are never touched.
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

/// The mod's name (Factorio's, in info.json): this fork's, so it never clashes with the original AI Engineer on the mod portal or in a mods
/// folder. The app's own binary and config folder keep the name `ai-engineer`.
pub const MOD_NAME: &str = "ai-engineer-nayfall";
/// The original mod's name: never ours to remove, only to disable (the two can't run together: info.json says `! ai-engineer`).
pub const ORIGINAL_NAME: &str = "ai-engineer";

/// The mod zip for this app's version: top folder `ai-engineer-nayfall_<version>/`, same contents as the former scripts/package-mod.ts.
pub const MOD_ZIP: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/ai-engineer-nayfall.zip"));

/// The zip's file name, `ai-engineer-nayfall_<version>.zip`.
pub fn zip_name() -> String {
    format!("{MOD_NAME}_{}.zip", crate::VERSION)
}

/// The mods folder to use (`FACTORIO_MODS` wins). It may not exist: callers refuse then.
pub fn mods_dir() -> PathBuf {
    if let Some(p) = std::env::var_os("FACTORIO_MODS").filter(|p| !p.is_empty()) {
        return PathBuf::from(p);
    }
    let home = crate::config::home_dir();
    #[cfg(windows)]
    {
        let base = std::env::var_os("APPDATA")
            .map(PathBuf::from)
            .unwrap_or_else(|| home.join("AppData").join("Roaming"));
        base.join("Factorio").join("mods")
    }
    #[cfg(target_os = "macos")]
    {
        home.join("Library")
            .join("Application Support")
            .join("factorio")
            .join("mods")
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        let normal = home.join(".factorio").join("mods");
        let flatpak = home
            .join(".var/app/com.valvesoftware.Steam/.factorio")
            .join("mods");
        if !normal.exists() && flatpak.exists() {
            flatpak
        } else {
            normal
        }
    }
}

/// `x.y.z` with each part one or more ASCII digits, exactly.
fn is_version(v: &str) -> bool {
    let parts: Vec<&str> = v.split('.').collect();
    parts.len() == 3
        && parts
            .iter()
            .all(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()))
}

/// Whether this entry of the mods folder is a copy of this mod, judged by name and by the entry's own type (never following
/// a link): the `ai-engineer-nayfall` folder, an `ai-engineer-nayfall_x.y.z.zip` file, an `ai-engineer-nayfall_x.y.z` folder (never the
/// original `ai-engineer`'s, which is another mod). A link with such a name
/// counts (it is the link that is removed, never its target); an entry of another type with such a name is not ours.
fn is_ours(name: &str, kind: &std::fs::FileType) -> bool {
    if name == MOD_NAME {
        return kind.is_dir() || kind.is_symlink();
    }
    let Some(rest) = name.strip_prefix(&format!("{MOD_NAME}_")) else {
        return false;
    };
    match rest.strip_suffix(".zip") {
        Some(v) => is_version(v) && (kind.is_file() || kind.is_symlink()),
        None => is_version(rest) && (kind.is_dir() || kind.is_symlink()),
    }
}

/// Our entries in `dir` (name, path), sorted by name.
fn ours(dir: &Path) -> Result<Vec<(String, PathBuf)>, String> {
    let mut found = Vec::new();
    for e in std::fs::read_dir(dir)
        .map_err(|e| format!("{}: {e}", dir.display()))?
        .flatten()
    {
        let name = e.file_name().to_string_lossy().into_owned();
        // (DirEntry::file_type doesn't follow links.)
        if e.file_type().is_ok_and(|k| is_ours(&name, &k)) {
            found.push((name, e.path()));
        }
    }
    found.sort();
    Ok(found)
}

fn version_key(v: &str) -> Vec<u64> {
    v.split('.').map(|p| p.parse().unwrap_or(0)).collect()
}

/// What the mods folder holds of this mod.
#[derive(Clone, Debug, PartialEq)]
pub struct Status {
    pub dir: PathBuf,
    pub dir_exists: bool,
    /// Versions found (folder or zip), newest first.
    pub installed: Vec<String>,
    /// mod-list.json says the mod is enabled (None: no entry or no list).
    pub enabled: Option<bool>,
    /// The version the app ships.
    pub app: String,
}

impl Status {
    /// The newest installed version.
    pub fn installed_version(&self) -> Option<&str> {
        self.installed.first().map(String::as_str)
    }
    /// An installed copy is not this app's version (a protocol mismatch is likely).
    pub fn mismatch(&self) -> bool {
        self.installed_version().is_some_and(|v| v != self.app) || self.installed.len() > 1
    }
}

pub fn status(dir: &Path) -> Status {
    let mut installed = Vec::new();
    for (name, path) in ours(dir).unwrap_or_default() {
        if name == MOD_NAME {
            let info = std::fs::read_to_string(path.join("info.json"))
                .ok()
                .and_then(|t| serde_json::from_str::<Value>(&t).ok());
            installed.push(
                info.and_then(|i| i["version"].as_str().map(String::from))
                    .unwrap_or_else(|| "unknown".into()),
            );
        } else {
            let rest = name.strip_prefix(&format!("{MOD_NAME}_")).unwrap_or(&name);
            installed.push(rest.strip_suffix(".zip").unwrap_or(rest).to_string());
        }
    }
    installed.sort_by_key(|v| std::cmp::Reverse(version_key(v)));
    let enabled = std::fs::read_to_string(dir.join("mod-list.json"))
        .ok()
        .and_then(|t| serde_json::from_str::<Value>(&t).ok())
        .and_then(|l| {
            l["mods"]
                .as_array()?
                .iter()
                .find(|m| m["name"] == MOD_NAME)
                .map(|m| m["enabled"].as_bool().unwrap_or(false))
        });
    Status {
        dir: dir.to_path_buf(),
        dir_exists: dir.is_dir(),
        installed,
        enabled,
        app: crate::VERSION.to_string(),
    }
}

/// What an installation did.
#[derive(Clone, Debug, PartialEq)]
pub struct Installed {
    pub target: PathBuf,
    pub removed: Vec<PathBuf>,
    /// The original AI Engineer was enabled in mod-list.json and has been disabled (it can't run with this fork); its files are untouched.
    pub disabled_original: bool,
}

/// A file made exclusively (never an existing file or a link) under a random name in the folder it will live in; removed
/// again unless it was renamed into place.
struct Temp {
    path: PathBuf,
    kept: bool,
}

impl Temp {
    /// Writes and syncs `bytes` into a fresh file in `dir`.
    fn create(dir: &Path, bytes: &[u8]) -> Result<Temp, String> {
        use std::io::Write;
        let path = dir.join(format!(".aie-{}.tmp", uuid::Uuid::new_v4().simple()));
        let mut open = std::fs::OpenOptions::new();
        open.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            open.mode(0o644).custom_flags(libc::O_NOFOLLOW);
        }
        let mut file = open
            .open(&path)
            .map_err(|e| format!("{}: {e}", path.display()))?;
        let temp = Temp { path, kept: false };
        file.write_all(bytes)
            .and_then(|_| file.sync_all())
            .map_err(|e| format!("{}: {e}", temp.path.display()))?;
        Ok(temp)
    }

    /// Renames it over `dest` (atomic; the old file, if any, is replaced).
    fn persist(mut self, dest: &Path) -> Result<(), String> {
        std::fs::rename(&self.path, dest).map_err(|e| format!("{}: {e}", dest.display()))?;
        self.kept = true;
        sync_dir(dest);
        Ok(())
    }

    /// Puts it at `dest` only if nothing is there: a hard link (fails when `dest` exists), else a rename that refuses to
    /// replace; where neither is available it fails rather than risk replacing something.
    fn persist_new(&self, dest: &Path) -> std::io::Result<()> {
        match std::fs::hard_link(&self.path, dest) {
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => Err(e),
            Err(_) => rename_noreplace(&self.path, dest),
            Ok(()) => Ok(()),
        }
    }
}

impl Drop for Temp {
    fn drop(&mut self) {
        if !self.kept {
            let _ = std::fs::remove_file(&self.path);
        }
    }
}

/// Renames `from` to `to` failing with `AlreadyExists` when `to` exists (no check-then-rename gap).
#[cfg(target_os = "linux")]
fn rename_noreplace(from: &Path, to: &Path) -> std::io::Result<()> {
    use std::ffi::CString;
    use std::os::unix::ffi::OsStrExt;
    let bad = |_| std::io::Error::from(std::io::ErrorKind::InvalidInput);
    let (f, t) = (
        CString::new(from.as_os_str().as_bytes()).map_err(bad)?,
        CString::new(to.as_os_str().as_bytes()).map_err(bad)?,
    );
    const RENAME_NOREPLACE: libc::c_uint = 1;
    // SAFETY: both paths are NUL-terminated C strings that outlive the call.
    let r = unsafe {
        libc::syscall(
            libc::SYS_renameat2,
            libc::AT_FDCWD,
            f.as_ptr(),
            libc::AT_FDCWD,
            t.as_ptr(),
            RENAME_NOREPLACE,
        )
    };
    if r == 0 {
        Ok(())
    } else {
        Err(std::io::Error::last_os_error())
    }
}

/// MoveFileExW without MOVEFILE_REPLACE_EXISTING.
#[cfg(windows)]
fn rename_noreplace(from: &Path, to: &Path) -> std::io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    use windows::Win32::Storage::FileSystem::{MOVE_FILE_FLAGS, MoveFileExW};
    use windows::core::PCWSTR;
    let wide = |p: &Path| -> Vec<u16> { p.as_os_str().encode_wide().chain([0]).collect() };
    let (f, t) = (wide(from), wide(to));
    // SAFETY: both are NUL-terminated UTF-16 strings that outlive the call.
    unsafe { MoveFileExW(PCWSTR(f.as_ptr()), PCWSTR(t.as_ptr()), MOVE_FILE_FLAGS(0)) }
        .map_err(|e| std::io::Error::from_raw_os_error(e.code().0 & 0xFFFF))
}

/// No no-replace rename here: fail safely.
#[cfg(not(any(target_os = "linux", windows)))]
fn rename_noreplace(_: &Path, _: &Path) -> std::io::Result<()> {
    Err(std::io::Error::from(std::io::ErrorKind::Unsupported))
}

/// One installer at a time per mods folder: a lock file made exclusively, removed when dropped. A lock left by a process that
/// is gone (or, where that can't be told, older than ten minutes) is stale and taken over.
struct Lock {
    path: PathBuf,
}

const STALE_AFTER_SECS: u64 = 600;

fn now_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn process_alive(pid: u32) -> Option<bool> {
    #[cfg(unix)]
    {
        // SAFETY: signal 0 only checks that the process exists.
        let r = unsafe { libc::kill(pid as libc::pid_t, 0) };
        Some(r == 0 || std::io::Error::last_os_error().raw_os_error() == Some(libc::EPERM))
    }
    #[cfg(not(unix))]
    {
        let _ = pid;
        None
    }
}

impl Lock {
    fn take(dir: &Path) -> Result<Lock, String> {
        use std::io::Write;
        let path = dir.join(".aie-install.lock");
        for attempt in 0..2 {
            let mut open = std::fs::OpenOptions::new();
            open.write(true).create_new(true);
            match open.open(&path) {
                Ok(mut f) => {
                    let _ = write!(f, "{} {}", std::process::id(), now_secs());
                    return Ok(Lock { path });
                }
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists && attempt == 0 => {
                    let text = std::fs::read_to_string(&path).unwrap_or_default();
                    let mut parts = text.split_whitespace().map(|p| p.parse::<u64>().ok());
                    let (pid, at) = (parts.next().flatten(), parts.next().flatten());
                    let gone = pid
                        .and_then(|p| process_alive(p as u32))
                        .map(|alive| !alive);
                    let old = at.is_none_or(|a| now_secs().saturating_sub(a) > STALE_AFTER_SECS);
                    if gone == Some(true) || (gone.is_none() && old) {
                        let _ = std::fs::remove_file(&path);
                    } else {
                        return Err(format!(
                            "Another install is running in {} (lock {}); try again in a moment",
                            dir.display(),
                            path.display()
                        ));
                    }
                }
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                    return Err(format!(
                        "Another install is running in {} (lock {}); try again in a moment",
                        dir.display(),
                        path.display()
                    ));
                }
                Err(e) => return Err(format!("{}: {e}", path.display())),
            }
        }
        unreachable!("the loop returns")
    }
}

impl Drop for Lock {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

/// Makes a rename durable where the platform lets a folder be synced (best effort).
fn sync_dir(path: &Path) {
    #[cfg(unix)]
    if let Some(dir) = path.parent()
        && let Ok(d) = std::fs::File::open(dir)
    {
        let _ = d.sync_all();
    }
    #[cfg(not(unix))]
    let _ = path;
}

/// Writes `bytes` to `path` through an exclusive temporary file in the same folder, so a reader sees the old or the new file.
fn write_atomic(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let dir = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    Temp::create(dir, bytes)?.persist(path)
}

/// Removes an entry without following it: a link goes, its target stays.
fn remove_entry(path: &Path) -> std::io::Result<()> {
    let kind = path.symlink_metadata()?.file_type();
    if kind.is_symlink() {
        std::fs::remove_file(path).or_else(|_| std::fs::remove_dir(path))
    } else if kind.is_dir() {
        std::fs::remove_dir_all(path)
    } else {
        std::fs::remove_file(path)
    }
}

/// The steps of an installation a test can make fail.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Stage {
    PublishZip,
    PublishList,
}

/// Installs this version's zip into `dir`, which must exist. The new zip and the new mod-list.json are staged first (a
/// damaged list or an unwritable folder fails before anything changes), the zip is published, older `ai-engineer-nayfall` folders and
/// `ai-engineer-nayfall_x.y.z(.zip)` entries are retired by renaming them aside (multiplayer needs identical contents), and the list
/// is published. Any failure puts everything back; the retired copies are deleted only after all of it worked.
pub fn install(dir: &Path) -> Result<Installed, String> {
    install_with(dir, MOD_ZIP, &mut |_| Ok(()))
}

fn install_with(
    dir: &Path,
    zip: &[u8],
    hook: &mut dyn FnMut(Stage) -> Result<(), String>,
) -> Result<Installed, String> {
    if !dir.is_dir() {
        return Err(format!(
            "No Factorio mods folder at {} (set FACTORIO_MODS)",
            dir.display()
        ));
    }
    let _lock = Lock::take(dir)?;
    let list_path = dir.join("mod-list.json");
    let mut list: Value = match std::fs::read_to_string(&list_path) {
        Ok(t) => serde_json::from_str(&t)
            .ok()
            .filter(|l: &Value| l["mods"].is_array())
            .ok_or_else(|| {
                format!(
                    "{} isn't a valid mod list; fix or remove it first",
                    list_path.display()
                )
            })?,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            json!({"mods": [{"name": "base", "enabled": true}]})
        }
        Err(e) => return Err(format!("{}: {e}", list_path.display())),
    };
    let mods = list["mods"].as_array_mut().expect("checked above");
    match mods.iter_mut().find(|m| m["name"] == MOD_NAME) {
        Some(m) => m["enabled"] = json!(true),
        None => mods.push(json!({"name": MOD_NAME, "enabled": true})),
    }
    // The original AI Engineer (another mod, "! ai-engineer" in our info.json) can't be enabled with this one: disabled, never deleted.
    let mut disabled_original = false;
    for m in mods.iter_mut() {
        if m["name"] == ORIGINAL_NAME && m["enabled"].as_bool().unwrap_or(true) {
            m["enabled"] = json!(false);
            disabled_original = true;
        }
    }
    let list_text = serde_json::to_string_pretty(&list).map_err(|e| e.to_string())?;
    let target = dir.join(zip_name());
    let old = ours(dir)?;
    // On a case-insensitive volume a rename would replace an entry that only differs in case: refuse, naming it.
    for e in std::fs::read_dir(dir)
        .map_err(|e| format!("{}: {e}", dir.display()))?
        .flatten()
    {
        let name = e.file_name().to_string_lossy().into_owned();
        if name.eq_ignore_ascii_case(&zip_name()) && !old.iter().any(|(n, _)| *n == name) {
            return Err(format!(
                "{} already exists and isn't a copy of this mod this app can replace (it would be overwritten); move or remove it first",
                e.path().display()
            ));
        }
    }
    let zip_tmp = Temp::create(dir, zip)?;
    let list_tmp = Temp::create(dir, list_text.as_bytes())?;
    // (original path, where it was put aside), in the order retired.
    let mut aside: Vec<(PathBuf, PathBuf)> = Vec::new();
    let retire = |path: &PathBuf, name: &str, aside: &mut Vec<(PathBuf, PathBuf)>| {
        let to = dir.join(format!(".aie-old-{}-{name}", uuid::Uuid::new_v4().simple()));
        std::fs::rename(path, &to).map_err(|e| format!("{}: {e}", path.display()))?;
        aside.push((path.clone(), to));
        Ok::<(), String>(())
    };
    let mut published = false;
    // The current zip of this very version stays visible until the new one replaces it in one rename: a plain file gets a
    // hard-linked (else copied) backup instead of being moved away.
    let keep_target = old
        .iter()
        .any(|(_, p)| *p == target && target.symlink_metadata().is_ok_and(|m| m.is_file()));
    let result = (|| {
        if keep_target {
            let to = dir.join(format!(
                ".aie-old-{}-{}",
                uuid::Uuid::new_v4().simple(),
                zip_name()
            ));
            std::fs::hard_link(&target, &to)
                .or_else(|_| std::fs::copy(&target, &to).map(|_| ()))
                .map_err(|e| format!("{}: {e}", target.display()))?;
            aside.push((target.clone(), to));
        } else {
            // A folder or link under the new zip's name can't be renamed over: put it aside first.
            for (name, path) in old.iter().filter(|(_, p)| *p == target) {
                retire(path, name, &mut aside)?;
            }
        }
        hook(Stage::PublishZip)?;
        zip_tmp.persist(&target)?;
        published = true;
        for (name, path) in old.iter().filter(|(_, p)| *p != target) {
            retire(path, name, &mut aside)?;
        }
        hook(Stage::PublishList)?;
        list_tmp.persist(&list_path)
    })();
    if let Err(e) = result {
        if published && !keep_target {
            let _ = remove_entry(&target);
        }
        let mut stuck = Vec::new();
        for (orig, to) in aside.iter().rev() {
            match std::fs::rename(to, orig) {
                // (Renaming one hard link of a file onto another does nothing: when the backup of an unreplaced zip is
                // still there, it is only a spare name to drop.)
                Ok(()) => {
                    if to.symlink_metadata().is_ok() {
                        let _ = remove_entry(to);
                    }
                }
                Err(err) => stuck.push(format!(
                    "{} (kept at {}: {err})",
                    orig.display(),
                    to.display()
                )),
            }
        }
        return Err(if stuck.is_empty() {
            e
        } else {
            format!("{e}; couldn't put back: {}", stuck.join(", "))
        });
    }
    let mut removed: Vec<PathBuf> = aside.iter().map(|(orig, _)| orig.clone()).collect();
    removed.sort();
    for (_, to) in &aside {
        let _ = remove_entry(to);
    }
    Ok(Installed {
        target,
        removed,
        disabled_original,
    })
}

/// Writes the zip to `path`. A file path is replaced atomically. A folder gets `ai-engineer-nayfall_<version>.zip`: left alone when a
/// file with the same bytes is already there, else written under the first unused name (`… (2).zip`, `… (3).zip`), never over
/// something that exists. Returns where the zip is.
pub fn write_zip(path: &Path) -> Result<PathBuf, String> {
    if !path.is_dir() {
        write_atomic(path, MOD_ZIP)?;
        return Ok(path.to_path_buf());
    }
    let mut temp: Option<Temp> = None;
    for n in 1u32.. {
        let name = if n == 1 {
            zip_name()
        } else {
            format!("{MOD_NAME}_{} ({n}).zip", crate::VERSION)
        };
        let candidate = path.join(name);
        match candidate.symlink_metadata() {
            Ok(meta) => {
                if meta.is_file() && std::fs::read(&candidate).is_ok_and(|b| b == MOD_ZIP) {
                    return Ok(candidate);
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                if temp.is_none() {
                    temp = Some(Temp::create(path, MOD_ZIP)?);
                }
                match temp.as_ref().expect("just made").persist_new(&candidate) {
                    Ok(()) => {
                        sync_dir(&candidate);
                        return Ok(candidate);
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
                    Err(e) => return Err(format!("{}: {e}", candidate.display())),
                }
            }
            Err(e) => return Err(format!("{}: {e}", candidate.display())),
        }
    }
    unreachable!("an unused name is always found")
}

/// Where "save the zip for friends" goes when no file dialog is available: the Downloads folder, else home.
pub fn downloads_dir() -> PathBuf {
    let home = crate::config::home_dir();
    let d = home.join("Downloads");
    if d.is_dir() { d } else { home }
}

/// Whether a Factorio game is running here (Linux only; elsewhere unknown, so false).
pub fn factorio_running() -> bool {
    #[cfg(target_os = "linux")]
    {
        std::fs::read_dir("/proc")
            .map(|r| {
                r.flatten().any(|e| {
                    std::fs::read_to_string(e.path().join("comm"))
                        .is_ok_and(|c| c.trim() == "factorio")
                })
            })
            .unwrap_or(false)
    }
    #[cfg(not(target_os = "linux"))]
    {
        false
    }
}

/// The console's `mod status` text.
pub fn status_text(s: &Status) -> String {
    let installed = if s.installed.is_empty() {
        "not installed".to_string()
    } else {
        s.installed.join(", ")
    };
    let mut text = format!(
        "Mods folder: {}{}\nInstalled mod: {installed}\nThis app ships: {}",
        s.dir.display(),
        if s.dir_exists { "" } else { " (missing)" },
        s.app
    );
    if s.mismatch() {
        text.push_str(
            "\nWarning: the installed mod differs from this app's (protocol mismatch likely). Run `ai-engineer mod install`.",
        );
    }
    text
}

/// The console's `mod install` text.
pub fn install_text(i: &Installed) -> String {
    let mut lines: Vec<String> = i
        .removed
        .iter()
        .map(|p| format!("Removed {}", p.display()))
        .collect();
    if factorio_running() {
        lines.push(
            "Warning: Factorio is running; it keeps the old mod until it is restarted.".into(),
        );
    }
    if i.disabled_original {
        lines.push(
            "The original AI Engineer was disabled: the two can't run together. Its files were left alone.".into(),
        );
    }
    lines.push(format!(
        "Installed {}. Restart Factorio to load it.",
        i.target.display()
    ));
    lines.push(format!("Zip: {}", i.target.display()));
    lines.push("Send this same zip to anyone joining your game.".into());
    lines.join("\n")
}

#[cfg(test)]
mod tests {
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
            serde_json::from_str(&std::fs::read_to_string(d.join("mod-list.json")).unwrap())
                .unwrap();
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
        assert_eq!(again.removed, vec![d.join(zip_name())]);
        assert_eq!(status(&d).installed, vec![crate::VERSION.to_string()]);
        assert!(!status(&d).mismatch());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn install_creates_a_missing_list_and_appends_to_one_without_us() {
        let d = temp("list");
        install(&d).unwrap();
        let list: Value =
            serde_json::from_str(&std::fs::read_to_string(d.join("mod-list.json")).unwrap())
                .unwrap();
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
            serde_json::from_str(&std::fs::read_to_string(d.join("mod-list.json")).unwrap())
                .unwrap();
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
        let mut want: Vec<String> = want.into_iter().map(|f| format!("{folder}/{f}")).collect();
        want.push(format!("{folder}/LICENSE"));
        want.sort();
        assert_eq!(names, want.iter().map(String::as_str).collect::<Vec<_>>());
        for (name, bytes) in &got {
            let rel = name.strip_prefix(&format!("{folder}/")).unwrap();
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
            assert_eq!(err, "disk full");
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
            seen.borrow_mut().push((s, std::fs::read(&target).ok()));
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
                    std::fs::remove_file(dir.join(n)).unwrap();
                }
                return Err("disk full".into());
            }
            Ok(())
        })
        .unwrap_err();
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
            serde_json::from_str(&std::fs::read_to_string(d.join("mod-list.json")).unwrap())
                .unwrap();
        assert_eq!(
            list,
            json!({"mods":[{"name":"base","enabled":true},{"name":"ai-engineer","enabled":false},{"name":"ai-engineer-nayfall","enabled":true}]})
        );
        assert!(install_text(&done).contains("original AI Engineer was disabled"));
        let _ = std::fs::remove_dir_all(&d);
    }
}

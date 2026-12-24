//! Installing the Factorio mod this app version ships with . The zip is built
//! by build.rs and embedded; installing removes older copies of the mod only, writes the zip atomically and enables it in
//! mod-list.json. Other mods are never touched.
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

/// The mod's name (Factorio's, in info.json): this fork's, so it never clashes with the original AI Engineer on the mod portal or in a mods
/// folder. The app's own binary and config folder keep the name `ai-engineer`.
pub const MOD_NAME: &str = "ai-engineer-nayfall";
/// The original mod's name: never ours to remove, only to disable (the two can't run together: info.json says `! ai-engineer`).
pub const ORIGINAL_NAME: &str = "ai-engineer";

/// The mod zip for this app's version: top folder `ai-engineer-nayfall_<version>/`.
pub const MOD_ZIP: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/ai-engineer-nayfall.zip"));

/// The zip's file name, `ai-engineer-nayfall_<version>.zip`.
pub fn zip_name() -> String {
    format!("{MOD_NAME}_{}.zip", crate::VERSION)
}

/// The mods folder to use (`FACTORIO_MODS` wins). It may not exist: callers refuse then.
pub fn mods_dir() -> Result<PathBuf, String> {
    if let Some(p) = crate::paths::process_var("FACTORIO_MODS").filter(|p| !p.is_empty()) {
        return Ok(PathBuf::from(p));
    }
    Ok(crate::paths::factorio_dir()?.join("mods"))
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
        let mut file = crate::fsx::create_new(&path, crate::fsx::Mode::Public)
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
        crate::fsx::sync_dir(dest.parent().unwrap_or(dest));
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
                    let gone = pid.map(|p| !crate::fsx::pid_alive(p as u32));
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

/// Writes `bytes` to `path` through an exclusive temporary file in the same folder, so a reader sees the old or the new file.
fn write_atomic(path: &Path, bytes: &[u8]) -> Result<(), String> {
    crate::fsx::write_atomic(path, bytes, crate::fsx::Mode::Public)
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
                        crate::fsx::sync_dir(path);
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
pub fn downloads_dir() -> Result<PathBuf, String> {
    let home = crate::paths::home_dir()?;
    let d = home.join("Downloads");
    Ok(if d.is_dir() { d } else { home })
}

/// Whether a Factorio game is running here. A look that can't be made answers no.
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
    #[cfg(windows)]
    {
        crate::cli::proc::background("tasklist")
            .args(["/FI", "IMAGENAME eq factorio.exe", "/NH"])
            .output()
            .is_ok_and(|o| {
                String::from_utf8_lossy(&o.stdout)
                    .to_lowercase()
                    .contains("factorio.exe")
            })
    }
    #[cfg(not(any(windows, target_os = "linux")))]
    {
        std::process::Command::new("pgrep")
            .args(["-x", "factorio"])
            .output()
            .is_ok_and(|o| o.status.success())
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
mod tests;

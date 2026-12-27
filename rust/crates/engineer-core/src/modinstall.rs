//! Installing the Factorio mod this app version ships with . The zip is built
//! by build.rs and embedded; installing removes older copies of the mod only, writes the zip atomically and enables it in
//! mod-list.json, without a version pinned there. A copy with a higher number than this app's goes too, and is said (the game
//! would load it instead). Other mods are never touched.
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

mod aside;
mod status;
use aside::{ASIDE, new_holder, replaceable, sweep};
pub use status::{Status, install_text, installed_words, status, status_text};
use status::{version_key, version_of};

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

/// What an installation did.
#[derive(Clone, Debug, PartialEq)]
pub struct Installed {
    pub target: PathBuf,
    pub removed: Vec<PathBuf>,
    /// The original AI Engineer was enabled in mod-list.json and has been disabled (it can't run with this fork); its files are untouched.
    pub disabled_original: bool,
    /// Everything was already as it should be: nothing was written.
    pub already: bool,
    /// Versions of the removed copies that are higher than this app's: a test build, or a newer release.
    pub replaced_newer: Vec<String>,
}

/// Why an installation failed: `text` as the system says it, and the file Windows or the file system wouldn't let us change.
#[derive(Debug)]
struct Fail {
    text: String,
    refused: Option<PathBuf>,
    /// What couldn't be put back, when something couldn't.
    stuck: String,
}

impl Fail {
    fn io(path: &Path, e: std::io::Error) -> Fail {
        // (32 and 33: Windows' sharing and lock violations.)
        let refused = e.kind() == std::io::ErrorKind::PermissionDenied
            || cfg!(windows) && matches!(e.raw_os_error(), Some(32 | 33));
        Fail {
            text: format!("{}: {e}", path.display()),
            refused: refused.then(|| path.to_path_buf()),
            stuck: String::new(),
        }
    }

    /// The words for the person, and the system's own for the log when the words aren't those.
    fn say(self, running: bool, windows: bool) -> (String, Option<String>) {
        let Some(path) = self.refused else {
            return (format!("{}{}", self.text, self.stuck), None);
        };
        let why = match (windows, running) {
            (true, true) => "Factorio is open and is using the mod, so it couldn't be replaced. Close Factorio, then install again.".into(),
            (true, false) => format!(
                "Windows didn't let the app change {}. Another program may be using it (an antivirus, or Factorio still closing) or the file is read-only: close it or clear that, then install again (restarting the computer also frees it).",
                path.display()
            ),
            (false, _) => format!(
                "The app isn't allowed to change {}. Check that you can write to the mods folder, then install again.",
                path.display()
            ),
        };
        let rest = if self.stuck.is_empty() {
            " Nothing was changed.".into()
        } else {
            self.stuck
        };
        (format!("{why}{rest}"), Some(self.text))
    }
}

impl From<String> for Fail {
    fn from(text: String) -> Fail {
        Fail {
            text,
            refused: None,
            stuck: String::new(),
        }
    }
}

impl From<&str> for Fail {
    fn from(text: &str) -> Fail {
        text.to_string().into()
    }
}

/// Clears the read-only mark of a plain file of ours (Windows won't replace or delete a marked one). True if it had it.
fn unmark_read_only(path: &Path) -> bool {
    if !cfg!(windows) {
        return false;
    }
    let Some(meta) = path.symlink_metadata().ok().filter(|m| m.is_file()) else {
        return false;
    };
    let mut p = meta.permissions();
    if !p.readonly() {
        return false;
    }
    #[allow(clippy::permissions_set_readonly_false)] // (Windows only: there it is one attribute.)
    p.set_readonly(false);
    std::fs::set_permissions(path, p).is_ok()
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
    fn persist(mut self, dest: &Path) -> Result<(), Fail> {
        std::fs::rename(&self.path, dest).map_err(|e| Fail::io(dest, e))?;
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
        unmark_read_only(path);
        std::fs::remove_file(path)
    }
}

/// The steps of an installation a test can make fail.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Stage {
    Probe,
    PublishZip,
    PublishList,
}

/// Installs this version's zip into `dir`, which must exist. A zip a game holds is found out first. Then the new zip and the new mod-list.json are staged first (a
/// damaged list or an unwritable folder fails before anything changes), the zip is published, older `ai-engineer-nayfall` folders and
/// `ai-engineer-nayfall_x.y.z(.zip)` entries are retired by renaming them aside (multiplayer needs identical contents), and the list
/// is published. Any failure puts everything back; the retired copies are deleted only after all of it worked.
pub fn install(dir: &Path) -> Result<Installed, String> {
    install_logged(dir, &mut |_| {})
}

/// `install`, telling `log` what the system said when the error returned says it in other words.
pub fn install_logged(dir: &Path, log: &mut dyn FnMut(&str)) -> Result<Installed, String> {
    install_with(dir, MOD_ZIP, &mut |_| Ok(())).map_err(|fail| {
        let running = fail.refused.is_some() && factorio_running();
        let (words, raw) = fail.say(running, cfg!(windows));
        if let Some(raw) = raw {
            log(&format!("Installing the mod failed: {raw}"));
        }
        words
    })
}

fn install_with(
    dir: &Path,
    zip: &[u8],
    hook: &mut dyn FnMut(Stage) -> Result<(), Fail>,
) -> Result<Installed, Fail> {
    if !dir.is_dir() {
        return Err(Fail::from(format!(
            "No Factorio mods folder at {} (set FACTORIO_MODS)",
            dir.display()
        )));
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
        Err(e) => return Err(Fail::io(&list_path, e)),
    };
    let list_before = list.clone();
    let list_new = !list_path.exists();
    let mods = list["mods"].as_array_mut().expect("checked above");
    match mods.iter_mut().find(|m| m["name"] == MOD_NAME) {
        Some(m) => {
            m["enabled"] = json!(true);
            // (A pinned version would keep the game on a copy that is gone.)
            if m["version"].as_str().is_some_and(|v| v != crate::VERSION) {
                m.as_object_mut().expect("has a name").remove("version");
            }
        }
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
            return Err(Fail::from(format!(
                "{} already exists and isn't a copy of this mod this app can replace (it would be overwritten); move or remove it first",
                e.path().display()
            )));
        }
    }
    let list_changed = list_new || list != list_before;
    let is_file = target.symlink_metadata().is_ok_and(|m| m.is_file());
    // A plain file that already holds these bytes isn't written again (and a game holding it open is no bother).
    let same = is_file && std::fs::read(&target).is_ok_and(|b| b == zip);
    let others = old.iter().any(|(_, p)| *p != target);
    // (Read now: afterwards a folder's info.json is gone.)
    let mut replaced_newer: Vec<String> = old
        .iter()
        .map(|(name, path)| version_of(name, path))
        .filter(|v| version_key(v) > version_key(crate::VERSION))
        .collect();
    replaced_newer.sort();
    replaced_newer.dedup();
    let done = |removed: Vec<PathBuf>, already| Installed {
        replaced_newer: replaced_newer.clone(),
        target: target.clone(),
        removed,
        disabled_original,
        already,
    };
    if same && !others && !list_changed {
        sweep(dir);
        return Ok(done(Vec::new(), true));
    }
    // Whether what has to be replaced or moved can be: asked before anything is made, so a refusal leaves the folder as it was.
    for (_, path) in old.iter().filter(|(_, p)| !(same && *p == target)) {
        replaceable(path).map_err(|e| Fail::io(path, e))?;
    }
    hook(Stage::Probe)?;
    let zip_tmp = Temp::create(dir, zip)?;
    let list_tmp = Temp::create(dir, list_text.as_bytes())?;
    let holder = new_holder(dir);
    let hold = |name: &str| {
        std::fs::create_dir_all(&holder).map_err(|e| Fail::io(&holder, e))?;
        Ok::<PathBuf, Fail>(holder.join(format!("{name}{ASIDE}")))
    };
    // (original path, where it was put aside), in the order retired.
    let mut aside: Vec<(PathBuf, PathBuf)> = Vec::new();
    let retire = |path: &PathBuf, name: &str, aside: &mut Vec<(PathBuf, PathBuf)>| {
        let to = hold(name)?;
        std::fs::rename(path, &to).map_err(|e| Fail::io(path, e))?;
        aside.push((path.clone(), to));
        Ok::<(), Fail>(())
    };
    let mut published = false;
    // The current zip of this very version stays visible until the new one replaces it in one rename: a plain file gets a
    // backup copy instead of being moved away. (A copy, not a hard link: a link to a file a game holds can't be deleted.)
    let keep_target = !same && is_file && old.iter().any(|(_, p)| *p == target);
    let was_read_only = keep_target && unmark_read_only(&target);
    let result = (|| {
        if keep_target {
            let to = hold(&zip_name())?;
            aside.push((target.clone(), to.clone()));
            std::fs::copy(&target, &to).map_err(|e| Fail::io(&target, e))?;
        } else if !same {
            // A folder or link under the new zip's name can't be renamed over: put it aside first.
            for (name, path) in old.iter().filter(|(_, p)| *p == target) {
                retire(path, name, &mut aside)?;
            }
        }
        if !same {
            hook(Stage::PublishZip)?;
            zip_tmp.persist(&target)?;
            published = true;
        }
        for (name, path) in old.iter().filter(|(_, p)| *p != target) {
            retire(path, name, &mut aside)?;
        }
        hook(Stage::PublishList)?;
        if list_changed {
            list_tmp.persist(&list_path)?;
        }
        Ok::<(), Fail>(())
    })();
    if let Err(mut fail) = result {
        if published && !keep_target {
            let _ = remove_entry(&target);
        }
        let mut stuck = Vec::new();
        for (orig, to) in aside.iter().rev() {
            // (The zip was never replaced: its copy is only a spare to drop.)
            if keep_target && !published && *orig == target {
                let _ = remove_entry(to);
            } else if let Err(err) = std::fs::rename(to, orig) {
                stuck.push(format!(
                    "{} (kept at {}: {err})",
                    orig.display(),
                    to.display()
                ));
            }
        }
        if was_read_only && let Ok(meta) = std::fs::metadata(&target) {
            let mut p = meta.permissions();
            p.set_readonly(true);
            let _ = std::fs::set_permissions(&target, p);
        }
        let _ = std::fs::remove_dir(&holder);
        if !stuck.is_empty() {
            fail.stuck = format!("; couldn't put back: {}", stuck.join(", "));
        }
        return Err(fail);
    }
    let mut removed: Vec<PathBuf> = aside.iter().map(|(orig, _)| orig.clone()).collect();
    removed.sort();
    for (_, to) in &aside {
        let _ = remove_entry(to);
    }
    sweep(dir);
    Ok(done(removed, false))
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
            // (A second copy's name would keep a game from starting.)
            if path.join("mod-list.json").exists() {
                return Err(format!(
                    "{} is a Factorio mods folder: use `mod install` there, or save the zip somewhere else.",
                    path.display()
                ));
            }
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
        use windows::Win32::Foundation::CloseHandle;
        use windows::Win32::System::Diagnostics::ToolHelp::{
            CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW,
            TH32CS_SNAPPROCESS,
        };
        // SAFETY: the snapshot handle is checked and closed; the entry is a plain struct whose size is set.
        unsafe {
            let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else {
                return false;
            };
            let mut e = PROCESSENTRY32W {
                dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
                ..Default::default()
            };
            let mut found = false;
            let mut more = Process32FirstW(snap, &mut e).is_ok();
            while more && !found {
                let name = String::from_utf16_lossy(&e.szExeFile);
                found = name
                    .trim_end_matches('\0')
                    .eq_ignore_ascii_case("factorio.exe");
                more = Process32NextW(snap, &mut e).is_ok();
            }
            let _ = CloseHandle(snap);
            found
        }
    }
    #[cfg(not(any(windows, target_os = "linux")))]
    {
        std::process::Command::new("pgrep")
            .args(["-x", "factorio"])
            .output()
            .is_ok_and(|o| o.status.success())
    }
}

#[cfg(test)]
mod tests;

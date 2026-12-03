//! The updater's file handling: what it will and won't trust on disk. Folders it writes into are private to the user;
//! the install folder must be the user's and not writable by others; links (symlinks, Windows reparse points) are refused;
//! temporary files are created exclusively (O_EXCL / CREATE_NEW) and renamed; what is copied is hashed *while* it is copied;
//! files and folders are flushed before they are relied on; and one transaction at a time holds a lock.
use crate::cli::proc;
use sha2::{Digest, Sha256};
use std::fs::{File, Metadata, OpenOptions};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// A symlink, or (Windows) any reparse point: a junction, a mount point, a cloud placeholder.
pub fn is_link(meta: &Metadata) -> bool {
    #[cfg(windows)]
    let reparse = {
        use std::os::windows::fs::MetadataExt;
        meta.file_attributes() & 0x400 != 0
    };
    #[cfg(not(windows))]
    let reparse = false;
    meta.file_type().is_symlink() || reparse
}

/// A real file (not a link, not a folder).
pub fn plain_file(path: &Path) -> Result<Metadata, String> {
    let m = std::fs::symlink_metadata(path).map_err(|e| format!("{}: {e}", path.display()))?;
    if is_link(&m) || !m.is_file() {
        return Err(format!(
            "{} isn't a regular file (links are refused).",
            path.display()
        ));
    }
    Ok(m)
}

/// A real folder (not a link).
pub fn plain_dir(path: &Path) -> Result<Metadata, String> {
    let m = std::fs::symlink_metadata(path).map_err(|e| format!("{}: {e}", path.display()))?;
    if is_link(&m) || !m.is_dir() {
        return Err(format!(
            "{} isn't a real folder (links are refused).",
            path.display()
        ));
    }
    Ok(m)
}

/// A new file that must not exist yet, not followed through a link, private (and executable when asked).
pub fn create_new(path: &Path, exec: bool) -> std::io::Result<File> {
    let mut o = OpenOptions::new();
    o.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        o.mode(if exec { 0o700 } else { 0o600 })
            .custom_flags(libc::O_NOFOLLOW);
    }
    let _ = exec;
    o.open(path)
}

fn open_read(path: &Path) -> Result<File, String> {
    plain_file(path)?;
    let mut o = OpenOptions::new();
    o.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        o.custom_flags(libc::O_NOFOLLOW);
    }
    o.open(path).map_err(|e| format!("{}: {e}", path.display()))
}

pub fn read_small(path: &Path, max: u64) -> Result<Vec<u8>, String> {
    let m = plain_file(path)?;
    if m.len() > max {
        return Err(format!("{} is bigger than expected.", path.display()));
    }
    let mut v = vec![];
    open_read(path)?
        .take(max + 1)
        .read_to_end(&mut v)
        .map_err(|e| e.to_string())?;
    Ok(v)
}

/// Makes the folder reach the disk (a rename or a new file in it): not possible on Windows, where the files are flushed.
pub fn sync_dir(path: &Path) {
    #[cfg(unix)]
    if let Ok(d) = File::open(path) {
        let _ = d.sync_all();
    }
    let _ = path;
}

fn tmp_in(dir: &Path, name: &str) -> PathBuf {
    dir.join(format!(".{name}.{}.tmp", uuid::Uuid::new_v4().simple()))
}

/// Writes a file whole: exclusive temporary name, flush, rename over `path`, flush the folder.
pub fn write_atomic(path: &Path, bytes: &[u8], exec: bool) -> Result<(), String> {
    let dir = path.parent().ok_or("no folder")?;
    let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("file");
    let tmp = tmp_in(dir, name);
    let mut f = create_new(&tmp, exec).map_err(|e| format!("{}: {e}", tmp.display()))?;
    let r = f.write_all(bytes).and_then(|_| f.sync_all());
    drop(f);
    if let Err(e) = r {
        let _ = std::fs::remove_file(&tmp);
        return Err(e.to_string());
    }
    std::fs::rename(&tmp, path).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        format!("{}: {e}", path.display())
    })?;
    sync_dir(dir);
    Ok(())
}

/// Copies `src` to the new file `dst`, hashing what is read as it is written; flushed. Returns (sha256, size).
pub fn copy_hashed(src: &Path, dst: &Path, exec: bool) -> Result<(String, u64), String> {
    let mut input = open_read(src)?;
    let mut out = create_new(dst, exec).map_err(|e| format!("{}: {e}", dst.display()))?;
    let mut hasher = Sha256::new();
    let mut size = 0u64;
    let mut buf = vec![0u8; 256 * 1024];
    let copied = (|| -> std::io::Result<()> {
        loop {
            let n = input.read(&mut buf)?;
            if n == 0 {
                break;
            }
            hasher.update(&buf[..n]);
            out.write_all(&buf[..n])?;
            size += n as u64;
        }
        out.sync_all()
    })();
    drop(out);
    if let Err(e) = copied {
        let _ = std::fs::remove_file(dst);
        return Err(format!("copying {}: {e}", src.display()));
    }
    Ok((hex(&hasher.finalize()), size))
}

/// Puts `name` from `src_dir` into `dst_dir` only if what was copied is what `sha` and `size` say: it goes to an exclusive
/// temporary name first, is hashed as it is written, checked, and only then renamed over the old file.
pub fn put_verified(
    src_dir: &Path,
    dst_dir: &Path,
    name: &str,
    sha: &str,
    size: u64,
    exec: bool,
) -> Result<(), String> {
    let tmp = tmp_in(dst_dir, name);
    let (got, n) = copy_hashed(&src_dir.join(name), &tmp, exec)?;
    if got != sha || n != size {
        let _ = std::fs::remove_file(&tmp);
        return Err(format!(
            "{name} doesn't match its checksum (it was changed or damaged): not installing it."
        ));
    }
    std::fs::rename(&tmp, dst_dir.join(name)).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        format!("replacing {name}: {e}")
    })?;
    sync_dir(dst_dir);
    Ok(())
}

/// The hash of a file, read without following links.
pub fn hash_file(path: &Path) -> Result<String, String> {
    let mut f = open_read(path)?;
    let mut h = Sha256::new();
    let mut buf = vec![0u8; 256 * 1024];
    loop {
        let n = f.read(&mut buf).map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
    }
    Ok(hex(&h.finalize()))
}

/// A folder the updater writes into: made, private to the user, checked.
pub fn private_dir(path: &Path, root: &Path) -> Result<(), String> {
    if let Ok(m) = std::fs::symlink_metadata(path)
        && is_link(&m)
    {
        return Err(format!("{} is a link: refused.", path.display()));
    }
    proc::ensure_private_dir(path, root)
        .map_err(|e| format!("The update folder can't be made private: {e}"))
}

/// `dir` and every folder above it belong to this user (or root) and nobody else can add, remove or rename anything in them
/// (a sticky, root-owned folder like /tmp is fine). Unix only: on Windows the user's profile folders are the user's by default
/// and the folders the updater writes into carry the owner-only ACL (`verify_private_dir`).
pub fn trusted_chain(dir: &Path) -> Result<(), String> {
    plain_dir(dir)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::{MetadataExt, PermissionsExt};
        // SAFETY: geteuid has no preconditions.
        let me = unsafe { libc::geteuid() };
        let m = std::fs::symlink_metadata(dir).map_err(|e| e.to_string())?;
        if m.uid() != me {
            return Err(format!("{} isn't owned by you.", dir.display()));
        }
        if m.permissions().mode() & 0o022 != 0 {
            return Err(format!("{} can be changed by other users.", dir.display()));
        }
        let mut up = dir.parent();
        while let Some(p) = up {
            if let Ok(pm) = std::fs::symlink_metadata(p) {
                let mode = pm.permissions().mode();
                let sticky = mode & 0o1000 != 0;
                let ours_or_root = pm.uid() == 0 || pm.uid() == me;
                if !ours_or_root || (mode & 0o022 != 0 && !sticky) {
                    return Err(format!("{} can be changed by other users.", p.display()));
                }
            }
            up = p.parent();
        }
    }
    Ok(())
}

/// The install folder is the user's and nobody else can change what is in it, nor swap it from above. Windows: it also has the
/// protected owner-only ACL (`ai-engineer update secure` sets it).
pub fn trusted_install_dir(dir: &Path) -> Result<(), String> {
    trusted_chain(dir).map_err(|e| {
        format!("{e} (run `ai-engineer update secure` on the install folder if it is yours)")
    })?;
    #[cfg(windows)]
    {
        proc::verify_private_dir(dir)
            .map_err(|e| format!("{e} (run `ai-engineer update secure`)"))?;
    }
    Ok(())
}

/// What `ai-engineer update secure` does: the install folder becomes the user's alone to change.
pub fn secure_install_dir(dir: &Path) -> Result<(), String> {
    plain_dir(dir)?;
    proc::make_dir_private(dir).map_err(|e| e.to_string())
}

/// Whether process `pid` still exists (unknown counts as existing: the caller then fails closed).
pub fn pid_alive(pid: u32) -> bool {
    #[cfg(unix)]
    {
        // SAFETY: signal 0 only asks whether the process exists.
        let r = unsafe { libc::kill(pid as i32, 0) };
        r == 0 || std::io::Error::last_os_error().raw_os_error() != Some(libc::ESRCH)
    }
    #[cfg(windows)]
    {
        use windows::Win32::Foundation::{CloseHandle, WAIT_TIMEOUT};
        use windows::Win32::System::Threading::{
            OpenProcess, PROCESS_SYNCHRONIZE, WaitForSingleObject,
        };
        // SAFETY: the handle is opened for a zero-length wait and closed.
        unsafe {
            match OpenProcess(PROCESS_SYNCHRONIZE, false, pid) {
                Ok(h) => {
                    let alive = WaitForSingleObject(h, 0) == WAIT_TIMEOUT;
                    let _ = CloseHandle(h);
                    alive
                }
                // No such process: gone. Anything else (access denied...): can't tell, so "alive".
                Err(e) => {
                    e.code() != windows::Win32::Foundation::ERROR_INVALID_PARAMETER.to_hresult()
                }
            }
        }
    }
}

/// Waits for `pid` to be gone: true when it is, false when `seconds` pass first (the caller must then not touch anything).
pub fn wait_gone(pid: u32, seconds: u64) -> bool {
    let end = std::time::Instant::now() + std::time::Duration::from_secs(seconds);
    loop {
        if !pid_alive(pid) {
            return true;
        }
        if std::time::Instant::now() >= end {
            return false;
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
}

/// `wait_gone` with a limit in milliseconds (tests).
pub fn wait_gone_ms(pid: u32, ms: u64) -> bool {
    let end = std::time::Instant::now() + std::time::Duration::from_millis(ms);
    while pid_alive(pid) {
        if std::time::Instant::now() >= end {
            return false;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    true
}

/// One update transaction at a time: an exclusive lock the operating system holds on `work/lock` for as long as the value
/// lives (flock on Unix, LockFileEx on Windows). It goes when the process does, however it ends, so there is no stale lock to
/// guess about and nothing to take over.
#[derive(Debug)]
pub struct TxLock {
    _file: File,
}

fn busy() -> String {
    "Another update is in progress: try again when it has finished.".to_string()
}

impl TxLock {
    pub fn take(work: &Path) -> Result<TxLock, String> {
        let path = work.join("lock");
        if let Ok(m) = std::fs::symlink_metadata(&path)
            && (is_link(&m) || !m.is_file())
        {
            return Err(format!(
                "{} isn't a regular file (links are refused).",
                path.display()
            ));
        }
        let mut o = OpenOptions::new();
        o.read(true).write(true).create(true).truncate(false);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            o.mode(0o600).custom_flags(libc::O_NOFOLLOW);
        }
        let mut file = o
            .open(&path)
            .map_err(|e| format!("The update lock can't be opened: {e}"))?;
        // A moment's patience: a transaction that is just finishing (or a child process that is between fork and exec and still
        // shares the descriptor) lets go within milliseconds; a real one doesn't.
        let mut tries = 0;
        loop {
            match lock_exclusive(&file) {
                Ok(()) => break,
                Err(e) if e == busy() && tries < 10 => {
                    tries += 1;
                    std::thread::sleep(std::time::Duration::from_millis(30));
                }
                Err(e) => return Err(e),
            }
        }
        // (For whoever looks: the owner's pid. The lock is the OS's, not this text.)
        let _ = file.set_len(0);
        let _ = file.write_all(std::process::id().to_string().as_bytes());
        Ok(TxLock { _file: file })
    }
}

#[cfg(unix)]
fn lock_exclusive(file: &File) -> Result<(), String> {
    use std::os::unix::io::AsRawFd;
    // SAFETY: the descriptor is open for the life of `file`.
    if unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } == 0 {
        return Ok(());
    }
    match std::io::Error::last_os_error().raw_os_error() {
        Some(libc::EWOULDBLOCK) => Err(busy()),
        Some(e) => Err(format!("The update lock can't be taken (error {e}).")),
        None => Err(busy()),
    }
}

#[cfg(windows)]
fn lock_exclusive(file: &File) -> Result<(), String> {
    use std::os::windows::io::AsRawHandle;
    use windows::Win32::Foundation::{ERROR_LOCK_VIOLATION, HANDLE};
    use windows::Win32::Storage::FileSystem::{
        LOCKFILE_EXCLUSIVE_LOCK, LOCKFILE_FAIL_IMMEDIATELY, LockFileEx,
    };
    use windows::Win32::System::IO::OVERLAPPED;
    let mut overlapped = OVERLAPPED::default();
    // SAFETY: the handle is open for the life of `file`; the one byte locked is released when the handle closes.
    let r = unsafe {
        LockFileEx(
            HANDLE(file.as_raw_handle()),
            LOCKFILE_EXCLUSIVE_LOCK | LOCKFILE_FAIL_IMMEDIATELY,
            None,
            1,
            0,
            &mut overlapped,
        )
    };
    match r {
        Ok(()) => Ok(()),
        Err(e) if e.code() == ERROR_LOCK_VIOLATION.to_hresult() => Err(busy()),
        Err(e) => Err(format!("The update lock can't be taken: {e}")),
    }
}

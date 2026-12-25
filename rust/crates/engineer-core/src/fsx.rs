//! The one owner of how this app touches the disk: links are refused, new files are created exclusively and owner-only
//! where they hold anything private (mode 0600/0700 on Unix, a protected owner-only DACL on Windows), files are replaced
//! whole (temporary name, flush, rename, flush the folder) and folders are made private and checked. Every writer in the
//! crate goes through here.
use std::fs::{File, Metadata, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};

/// Who may read a file that is created.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// The owner only (0600; Windows: owner-only DACL).
    Private,
    /// The owner only, and executable (0700).
    PrivateExec,
    /// The platform's default (0666 minus umask): mods, desktop entries.
    Public,
    /// The mode the file being replaced has now (a new file gets the default): files other programs own, like config.ini.
    Keep,
}

impl Mode {
    pub fn private(exec: bool) -> Mode {
        if exec {
            Mode::PrivateExec
        } else {
            Mode::Private
        }
    }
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

/// A new file that must not exist yet, not followed through a link, with the owner-only access `mode` asks for.
pub fn create_new(path: &Path, mode: Mode) -> std::io::Result<File> {
    let mut o = OpenOptions::new();
    o.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        match mode {
            Mode::Private => o.mode(0o600),
            Mode::PrivateExec => o.mode(0o700),
            Mode::Public | Mode::Keep => &mut o,
        }
        .custom_flags(libc::O_NOFOLLOW);
    }
    let file = o.open(path)?;
    #[cfg(windows)]
    if matches!(mode, Mode::Private | Mode::PrivateExec)
        && let Err(e) = crate::winacl::apply_private_acl(path)
    {
        drop(file);
        let _ = std::fs::remove_file(path);
        return Err(e);
    }
    Ok(file)
}

/// Makes the folder reach the disk (a rename or a new file in it). Windows can't: files are flushed there instead.
pub fn try_sync_dir(path: &Path) -> std::io::Result<()> {
    #[cfg(unix)]
    {
        File::open(path)?.sync_all()
    }
    #[cfg(not(unix))]
    {
        let _ = path;
        Ok(())
    }
}

/// `try_sync_dir`, best effort.
pub fn sync_dir(path: &Path) {
    let _ = try_sync_dir(path);
}

/// Test points of a whole-file write: the rename that puts the file in place and the folder flush after it.
#[derive(Clone, Copy, Default)]
pub struct Hooks {
    pub rename: Option<fn(&Path, &Path) -> std::io::Result<()>>,
    pub sync_dir: Option<fn(&Path) -> std::io::Result<()>>,
    /// Skip the folder flush (Windows has none).
    pub skip_sync: bool,
}

/// Why a whole-file write failed, and whether the file had already been replaced (then it is there, maybe not durable).
#[derive(Debug, Clone)]
pub struct AtomicError {
    pub message: String,
    pub renamed: bool,
}

impl std::fmt::Display for AtomicError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for AtomicError {}

/// `<dir>/.<name>.<random>.tmp`: unpredictable, so nobody can plant a link there.
pub fn tmp_in(dir: &Path, name: &str) -> PathBuf {
    dir.join(format!(".{name}.{}.tmp", uuid::Uuid::new_v4().simple()))
}

/// Writes a file whole: exclusive temporary name, flush, rename over `path`, flush the folder. Before the rename nothing
/// changed (the temporary file is removed on failure).
pub fn write_atomic_with(
    path: &Path,
    bytes: &[u8],
    mode: Mode,
    hooks: &Hooks,
) -> Result<(), AtomicError> {
    let fail = |message: String, renamed: bool| AtomicError { message, renamed };
    let dir = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("file");
    let tmp = tmp_in(dir, name);
    let kept = if mode == Mode::Keep {
        std::fs::metadata(path).ok().map(|m| m.permissions())
    } else {
        None
    };
    let written = (|| -> std::io::Result<()> {
        let mut f = create_new(&tmp, mode)?;
        f.write_all(bytes)?;
        if let Some(p) = kept {
            f.set_permissions(p)?;
        }
        f.sync_all()?;
        drop(f);
        match hooks.rename {
            Some(rename) => rename(&tmp, path),
            None => std::fs::rename(&tmp, path),
        }
    })();
    if let Err(e) = written {
        let _ = std::fs::remove_file(&tmp);
        return Err(fail(format!("{}: {e}", path.display()), false));
    }
    if hooks.skip_sync {
        return Ok(());
    }
    match hooks.sync_dir {
        Some(sync) => sync(dir),
        None => try_sync_dir(dir),
    }
    .map_err(|e| fail(format!("{e} (after the file was replaced)"), true))
}

/// `write_atomic_with` and no test points.
pub fn write_atomic(path: &Path, bytes: &[u8], mode: Mode) -> Result<(), String> {
    write_atomic_with(path, bytes, mode, &Hooks::default()).map_err(|e| e.message)
}

fn kept_bytes(path: &Path) -> Result<Option<Vec<u8>>, String> {
    match std::fs::read(path) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(format!("{} can't be read ({e})", path.display())),
    }
}

/// A file kept from an earlier run, read whole. None only when it isn't there: one that can't be read is an error, never "nothing
/// yet" (what is written in its place would lose it).
pub fn read_kept(path: &Path) -> Result<Option<String>, String> {
    let text = kept_bytes(path)?.map(String::from_utf8).transpose();
    text.map_err(|_| format!("{} can't be read (it isn't UTF-8 text)", path.display()))
}

/// `read_kept` for a file only the app writes, as `read` understands it. One it makes nothing of is set aside under another name,
/// so the app goes on without it and loses nothing; the second value then says so, for the owner. Err: the disk didn't give it,
/// or it couldn't be set aside.
pub fn read_or_set_aside<T>(
    path: &Path,
    read: impl FnOnce(&str) -> Option<T>,
) -> Result<(Option<T>, Option<String>), String> {
    let Some(bytes) = kept_bytes(path)? else {
        return Ok((None, None));
    };
    if let Some(value) = std::str::from_utf8(&bytes).ok().and_then(read) {
        return Ok((Some(value), None));
    }
    let why = format!(
        "{} can't be read (its contents are damaged)",
        path.display()
    );
    let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("file");
    let id = uuid::Uuid::new_v4().simple().to_string();
    let aside = path.with_file_name(format!("{name}.unreadable-{}", &id[..8]));
    std::fs::rename(path, &aside).map_err(|e| format!("{why}, nor set aside ({e})"))?;
    Ok((
        None,
        Some(format!("{why}: it was kept as {}", aside.display())),
    ))
}

/// A text file only its owner can read, written whole.
pub fn write_private(path: &Path, text: &str) -> std::io::Result<()> {
    write_atomic_with(path, text.as_bytes(), Mode::Private, &Hooks::default())
        .map_err(|e| std::io::Error::other(e.message))
}

/// A log or journal opened for appending, created owner-only when it is new (a new file in a private folder is owner-only
/// on Windows too, by inheritance; an old one is left as it is).
pub fn open_append_private(path: &Path) -> std::io::Result<File> {
    match create_new(path, Mode::Private) {
        Ok(f) => drop(f),
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
        Err(e) => return Err(e),
    }
    let mut o = OpenOptions::new();
    o.append(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        o.custom_flags(libc::O_NOFOLLOW);
    }
    o.open(path)
}

/// Whether process `pid` still exists (unknown counts as existing: the caller then fails closed).
pub fn pid_alive(pid: u32) -> bool {
    #[cfg(unix)]
    {
        if pid == 0 || pid > i32::MAX as u32 {
            return false;
        }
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

/// Creates `path` (and the folders missing above it) readable by this user only: on Unix mode 0700; on Windows a
/// protected ACL (no inheritance from the parent) that gives its owner full control and nobody else anything, inherited by
/// what is created inside.
pub fn create_private_dir(path: &Path) -> std::io::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        std::fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(path)
    }
    #[cfg(windows)]
    {
        // The missing folders, outermost first: each one is created with the ACL (a later `create_dir_all` would not).
        let mut missing: Vec<&Path> = vec![];
        let mut at = Some(path);
        while let Some(p) = at {
            if p.exists() {
                break;
            }
            missing.push(p);
            at = p.parent();
        }
        for p in missing.into_iter().rev() {
            crate::winacl::create_private_dir(p)?;
        }
        Ok(())
    }
}

/// Makes `path` and the folders above it up to `root` private to this user, and checks they are: an error (not a
/// shrug) when any of them is a link, can't be made so or isn't this user's. For folders that hold a login. Each is looked
/// at from `root` down before it is changed or anything is made in it, so nothing is reached through a link. `root` itself
/// (and what is above it) is the owner's to link elsewhere.
pub fn ensure_private_dir(path: &Path, root: &Path) -> std::io::Result<()> {
    let Ok(below) = path.strip_prefix(root) else {
        return create_private_dir(path);
    };
    create_private_dir(root)?;
    let mut at = root.to_path_buf();
    for part in below.components() {
        at.push(part);
        match std::fs::symlink_metadata(&at) {
            Ok(m) if is_link(&m) || !m.is_dir() => {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::PermissionDenied,
                    format!("{} isn't a real folder (links are refused)", at.display()),
                ));
            }
            Ok(_) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => create_private_dir(&at)?,
            Err(e) => return Err(e),
        }
        close_dir(&at)
            .and_then(|()| verify_private_dir(&at))
            .map_err(|e| not_closed(&at, e))?;
    }
    Ok(())
}

/// Why a folder of ours stays open, and what its owner can do about it. (Somebody else's is said as it is.)
fn not_closed(p: &Path, e: std::io::Error) -> std::io::Error {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        // SAFETY: geteuid has no preconditions.
        if std::fs::symlink_metadata(p).is_ok_and(|m| m.uid() != unsafe { libc::geteuid() }) {
            return e;
        }
    }
    std::io::Error::new(
        std::io::ErrorKind::PermissionDenied,
        format!(
            "{} can't be closed to other users ({e}). If its disk keeps no permissions (exFAT, some network shares), \
             keep the app's data on one that does: set the AI_ENGINEER_HOME environment variable to the full path of a \
             folder there, and copy what is in the app's data folder into it",
            p.display()
        ),
    )
}

#[cfg(unix)]
fn close_dir(p: &Path) -> std::io::Result<()> {
    secure_private_dir(p)
}

/// (Windows) A folder that passes its check is left alone. One that doesn't is closed object by object: handing the ACL
/// down from the folder (`apply_private_acl`) walks all that is in it, and nothing says that walk stops at a link, such
/// as the one to the owner's real login. Ours lists none. The folder goes last: cut short, it is done again.
#[cfg(windows)]
fn close_dir(p: &Path) -> std::io::Result<()> {
    if verify_private_dir(p).is_ok() {
        return Ok(());
    }
    for inside in below_without_links(p) {
        // (What can't be set stays as it was; the folder's own check is what refuses.)
        let _ = crate::winacl::set_private_acl_alone(&inside);
    }
    crate::winacl::set_private_acl_alone(p)
}

/// All that is under `dir`, what a folder holds before the folder. A link (or any reparse point) is neither listed nor
/// entered.
pub fn below_without_links(dir: &Path) -> Vec<PathBuf> {
    let mut found = vec![];
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let path = entry.path();
        let Ok(meta) = std::fs::symlink_metadata(&path) else {
            continue;
        };
        if is_link(&meta) {
            continue;
        }
        if meta.is_dir() {
            found.extend(below_without_links(&path));
        }
        found.push(path);
    }
    found
}

/// (Windows) A folder's owner, the current user and its ACL entries: see `crate::winacl::snapshot`.
#[cfg(windows)]
pub fn acl_snapshot(p: &Path) -> Result<crate::winacl::Snapshot, String> {
    crate::winacl::snapshot(p)
}

/// Makes one existing folder private to this user and checks it (the update's install folder: `update secure`).
pub fn make_dir_private(p: &Path) -> std::io::Result<()> {
    secure_private_dir(p)?;
    verify_private_dir(p)
}

/// Sets a folder's mode (Unix) or protected owner-only ACL (Windows), whatever it was.
#[cfg(unix)]
fn secure_private_dir(p: &Path) -> std::io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(p, std::fs::Permissions::from_mode(0o700))
}

#[cfg(windows)]
fn secure_private_dir(p: &Path) -> std::io::Result<()> {
    crate::winacl::apply_private_acl(p)
}

/// Whether `p` is a real folder of this user that nobody else can enter (Unix: mode 0700, ours; Windows: the ACL was
/// just set to owner-only and is re-read).
pub fn verify_private_dir(p: &Path) -> std::io::Result<()> {
    let bad = |why: &str| {
        std::io::Error::new(
            std::io::ErrorKind::PermissionDenied,
            format!("{} {why}", p.display()),
        )
    };
    let meta = std::fs::symlink_metadata(p)?;
    if !meta.is_dir() {
        return Err(bad("isn't a folder"));
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::{MetadataExt, PermissionsExt};
        if meta.uid() != unsafe { libc::geteuid() } {
            return Err(bad("isn't owned by this user"));
        }
        if meta.permissions().mode() & 0o077 != 0 {
            return Err(bad("can be entered by other users"));
        }
    }
    #[cfg(windows)]
    {
        crate::winacl::verify_owner_only(p).map_err(|e| bad(&e))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp() -> PathBuf {
        let d = std::env::temp_dir().join(format!("aie-fsx-{}", uuid::Uuid::new_v4().simple()));
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn names(d: &Path) -> Vec<String> {
        let mut v: Vec<String> = std::fs::read_dir(d)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        v.sort();
        v
    }

    #[test]
    fn a_written_file_replaces_the_old_one_whole_and_leaves_no_temporary_file() {
        let d = temp();
        let f = d.join("a.txt");
        write_atomic(&f, b"one", Mode::Private).unwrap();
        write_atomic(&f, b"two", Mode::Private).unwrap();
        assert_eq!(std::fs::read(&f).unwrap(), b"two");
        assert_eq!(names(&d), vec!["a.txt"]);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[cfg(unix)]
    #[test]
    fn modes_are_owner_only_exec_default_or_the_replaced_files_own() {
        use std::os::unix::fs::PermissionsExt;
        let mode = |p: &Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
        let d = temp();
        write_atomic(&d.join("p"), b"x", Mode::Private).unwrap();
        write_atomic(&d.join("x"), b"x", Mode::PrivateExec).unwrap();
        assert_eq!(mode(&d.join("p")), 0o600);
        assert_eq!(mode(&d.join("x")), 0o700);
        let old = d.join("k");
        std::fs::write(&old, "old").unwrap();
        std::fs::set_permissions(&old, std::fs::Permissions::from_mode(0o640)).unwrap();
        write_atomic(&old, b"new", Mode::Keep).unwrap();
        assert_eq!(
            (mode(&old), std::fs::read(&old).unwrap()),
            (0o640, b"new".to_vec())
        );
        let _ = std::fs::remove_dir_all(&d);
    }

    #[cfg(unix)]
    #[test]
    fn a_link_where_the_temporary_file_would_go_is_never_followed_and_a_failed_rename_cleans_up() {
        let d = temp();
        let f = d.join("a.txt");
        let hooks = Hooks {
            rename: Some(|_, _| Err(std::io::Error::other("no"))),
            ..Default::default()
        };
        let err = write_atomic_with(&f, b"x", Mode::Private, &hooks).unwrap_err();
        assert!(!err.renamed);
        assert!(names(&d).is_empty(), "{:?}", names(&d));
        let target = d.join("victim");
        std::fs::write(&target, "keep").unwrap();
        let link = d.join("l");
        std::os::unix::fs::symlink(&target, &link).unwrap();
        assert!(create_new(&link, Mode::Private).is_err());
        assert_eq!(std::fs::read_to_string(&target).unwrap(), "keep");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn this_process_is_alive_and_an_impossible_pid_is_not() {
        assert!(pid_alive(std::process::id()));
        #[cfg(unix)]
        assert!(!pid_alive(0));
    }
}

//! Child processes of the coding-CLI backends: each runs in its own process group (so its helpers die with it), and every
//! one is killed when the app exits, crashes or is interrupted, and when a turn is stopped. Private temp directories are
//! removed the same way. Linux and macOS use process groups and a small watchdog for the case the app itself is killed
//! outright (SIGKILL: no handler can run). Windows puts each child in a kill-on-close Job Object, assigned while the
//! process is still suspended (so it can't start a child outside the job), then resumes it.
use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;
use tokio::io::AsyncWriteExt;
use tokio::process::{Child, Command};

static GROUPS: Mutex<Option<HashSet<u32>>> = Mutex::new(None);
static DIRS: Mutex<Option<HashSet<PathBuf>>> = Mutex::new(None);

fn with_groups<R>(f: impl FnOnce(&mut HashSet<u32>) -> R) -> R {
    f(GROUPS.lock().unwrap().get_or_insert_with(HashSet::new))
}

fn with_dirs<R>(f: impl FnOnce(&mut HashSet<PathBuf>) -> R) -> R {
    f(DIRS.lock().unwrap().get_or_insert_with(HashSet::new))
}

/// Ends the process `pid` leads and everything it started. Safe to call twice, or after it has exited.
pub fn kill_group(pid: u32, hard: bool) {
    #[cfg(unix)]
    unsafe {
        // Never a group we don't lead: pid 0 would be our own group, and a wrapped value a stranger's.
        if pid > 1 && pid <= i32::MAX as u32 {
            libc::kill(
                -(pid as i32),
                if hard { libc::SIGKILL } else { libc::SIGTERM },
            );
        }
    }
    #[cfg(windows)]
    {
        let _ = hard;
        let _ = std::process::Command::new("taskkill")
            .args(["/pid", &pid.to_string(), "/T", "/F"])
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status();
    }
}

/// Kills every child still running and removes the private directories (also what the exit hooks do).
pub fn kill_all() {
    for pid in with_groups(|g| g.drain().collect::<Vec<_>>()) {
        kill_group(pid, true);
    }
    for dir in with_dirs(|d| d.drain().collect::<Vec<_>>()) {
        let _ = std::fs::remove_dir_all(dir);
    }
}

/// How many children are running (tests).
pub fn running() -> usize {
    with_groups(|g| g.len())
}

/// Makes a panic anywhere end the CLIs too (the app's other exits call `kill_all` themselves).
pub fn install_panic_hook() {
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        kill_all();
        previous(info);
    }));
}

const PREFIX: &str = "ai-engineer-cli-";
/// Marks a run directory with the app that made it, so a later app can tell it's stale.
const MARKER: &str = ".owner";

/// Whether a process with this id exists.
pub fn alive(pid: u32) -> bool {
    #[cfg(unix)]
    unsafe {
        if pid == 0 || pid > i32::MAX as u32 {
            return false;
        }
        libc::kill(pid as i32, 0) == 0
            || std::io::Error::last_os_error().raw_os_error() == Some(libc::EPERM)
    }
    #[cfg(windows)]
    unsafe {
        use windows::Win32::Foundation::CloseHandle;
        use windows::Win32::System::Threading::{
            GetExitCodeProcess, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
        };
        let Ok(h) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else {
            return false;
        };
        let mut code = 0u32;
        let ok = GetExitCodeProcess(h, &mut code).is_ok() && code == 259; // STILL_ACTIVE
        let _ = CloseHandle(h);
        ok
    }
}

/// Removes run directories (and what they hold: symlinks are removed, never followed) that an earlier app run left
/// behind: marked with a pid that no longer exists. Directories of other apps still running, or without a marker, stay.
pub fn remove_stale(root: &Path) -> usize {
    let mut removed = 0;
    let Ok(entries) = std::fs::read_dir(root) else {
        return 0;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        if !name.to_string_lossy().starts_with(PREFIX) {
            continue;
        }
        let dir = entry.path();
        let Ok(text) = std::fs::read_to_string(dir.join(MARKER)) else {
            continue;
        };
        if let Ok(pid) = text.trim().parse::<u32>()
            && pid > 0
            && pid != std::process::id()
            && !alive(pid)
        {
            let _ = std::fs::remove_dir_all(&dir);
            removed += 1;
        }
    }
    removed
}

/// A new private directory (mode 0700) that's removed when the app exits; `remove` removes it sooner.
pub struct PrivateDir {
    pub path: PathBuf,
}

impl PrivateDir {
    pub fn new() -> std::io::Result<PrivateDir> {
        PrivateDir::in_dir(&std::env::temp_dir())
    }

    pub fn in_dir(root: &Path) -> std::io::Result<PrivateDir> {
        let path = root.join(format!("{PREFIX}{}", uuid::Uuid::new_v4().simple()));
        make_private(&path)?;
        with_dirs(|d| d.insert(path.clone()));
        let marker = path.join(MARKER);
        if let Err(e) = write_private(&marker, &std::process::id().to_string()) {
            with_dirs(|d| d.remove(&path));
            let _ = std::fs::remove_dir_all(&path);
            return Err(e);
        }
        Ok(PrivateDir { path })
    }

    pub fn remove(self) {
        // (Dropping does it.)
    }
}

impl Drop for PrivateDir {
    /// The directory goes with its owner on every path, an error included.
    fn drop(&mut self) {
        with_dirs(|d| d.remove(&self.path));
        let _ = std::fs::remove_dir_all(&self.path);
    }
}

/// Creates `path` (and the folders missing above it) readable by this user only: on Unix mode 0700; on Windows a
/// protected ACL (no inheritance from the parent) that gives its owner full control and nobody else anything, inherited by
/// what is created inside.
pub fn make_private(path: &Path) -> std::io::Result<()> {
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
            windows_acl::create_private_dir(p)?;
        }
        Ok(())
    }
}

#[cfg(windows)]
mod windows_acl {
    use std::os::windows::ffi::OsStrExt;
    use std::path::Path;
    use windows::Win32::Foundation::{ERROR_ALREADY_EXISTS, HLOCAL, LocalFree};
    use windows::Win32::Security::Authorization::{
        ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
    };
    use windows::Win32::Security::{PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES};
    use windows::Win32::Storage::FileSystem::CreateDirectoryW;
    use windows::core::PCWSTR;

    /// The current user's SID: the TOKEN_USER buffer (the SID points into it) and the SID as a string.
    fn current_user() -> Result<(Vec<u8>, String), String> {
        use windows::Win32::Foundation::{CloseHandle, HANDLE};
        use windows::Win32::Security::Authorization::ConvertSidToStringSidW;
        use windows::Win32::Security::{GetTokenInformation, TOKEN_QUERY, TOKEN_USER, TokenUser};
        use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
        use windows::core::PWSTR;
        // SAFETY: the token handle is opened for query and closed; the buffer is sized by the first call and only read after
        // the second succeeds; the string from ConvertSidToStringSidW is copied and freed.
        unsafe {
            let mut token = HANDLE::default();
            OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token)
                .map_err(|e| e.to_string())?;
            let mut len = 0u32;
            let _ = GetTokenInformation(token, TokenUser, None, 0, &mut len);
            let mut buf = vec![0u8; len as usize];
            let got = GetTokenInformation(
                token,
                TokenUser,
                Some(buf.as_mut_ptr() as *mut std::ffi::c_void),
                len,
                &mut len,
            );
            let _ = CloseHandle(token);
            got.map_err(|e| e.to_string())?;
            let user = &*(buf.as_ptr() as *const TOKEN_USER);
            let mut text = PWSTR::null();
            ConvertSidToStringSidW(user.User.Sid, &mut text).map_err(|e| e.to_string())?;
            let s = text.to_string().map_err(|e| e.to_string());
            let _ = LocalFree(Some(HLOCAL(text.0 as *mut std::ffi::c_void)));
            Ok((buf, s?))
        }
    }

    /// "D:P(A;OICI;FA;;;<user SID>)": a protected DACL (inheritance off) with one entry: allow the current user full access,
    /// to the folder and (inherited) to what is in it.
    fn user_sddl() -> std::io::Result<String> {
        let (_, sid) = current_user().map_err(std::io::Error::other)?;
        Ok(format!("D:P(A;OICI;FA;;;{sid})"))
    }

    /// Re-applies the protected owner-only ACL to an existing folder.
    pub fn apply_private_acl(path: &Path) -> std::io::Result<()> {
        use windows::Win32::Security::Authorization::{SE_FILE_OBJECT, SetNamedSecurityInfoW};
        use windows::Win32::Security::{
            ACL, DACL_SECURITY_INFORMATION, GetSecurityDescriptorDacl,
            PROTECTED_DACL_SECURITY_INFORMATION, PSECURITY_DESCRIPTOR,
        };
        let io = |e: windows::core::Error| std::io::Error::other(e.to_string());
        let sddl: Vec<u16> = user_sddl()?.encode_utf16().chain([0]).collect();
        let wide: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
        unsafe {
            let mut descriptor = PSECURITY_DESCRIPTOR::default();
            ConvertStringSecurityDescriptorToSecurityDescriptorW(
                PCWSTR(sddl.as_ptr()),
                SDDL_REVISION_1,
                &mut descriptor,
                None,
            )
            .map_err(io)?;
            let (mut present, mut defaulted) = (windows::core::BOOL(0), windows::core::BOOL(0));
            let mut acl: *mut ACL = std::ptr::null_mut();
            let got = GetSecurityDescriptorDacl(descriptor, &mut present, &mut acl, &mut defaulted);
            let set = match got {
                Ok(()) if present.as_bool() && !acl.is_null() => {
                    let r = SetNamedSecurityInfoW(
                        PCWSTR(wide.as_ptr()),
                        SE_FILE_OBJECT,
                        DACL_SECURITY_INFORMATION | PROTECTED_DACL_SECURITY_INFORMATION,
                        None,
                        None,
                        Some(acl),
                        None,
                    );
                    if r.is_ok() {
                        Ok(())
                    } else {
                        Err(std::io::Error::other(format!(
                            "SetNamedSecurityInfo failed ({})",
                            r.0
                        )))
                    }
                }
                Ok(()) => Err(std::io::Error::other("the owner-only ACL has no DACL")),
                Err(e) => Err(io(e)),
            };
            let _ = LocalFree(Some(HLOCAL(descriptor.0)));
            set
        }
    }

    /// Reads the folder's security back and requires: the owner is the current user, the DACL is protected (no inheritance), and
    /// it has exactly one entry: an *allow* for the current user's SID with full control. Nothing else.
    pub fn verify_owner_only(path: &Path) -> Result<(), String> {
        use windows::Win32::Security::Authorization::{GetNamedSecurityInfoW, SE_FILE_OBJECT};
        use windows::Win32::Security::{
            ACCESS_ALLOWED_ACE, ACL, ACL_SIZE_INFORMATION, AclSizeInformation,
            DACL_SECURITY_INFORMATION, EqualSid, GetAce, GetAclInformation,
            GetSecurityDescriptorControl, OWNER_SECURITY_INFORMATION, PSID, SE_DACL_PROTECTED,
        };
        use windows::Win32::Storage::FileSystem::FILE_ALL_ACCESS;
        let (user_buf, _) = current_user()?;
        // SAFETY: user_buf holds a TOKEN_USER filled by GetTokenInformation and outlives every use of its SID.
        let user_sid = unsafe {
            (*(user_buf.as_ptr() as *const windows::Win32::Security::TOKEN_USER))
                .User
                .Sid
        };
        let wide: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
        // SAFETY: the out-pointers are valid for the calls; what GetNamedSecurityInfoW returns points into `descriptor`, which is
        // freed once, after the last read.
        unsafe {
            let mut owner = PSID::default();
            let mut acl: *mut ACL = std::ptr::null_mut();
            let mut descriptor = PSECURITY_DESCRIPTOR::default();
            let r = GetNamedSecurityInfoW(
                PCWSTR(wide.as_ptr()),
                SE_FILE_OBJECT,
                OWNER_SECURITY_INFORMATION | DACL_SECURITY_INFORMATION,
                Some(&mut owner),
                None,
                Some(&mut acl),
                None,
                &mut descriptor,
            );
            if r.is_err() || acl.is_null() || owner.0.is_null() {
                return Err("its owner and ACL can't be read".into());
            }
            let verdict = (|| -> Result<(), String> {
                if EqualSid(owner, user_sid).is_err() {
                    return Err("its owner isn't the current user".into());
                }
                let mut control = 0u16;
                let mut revision = 0u32;
                let protected =
                    GetSecurityDescriptorControl(descriptor, &mut control, &mut revision).is_ok()
                        && (control & SE_DACL_PROTECTED.0) != 0;
                if !protected {
                    return Err("its ACL isn't protected from inheritance".into());
                }
                let mut info = ACL_SIZE_INFORMATION::default();
                GetAclInformation(
                    acl,
                    &mut info as *mut _ as *mut std::ffi::c_void,
                    std::mem::size_of::<ACL_SIZE_INFORMATION>() as u32,
                    AclSizeInformation,
                )
                .map_err(|_| "its ACL can't be measured".to_string())?;
                if info.AceCount != 1 {
                    return Err("its ACL doesn't have exactly one entry".into());
                }
                let mut ace: *mut std::ffi::c_void = std::ptr::null_mut();
                GetAce(acl, 0, &mut ace).map_err(|_| "its entry can't be read".to_string())?;
                let ace = ace as *const ACCESS_ALLOWED_ACE;
                // ACCESS_ALLOWED_ACE_TYPE is 0: an allow entry (not a deny, not an audit).
                if (*ace).Header.AceType != 0 {
                    return Err("its entry isn't an allow entry".into());
                }
                if (*ace).Mask != FILE_ALL_ACCESS.0 {
                    return Err("its entry isn't full control".into());
                }
                let ace_sid = PSID(std::ptr::addr_of!((*ace).SidStart) as *mut std::ffi::c_void);
                if EqualSid(ace_sid, user_sid).is_err() {
                    return Err("its entry isn't for the current user".into());
                }
                Ok(())
            })();
            let _ = LocalFree(Some(HLOCAL(descriptor.0)));
            verdict
        }
    }

    /// A folder's owner and DACL as plain data: (owner SID string, current user's SID string, entries as
    /// (type, flags, mask, SID string)). Entry types other than allow (0) and deny (1) come with an empty SID and mask 0.
    pub type Snapshot = (String, String, Vec<(u8, u8, u32, String)>);

    fn sid_to_string(sid: windows::Win32::Security::PSID) -> Result<String, String> {
        use windows::Win32::Security::Authorization::ConvertSidToStringSidW;
        use windows::core::PWSTR;
        // SAFETY: `sid` points at a valid SID for the call; the returned string is copied and freed.
        unsafe {
            let mut text = PWSTR::null();
            ConvertSidToStringSidW(sid, &mut text).map_err(|e| e.to_string())?;
            let s = text.to_string().map_err(|e| e.to_string());
            let _ = LocalFree(Some(HLOCAL(text.0 as *mut std::ffi::c_void)));
            s
        }
    }

    /// What is on `path`'s security descriptor, for the updater's judgement of who can change a folder (a NULL DACL, which
    /// gives everyone everything, is an error here, not an empty list).
    pub fn snapshot(path: &Path) -> Result<Snapshot, String> {
        use windows::Win32::Security::Authorization::{GetNamedSecurityInfoW, SE_FILE_OBJECT};
        use windows::Win32::Security::{
            ACCESS_ALLOWED_ACE, ACE_HEADER, ACL, ACL_SIZE_INFORMATION, AclSizeInformation,
            DACL_SECURITY_INFORMATION, GetAce, GetAclInformation, OWNER_SECURITY_INFORMATION, PSID,
        };
        let (_, user) = current_user()?;
        let wide: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
        // SAFETY: the out-pointers are valid for the calls; everything read points into `descriptor`, freed once at the end.
        unsafe {
            let mut owner = PSID::default();
            let mut acl: *mut ACL = std::ptr::null_mut();
            let mut descriptor = PSECURITY_DESCRIPTOR::default();
            let r = GetNamedSecurityInfoW(
                PCWSTR(wide.as_ptr()),
                SE_FILE_OBJECT,
                OWNER_SECURITY_INFORMATION | DACL_SECURITY_INFORMATION,
                Some(&mut owner),
                None,
                Some(&mut acl),
                None,
                &mut descriptor,
            );
            if r.is_err() || owner.0.is_null() {
                return Err("its owner and ACL can't be read".into());
            }
            let result = (|| -> Result<Snapshot, String> {
                if acl.is_null() {
                    return Err("it has no ACL at all (everyone has full access)".into());
                }
                let owner_text = sid_to_string(owner)?;
                let mut info = ACL_SIZE_INFORMATION::default();
                GetAclInformation(
                    acl,
                    &mut info as *mut _ as *mut std::ffi::c_void,
                    std::mem::size_of::<ACL_SIZE_INFORMATION>() as u32,
                    AclSizeInformation,
                )
                .map_err(|_| "its ACL can't be measured".to_string())?;
                let mut aces = Vec::new();
                for i in 0..info.AceCount {
                    let mut ace: *mut std::ffi::c_void = std::ptr::null_mut();
                    GetAce(acl, i, &mut ace)
                        .map_err(|_| "an entry of its ACL can't be read".to_string())?;
                    let header = &*(ace as *const ACE_HEADER);
                    if header.AceType > 1 {
                        aces.push((header.AceType, header.AceFlags, 0, String::new()));
                        continue;
                    }
                    let a = ace as *const ACCESS_ALLOWED_ACE;
                    let sid = sid_to_string(PSID(
                        std::ptr::addr_of!((*a).SidStart) as *mut std::ffi::c_void
                    ))?;
                    aces.push((header.AceType, header.AceFlags, (*a).Mask, sid));
                }
                Ok((owner_text, user.clone(), aces))
            })();
            let _ = LocalFree(Some(HLOCAL(descriptor.0)));
            result
        }
    }

    pub fn create_private_dir(path: &Path) -> std::io::Result<()> {
        let io = |e: windows::core::Error| std::io::Error::other(e.to_string());
        let sddl: Vec<u16> = user_sddl()?.encode_utf16().chain([0]).collect();
        let wide: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
        unsafe {
            let mut descriptor = PSECURITY_DESCRIPTOR::default();
            ConvertStringSecurityDescriptorToSecurityDescriptorW(
                PCWSTR(sddl.as_ptr()),
                SDDL_REVISION_1,
                &mut descriptor,
                None,
            )
            .map_err(io)?;
            let attributes = SECURITY_ATTRIBUTES {
                nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
                lpSecurityDescriptor: descriptor.0,
                bInheritHandle: false.into(),
            };
            let made = CreateDirectoryW(PCWSTR(wide.as_ptr()), Some(&attributes));
            let _ = LocalFree(Some(HLOCAL(descriptor.0)));
            match made {
                Ok(()) => Ok(()),
                Err(e) if e.code() == ERROR_ALREADY_EXISTS.to_hresult() => Ok(()),
                Err(e) => Err(io(e)),
            }
        }
    }
}

/// Makes `path` and the folders above it up to `root` private to this user, and checks they are: an error (not a
/// shrug) when any of them can't be made so or isn't this user's. For folders that hold a login.
pub fn ensure_private_dir(path: &Path, root: &Path) -> std::io::Result<()> {
    make_private(path)?;
    let mut at = Some(path);
    while let Some(p) = at {
        if p == root || !p.starts_with(root) {
            break;
        }
        secure_private_dir(p)?;
        verify_private_dir(p)?;
        at = p.parent();
    }
    Ok(())
}

/// (Windows) A folder's owner, the current user and its ACL entries: see `windows_acl::snapshot`.
#[cfg(windows)]
pub fn acl_snapshot(p: &Path) -> Result<windows_acl::Snapshot, String> {
    windows_acl::snapshot(p)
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
    windows_acl::apply_private_acl(p)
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
        windows_acl::verify_owner_only(p).map_err(|e| bad(&e))?;
    }
    Ok(())
}

/// Writes a file readable by this user only.
pub fn write_private(path: &Path, text: &str) -> std::io::Result<()> {
    #[cfg(unix)]
    {
        use std::io::Write;
        use std::os::unix::fs::OpenOptionsExt;
        let mut f = std::fs::OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .mode(0o600)
            .open(path)?;
        f.write_all(text.as_bytes())
    }
    #[cfg(not(unix))]
    {
        std::fs::write(path, text)
    }
}

/// The watchdog's script: plain POSIX `sh` (dash has no `kill --` shortcuts beyond the standard `-s SIG --`): polls the
/// parent and the group, and when the parent is gone kills the group, then removes the run's directory.
pub const WATCHDOG: &str = "while kill -0 \"$1\" 2>/dev/null && kill -0 \"$2\" 2>/dev/null; do sleep 1; done; kill -s KILL -- \"-$2\" 2>/dev/null || /bin/kill -s KILL -- \"-$2\" 2>/dev/null; if ! kill -0 \"$1\" 2>/dev/null && [ -n \"$3\" ]; then sleep 1; rm -rf -- \"$3\"; fi; exit 0";

/// Polls a parent and its child's group; when the parent is gone, kills the group. Not on Windows (a job does it).
/// `Err`: it couldn't be started (the caller must not run the CLI without it).
fn watchdog(
    parent: u32,
    group: u32,
    directory: Option<&Path>,
    shell: &str,
) -> std::io::Result<Option<Child>> {
    #[cfg(unix)]
    {
        // After the group is killed it also removes the run's directory (rm -rf removes symlinks, never what they point to).
        Command::new(shell)
            .arg("-c")
            .arg(WATCHDOG)
            .arg("sh")
            .arg(parent.to_string())
            .arg(group.to_string())
            .arg(
                directory
                    .map(|d| d.to_string_lossy().into_owned())
                    .unwrap_or_default(),
            )
            .process_group(0)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .map(Some)
    }
    #[cfg(not(unix))]
    {
        let _ = (parent, group, directory, shell);
        Ok(None)
    }
}

#[derive(Default)]
pub struct SpawnOptions {
    pub cwd: PathBuf,
    pub env: BTreeMap<String, String>,
    /// Sent on stdin, then closed (None: no stdin).
    pub stdin: Option<String>,
    /// The run's private directory, removed by the watchdog if the app is killed.
    pub directory: Option<PathBuf>,
    /// The shell the watchdog runs under (default `sh`; tests name another, or a missing one).
    pub watchdog: Option<String>,
}

/// A running child that leads its own process group. stdout and stderr are piped.
pub struct Group {
    pub child: Child,
    pub pid: u32,
    dog: Option<Child>,
    cleaned: bool,
    #[cfg(windows)]
    _job: crate::spikes::job::Job,
}

/// Starts `command` as the leader of a new process group, tracked for cleanup. The environment is exactly `env`.
pub fn spawn_group(command: &str, args: &[String], o: &SpawnOptions) -> std::io::Result<Group> {
    let mut cmd = Command::new(command);
    cmd.args(args)
        .current_dir(&o.cwd)
        .env_clear()
        .envs(&o.env)
        .stdin(if o.stdin.is_some() {
            std::process::Stdio::piped()
        } else {
            std::process::Stdio::null()
        })
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .kill_on_drop(false);
    #[cfg(unix)]
    cmd.process_group(0);
    #[cfg(windows)]
    {
        // CREATE_SUSPENDED | CREATE_NO_WINDOW: it doesn't run a single instruction before it is in the job.
        cmd.creation_flags(0x0000_0004 | 0x0800_0000);
    }
    let mut child = cmd.spawn()?;
    let pid = child
        .id()
        .ok_or_else(|| std::io::Error::other("the child ended at once"))?;
    #[cfg(windows)]
    let job = match windows_job::assign_and_resume(&child, pid) {
        Ok(job) => job,
        Err(e) => {
            // Fail closed: a child that couldn't be put in its job doesn't run.
            kill_group(pid, true);
            return Err(std::io::Error::other(format!(
                "couldn't put the process in its Job Object: {e}"
            )));
        }
    };
    // Fail closed: without its watchdog (which ends it if this app is killed outright) the CLI doesn't run.
    let dog = match watchdog(
        std::process::id(),
        pid,
        o.directory.as_deref(),
        o.watchdog.as_deref().unwrap_or("sh"),
    ) {
        Ok(d) => d,
        Err(e) => {
            kill_group(pid, true);
            return Err(std::io::Error::other(format!(
                "couldn't start the watchdog that ends the CLI if this app is killed: {e}"
            )));
        }
    };
    with_groups(|g| g.insert(pid));
    if let (Some(text), Some(mut stdin)) = (o.stdin.clone(), child.stdin.take()) {
        tokio::spawn(async move {
            let _ = stdin.write_all(text.as_bytes()).await;
            let _ = stdin.shutdown().await;
        });
    }
    Ok(Group {
        child,
        pid,
        dog,
        cleaned: false,
        #[cfg(windows)]
        _job: job,
    })
}

impl Drop for Group {
    /// A group that is dropped (an error path, a cancelled turn) never leaves its processes behind.
    fn drop(&mut self) {
        self.cleanup();
    }
}

impl Group {
    /// Waits for the process to end; what it left running goes too. None: killed by a signal.
    pub async fn exited(&mut self) -> Option<i32> {
        let code = self.child.wait().await.ok().and_then(|s| s.code());
        self.cleanup();
        code
    }

    fn cleanup(&mut self) {
        // Once: a group id that was freed may be someone else's by now.
        if std::mem::replace(&mut self.cleaned, true) {
            return;
        }
        with_groups(|g| g.remove(&self.pid));
        #[cfg(windows)]
        self._job.terminate();
        // Anything it left running goes too.
        kill_group(self.pid, true);
        if let Some(dog) = &mut self.dog {
            let _ = dog.start_kill();
        }
    }

    /// Stops it: SIGTERM to the group, SIGKILL after `grace` (at once when it is zero).
    pub fn stop(&self, grace: Duration) {
        stop_pid(self.pid, grace);
    }
}

/// Stops the group `pid` leads: SIGTERM, then SIGKILL after `grace` (at once when it is zero). Needs a LocalSet.
pub fn stop_pid(pid: u32, grace: Duration) {
    if grace.is_zero() {
        kill_group(pid, true);
        return;
    }
    kill_group(pid, false);
    tokio::task::spawn_local(async move {
        tokio::time::sleep(grace).await;
        if with_groups(|g| g.contains(&pid)) {
            kill_group(pid, true);
        }
    });
}

#[cfg(windows)]
mod windows_job {
    use super::*;
    use crate::spikes::job::Job;
    use windows::Win32::Foundation::{CloseHandle, HANDLE};
    use windows::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, TH32CS_SNAPTHREAD, THREADENTRY32, Thread32First, Thread32Next,
    };
    use windows::Win32::System::Threading::{OpenThread, ResumeThread, THREAD_SUSPEND_RESUME};

    /// Puts the suspended process in a new kill-on-close job, then resumes its threads.
    pub fn assign_and_resume(child: &Child, pid: u32) -> Result<Job, String> {
        let raw = child.raw_handle().ok_or("no process handle")?;
        let job = Job::kill_on_close().map_err(|e| e.to_string())?;
        job.assign(HANDLE(raw as _)).map_err(|e| e.to_string())?;
        unsafe {
            let snap = CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0).map_err(|e| e.to_string())?;
            let mut entry = THREADENTRY32 {
                dwSize: std::mem::size_of::<THREADENTRY32>() as u32,
                ..Default::default()
            };
            let mut resumed = 0;
            let mut more = Thread32First(snap, &mut entry).is_ok();
            while more {
                if entry.th32OwnerProcessID == pid
                    && let Ok(t) = OpenThread(THREAD_SUSPEND_RESUME, false, entry.th32ThreadID)
                {
                    if ResumeThread(t) != u32::MAX {
                        resumed += 1;
                    }
                    let _ = CloseHandle(t);
                }
                more = Thread32Next(snap, &mut entry).is_ok();
            }
            let _ = CloseHandle(snap);
            if resumed == 0 {
                return Err("no thread to resume".into());
            }
        }
        Ok(job)
    }
}

//! What the updater trusts on disk: the folder it saves the new file into, and every folder above it, belong to this user (or
//! the system) and nobody else can change them.
#[cfg(windows)]
use crate::fsx;
use crate::fsx::plain_dir;
use std::path::{Path, PathBuf};

/// One entry of a Windows folder's ACL, as plain data (what the evaluation below judges; built from the real ACL on Windows,
/// by hand in tests).
#[derive(Clone, Debug)]
pub struct AceInfo {
    /// 0 allow, 1 deny, anything else is an entry kind this check doesn't understand.
    pub kind: u8,
    /// The ACE flags: OBJECT_INHERIT 0x1, CONTAINER_INHERIT 0x2, INHERIT_ONLY 0x8.
    pub flags: u8,
    pub mask: u32,
    pub sid: String,
}

const SID_SYSTEM: &str = "S-1-5-18";
const SID_ADMINS: &str = "S-1-5-32-544";
const SID_TRUSTED_INSTALLER: &str =
    "S-1-5-80-956008885-3418522649-1831038044-1853292631-2271478464";
const SID_CREATOR_OWNER: &str = "S-1-3-0";
const DELETE: u32 = 0x1_0000;
const WRITE_DAC: u32 = 0x4_0000;
const WRITE_OWNER: u32 = 0x8_0000;
const FILE_ADD_SUBDIRECTORY: u32 = 0x4;
const FILE_DELETE_CHILD: u32 = 0x40;
const GENERIC_ALL: u32 = 0x1000_0000;
const GENERIC_WRITE: u32 = 0x4000_0000;
const INHERIT_ONLY: u8 = 0x8;
const INHERITABLE: u8 = 0x1 | 0x2;

/// Who can replace a Windows folder, from its owner and its ACL: None when nobody but the current user, SYSTEM, Administrators and
/// TrustedInstaller can; otherwise why not. The owner must be one of those (an owner can always rewrite the ACL). An *allow* entry
/// for any other SID that grants DELETE, WRITE_DAC, WRITE_OWNER, FILE_DELETE_CHILD or generic write/all is a problem. So is
/// FILE_ADD_SUBDIRECTORY when the entry is inherited by subfolders; on *this folder only* (the stock `C:\` entry for
/// Authenticated Users) it can't replace or remove what is already there, and counting it would turn self-update off on every
/// default Windows. Inherit-only entries don't apply to the folder itself (CREATOR OWNER's usual one included); a CREATOR OWNER
/// entry that does apply means the owner, who was just checked. Deny entries are ignored (so a grant is never excused by one),
/// and an entry kind we don't understand means "can't establish".
pub fn acl_problem(owner: &str, user: &str, aces: &[AceInfo]) -> Option<String> {
    let trusted = |sid: &str| {
        sid == user || sid == SID_SYSTEM || sid == SID_ADMINS || sid == SID_TRUSTED_INSTALLER
    };
    if !trusted(owner) {
        return Some(format!("it is owned by {owner}"));
    }
    for a in aces {
        match a.kind {
            0 => {}
            1 => continue,
            k => {
                return Some(format!(
                    "its ACL has an entry of a kind (type {k}) that can't be judged"
                ));
            }
        }
        if a.flags & INHERIT_ONLY != 0 || a.sid == SID_CREATOR_OWNER || trusted(&a.sid) {
            continue;
        }
        let writes = a.mask
            & (DELETE | WRITE_DAC | WRITE_OWNER | FILE_DELETE_CHILD | GENERIC_ALL | GENERIC_WRITE)
            != 0;
        let adds_dirs = a.mask & FILE_ADD_SUBDIRECTORY != 0 && a.flags & INHERITABLE != 0;
        if writes || adds_dirs {
            return Some(format!("{} can change it (rights {:#x})", a.sid, a.mask));
        }
    }
    None
}

/// An absolute path with no link and no `..` in it: what `canonicalize` says it is. Err when that can't be established (it doesn't
/// exist, can't be read), never a guess.
pub fn canonical_dir(path: &Path) -> Result<PathBuf, String> {
    if path.as_os_str().is_empty() {
        return Err("A folder's path is empty.".into());
    }
    path.canonicalize()
        .map(without_verbatim_prefix)
        .map_err(|e| {
            format!(
                "{} can't be resolved to an absolute path: {e}",
                path.display()
            )
        })
}

/// Windows' `canonicalize` answers `\\?\C:\dir`; the same folder is `C:\dir` everywhere else in the app, so a path is only
/// "canonical" when written that way. (A `\\?\UNC\` path is left as it is.)
pub fn without_verbatim_prefix(p: PathBuf) -> PathBuf {
    #[cfg(windows)]
    {
        let text = p.to_string_lossy();
        if let Some(rest) = text.strip_prefix(r"\\?\")
            && rest.as_bytes().get(1) == Some(&b':')
        {
            return PathBuf::from(rest.to_string());
        }
    }
    p
}

/// The Unix side of the chain: `meta` says (owner, mode) of a folder; any folder it can't say anything about is untrusted.
#[cfg_attr(not(unix), allow(dead_code))]
pub fn check_unix_chain(
    dir: &Path,
    me: u32,
    meta: &dyn Fn(&Path) -> std::io::Result<(u32, u32)>,
) -> Result<(), String> {
    let (uid, mode) = meta(dir).map_err(|e| {
        format!(
            "{} can't be examined ({e}), so it isn't trusted.",
            dir.display()
        )
    })?;
    if uid != me {
        return Err(format!("{} isn't owned by you.", dir.display()));
    }
    if mode & 0o022 != 0 {
        return Err(format!("{} can be changed by other users.", dir.display()));
    }
    let mut up = dir.parent();
    while let Some(p) = up {
        // A folder we can't look at is not skipped: it is refused.
        let (uid, mode) = meta(p).map_err(|e| {
            format!(
                "{} can't be examined ({e}), so it isn't trusted.",
                p.display()
            )
        })?;
        let sticky = mode & 0o1000 != 0;
        let ours_or_root = uid == 0 || uid == me;
        if !ours_or_root || (mode & 0o022 != 0 && !sticky) {
            return Err(format!("{} can be changed by other users.", p.display()));
        }
        up = p.parent();
    }
    Ok(())
}

/// `dir` and every folder above it are an absolute, canonical path, belong to this user (or root, or Windows' administrators) and
/// nobody else can add, remove or rename anything in them (a sticky, root-owned folder like /tmp is fine). When that can't be
/// established the answer is no. Windows: every folder's owner and ACL are judged by `acl_problem`.
pub fn trusted_chain(dir: &Path) -> Result<(), String> {
    if !dir.is_absolute() {
        return Err(format!("{} isn't an absolute path.", dir.display()));
    }
    plain_dir(dir)?;
    if canonical_dir(dir)? != dir {
        return Err(format!(
            "{} isn't a canonical path (it has a link or a relative part in it).",
            dir.display()
        ));
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::{MetadataExt, PermissionsExt};
        // SAFETY: geteuid has no preconditions.
        let me = unsafe { libc::geteuid() };
        check_unix_chain(dir, me, &|p| {
            std::fs::symlink_metadata(p).map(|m| (m.uid(), m.permissions().mode()))
        })?;
    }
    #[cfg(windows)]
    {
        for p in dir.ancestors() {
            let snapshot = fsx::acl_snapshot(p).map_err(|e| {
                format!(
                    "Who can change {} can't be established ({e}), so self-update is off here.",
                    p.display()
                )
            })?;
            let aces: Vec<AceInfo> = snapshot
                .2
                .iter()
                .map(|(kind, flags, mask, sid)| AceInfo {
                    kind: *kind,
                    flags: *flags,
                    mask: *mask,
                    sid: sid.clone(),
                })
                .collect();
            if let Some(why) = acl_problem(&snapshot.0, &snapshot.1, &aces) {
                return Err(format!("{} isn't safe to update from: {why}.", p.display()));
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests;

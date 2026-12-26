//! Copies an installation sets aside, the ones older apps left behind, and whether a file can be replaced at all.
use super::{Lock, is_ours, remove_entry};
use std::path::{Path, PathBuf};

// Set-aside copies live in a folder of their own, `.aie-old-<32 hex>/`, under names ending `.aside`: Factorio refuses to start
// over a `.zip`, or a folder with an info.json, in the mods folder whose name isn't a mod's; a folder without one it ignores.
const HOLDER: &str = ".aie-old-";
pub(super) const ASIDE: &str = ".aside";

pub(super) fn new_holder(dir: &Path) -> PathBuf {
    dir.join(format!("{HOLDER}{}", uuid::Uuid::new_v4().simple()))
}

#[derive(Clone, Copy, PartialEq)]
enum Left {
    /// A holder an installation couldn't empty: the game doesn't mind it.
    Holder,
    /// What 0.2.79 and older set aside in the mods folder itself, `.aie-old-<32 hex>-<our entry>`: the game doesn't start.
    Loose,
}

fn leftover(name: &str, kind: &std::fs::FileType) -> Option<Left> {
    let rest = name.strip_prefix(HOLDER)?;
    let (id, rest) = (rest.get(..32)?, rest.get(32..)?);
    if !id.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    match rest.strip_prefix('-') {
        None => (rest.is_empty() && kind.is_dir()).then_some(Left::Holder),
        Some(entry) => is_ours(entry, kind).then_some(Left::Loose),
    }
}

fn leftovers(dir: &Path) -> Vec<(String, PathBuf, std::fs::FileType, Left)> {
    let entries = std::fs::read_dir(dir).into_iter().flatten().flatten();
    entries
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            let kind = e.file_type().ok()?;
            let left = leftover(&name, &kind)?;
            Some((name, e.path(), kind, left))
        })
        .collect()
}

/// Gets the game starting again after an older app's failed installation: loose zips are deleted, loose folders put in a holder
/// (nothing of anyone's is lost that way). Returns the names still there.
pub(super) fn mend(dir: &Path) -> Vec<String> {
    let mut loose = leftovers(dir);
    loose.retain(|l| l.3 == Left::Loose);
    if loose.is_empty() {
        return Vec::new();
    }
    // (Not while an installation is at work.)
    let Ok(_lock) = Lock::take(dir) else {
        return loose.into_iter().map(|l| l.0).collect();
    };
    let holder = new_holder(dir);
    let mut stuck = Vec::new();
    for (name, path, kind, _) in loose {
        let gone = if kind.is_dir() {
            std::fs::create_dir_all(&holder)
                .and_then(|_| std::fs::rename(&path, holder.join(format!("{name}{ASIDE}"))))
        } else {
            remove_entry(&path)
        };
        if gone.is_err() {
            stuck.push(name);
        }
    }
    let _ = std::fs::remove_dir(&holder);
    stuck.sort();
    stuck
}

/// After an installation that worked, everything set aside by an earlier one can go.
pub(super) fn sweep(dir: &Path) {
    for (_, path, _, _) in leftovers(dir) {
        let _ = remove_entry(&path);
    }
}

/// Fails when a game holds the file open without letting it be replaced (Windows), before anything is copied or moved.
pub(super) fn replaceable(path: &Path) -> std::io::Result<()> {
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        if path.symlink_metadata().is_ok_and(|m| m.is_file()) {
            // (DELETE access, which renaming over a file needs; every sharing allowed on our side.)
            std::fs::OpenOptions::new()
                .access_mode(0x0001_0000)
                .share_mode(7)
                .open(path)?;
        }
    }
    let _ = path;
    Ok(())
}

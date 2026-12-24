//! The tree as the rules of `check` see it: each file and folder is read from disk once and kept for the run, and git is asked
//! for the files once. (A rule that read for itself read the whole mod and the crates again: minutes on a busy disk.)

use crate::R;
use std::collections::HashMap;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock, Mutex, PoisonError};

type Kept<T> = LazyLock<Mutex<HashMap<PathBuf, Arc<T>>>>;

static FILES: Kept<Vec<u8>> = LazyLock::new(Default::default);
/// A folder's entries in order, each with whether it is a folder.
static FOLDERS: Kept<Vec<(PathBuf, bool)>> = LazyLock::new(Default::default);
/// A repository's files, each with whether git tracks it.
static LISTS: Kept<Vec<(bool, String)>> = LazyLock::new(Default::default);

fn once<T, E>(
    kept: &Mutex<HashMap<PathBuf, Arc<T>>>,
    path: &Path,
    read: impl FnOnce() -> Result<T, E>,
) -> Result<Arc<T>, E> {
    let mut kept = kept.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(found) = kept.get(path) {
        return Ok(found.clone());
    }
    let found = Arc::new(read()?);
    kept.insert(path.to_path_buf(), found.clone());
    Ok(found)
}

pub(crate) fn bytes(path: &Path) -> io::Result<Arc<Vec<u8>>> {
    once(&FILES, path, || std::fs::read(path))
}

/// As `std::fs::read_to_string`.
pub(crate) fn text(path: &Path) -> io::Result<String> {
    String::from_utf8(bytes(path)?.to_vec()).map_err(|_| {
        io::Error::new(
            io::ErrorKind::InvalidData,
            "stream did not contain valid UTF-8",
        )
    })
}

pub(crate) fn entries(dir: &Path) -> io::Result<Arc<Vec<(PathBuf, bool)>>> {
    once(&FOLDERS, dir, || {
        let mut found = vec![];
        for entry in std::fs::read_dir(dir)? {
            let path = entry?.path();
            let folder = path.is_dir();
            found.push((path, folder));
        }
        found.sort();
        Ok(found)
    })
}

/// What git lists in `repo`, tracked and new ones not ignored, each with whether it is tracked.
pub(crate) fn listed(repo: &Path) -> R<Arc<Vec<(bool, String)>>> {
    once(&LISTS, repo, || {
        let out = std::process::Command::new("git")
            .args([
                "ls-files",
                "-t",
                "--cached",
                "--others",
                "--exclude-standard",
            ])
            .current_dir(repo)
            .output()
            .map_err(|e| format!("git ls-files: {e}"))?;
        if !out.status.success() {
            return Err(format!("git ls-files failed ({})", out.status));
        }
        Ok(String::from_utf8_lossy(&out.stdout)
            .lines()
            .filter_map(|line| line.split_once(' '))
            .map(|(tag, path)| (tag != "?", path.to_string()))
            .collect())
    })
}

/// Conflict markers of a half-done merge in any tracked text file, as `git grep -nIE '^(<{7}|>{7}) '` told them.
pub(crate) fn merge_markers(repo: &Path) -> R<Vec<String>> {
    let (mut found, mut last) = (vec![], "");
    let files = listed(repo)?;
    for (_, path) in files.iter().filter(|(tracked, _)| *tracked) {
        // (A file in conflict is listed once for each side.)
        if path == last {
            continue;
        }
        last = path;
        // (A file removed and not yet staged is still listed.)
        let Ok(bytes) = bytes(&repo.join(path)) else {
            continue;
        };
        // (Binary as git sees it.)
        if bytes[..bytes.len().min(8000)].contains(&0) {
            continue;
        }
        for (i, line) in String::from_utf8_lossy(&bytes).lines().enumerate() {
            if line.starts_with("<<<<<<< ") || line.starts_with(">>>>>>> ") {
                found.push(format!("{path}:{}:{line}", i + 1));
            }
        }
    }
    Ok(found)
}

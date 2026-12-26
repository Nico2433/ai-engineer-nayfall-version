//! The sprite atlas a game client caches, kept between clients: one folder for every run and tree of this user, one game
//! version's files in it at a time, each written whole (the game itself makes it again when the sprites no longer match).
use crate::R;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

/// What the game keeps the atlas in (`cache-sprite-atlas`).
const FILES: [&str; 2] = ["atlas-cache.dat", "crop-cache.dat"];

/// The cache as one client got it.
pub(super) struct Atlas {
    folder: PathBuf,
    version: String,
    given: Vec<Option<SystemTime>>,
}

impl Atlas {
    /// Puts what is kept for `binary`'s version into a new client's write folder.
    pub(super) fn put(binary: &Path, write: &Path) -> R<Atlas> {
        let said = std::process::Command::new(binary)
            .arg("--version")
            .output()
            .map_err(|e| format!("{}: {e}", binary.display()))?;
        // (`Version: 2.1.28 (build ...)`)
        let version = String::from_utf8_lossy(&said.stdout)
            .split_whitespace()
            .nth(1)
            .unwrap_or("unknown")
            .to_string();
        let home = std::env::var_os("HOME").ok_or("no HOME")?;
        let folder = PathBuf::from(home).join(".cache/aie-client-atlas");
        std::fs::create_dir_all(&folder).map_err(|e| format!("{}: {e}", folder.display()))?;
        Ok(Atlas::in_folder(folder, version, write))
    }

    fn in_folder(folder: PathBuf, version: String, write: &Path) -> Atlas {
        // (A copy that fails leaves the client to make its own.)
        let given = FILES
            .map(|f| {
                std::fs::copy(folder.join(format!("{version}-{f}")), write.join(f)).ok()?;
                modified(&write.join(f))
            })
            .to_vec();
        Atlas {
            folder,
            version,
            given,
        }
    }

    /// Keeps what the client wrote itself (it has joined, so its loading is over), and drops other versions' files. Never fails a
    /// run: without it the next client loads as slowly as before.
    pub(super) fn keep(&self, write: &Path) {
        for (f, given) in FILES.iter().zip(&self.given) {
            let now = modified(&write.join(f));
            if now.is_none() || now == *given {
                continue;
            }
            let part = self.folder.join(format!("part-{}-{f}", std::process::id()));
            let to = self.folder.join(format!("{}-{f}", self.version));
            if std::fs::copy(write.join(f), &part).is_err() || std::fs::rename(&part, to).is_err() {
                let _ = std::fs::remove_file(&part);
            }
        }
        for old in std::fs::read_dir(&self.folder)
            .into_iter()
            .flatten()
            .flatten()
        {
            let name = old.file_name().to_string_lossy().into_owned();
            if !name.starts_with("part-") && !name.starts_with(&format!("{}-", self.version)) {
                let _ = std::fs::remove_file(old.path());
            }
        }
    }
}

fn modified(path: &Path) -> Option<SystemTime> {
    std::fs::metadata(path).and_then(|m| m.modified()).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_next_client_gets_what_one_wrote_and_another_version_replaces_it() {
        let top = std::env::temp_dir().join(format!("xtask-atlas-{}", std::process::id()));
        let [kept, one, two] = ["kept", "one", "two"].map(|d| {
            let d = top.join(d);
            std::fs::create_dir_all(&d).unwrap();
            d
        });
        let first = Atlas::in_folder(kept.clone(), "1.0".into(), &one);
        std::fs::write(one.join(FILES[0]), b"sprites").unwrap();
        first.keep(&one);
        let second = Atlas::in_folder(kept.clone(), "1.0".into(), &two);
        assert_eq!(std::fs::read(two.join(FILES[0])).unwrap(), b"sprites");
        second.keep(&two);
        let newer = Atlas::in_folder(kept.clone(), "2.0".into(), &one);
        std::fs::remove_file(one.join(FILES[0])).unwrap();
        std::fs::write(one.join(FILES[0]), b"new sprites").unwrap();
        newer.keep(&one);
        let left: Vec<_> = std::fs::read_dir(&kept)
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        assert_eq!(left, [format!("2.0-{}", FILES[0])]);
        std::fs::remove_dir_all(&top).unwrap();
    }
}

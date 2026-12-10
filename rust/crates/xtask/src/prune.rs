//! Keeps `rust/target` from growing without bound. Every source change gives the workspace crates new build units (one
//! `build/<crate>/<hash>` directory each, ~60 MB for engineer-core) and new incremental caches, and cargo never deletes the
//! old ones: one week of agent work left 170 GB. Run at the start of every `cargo xtask` command (right after cargo
//! built xtask) and by `cargo xtask prune`.
//!
//! The rule, per crate: a unit last built more than `KEEP` before that crate's newest unit is from an older source
//! state, so it goes. Units built together (lib, tests, bins, check and build mode, both profiles) stay. The worst case
//! of deleting one still wanted is that cargo builds it again.
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

/// How far behind a crate's newest unit one may be and still be kept.
const KEEP: Duration = Duration::from_secs(3 * 3600);

/// The bytes deleted under `target` (the workspace's target directory).
pub fn prune(target: &Path) -> u64 {
    let mut freed = 0;
    for profile in profiles(target) {
        if let Ok(crates) = fs::read_dir(profile.join("build")) {
            for krate in crates.flatten() {
                freed += prune_group(&children(&krate.path()), unit_time);
            }
        }
        // incremental/<crate>-<stable hash>/<sessions>: grouped by crate name, judged by the newest session inside.
        let incremental = children(&profile.join("incremental"));
        let mut names: Vec<String> = incremental.iter().filter_map(|p| crate_name(p)).collect();
        names.sort();
        names.dedup();
        for name in names {
            let group: Vec<PathBuf> = incremental
                .iter()
                .filter(|p| crate_name(p).as_deref() == Some(name.as_str()))
                .cloned()
                .collect();
            freed += prune_group(&group, newest_inside);
        }
    }
    freed
}

/// Prunes the workspace's target directory and says how much it freed (nothing when it freed nothing).
pub fn run() {
    let target = crate::server::root().join("rust").join("target");
    let freed = prune(&target);
    if freed >= 1 << 20 {
        eprintln!(
            "  (pruned {} MB of old build artifacts from rust/target)",
            freed >> 20
        );
    }
}

/// `target/debug`, `target/release` and `target/<triple>/<profile>`.
fn profiles(target: &Path) -> Vec<PathBuf> {
    let mut out = vec![];
    for dir in children(target) {
        if dir.join("build").is_dir() || dir.join("incremental").is_dir() {
            out.push(dir);
        } else {
            out.extend(
                children(&dir)
                    .into_iter()
                    .filter(|d| d.join("build").is_dir()),
            );
        }
    }
    out
}

fn prune_group(group: &[PathBuf], time: fn(&Path) -> Option<SystemTime>) -> u64 {
    let timed: Vec<(PathBuf, SystemTime)> = group
        .iter()
        .filter_map(|p| Some((p.clone(), time(p)?)))
        .collect();
    let Some(newest) = timed.iter().map(|(_, t)| *t).max() else {
        return 0;
    };
    let mut freed = 0;
    for (path, t) in timed {
        if newest.duration_since(t).unwrap_or_default() > KEEP {
            let size = size_of(&path);
            if fs::remove_dir_all(&path).is_ok() {
                freed += size;
            }
        }
    }
    freed
}

/// When cargo last wrote the unit: its fingerprint directory, rewritten on every build of it.
fn unit_time(unit: &Path) -> Option<SystemTime> {
    modified(&unit.join("fingerprint")).or_else(|| modified(unit))
}

fn newest_inside(dir: &Path) -> Option<SystemTime> {
    children(dir)
        .iter()
        .filter_map(|p| modified(p))
        .max()
        .or_else(|| modified(dir))
}

/// `agent-01eaoy6nt4ug3` → `agent`.
fn crate_name(p: &Path) -> Option<String> {
    let name = p.file_name()?.to_str()?;
    Some(name.rsplit_once('-')?.0.to_string())
}

fn children(dir: &Path) -> Vec<PathBuf> {
    fs::read_dir(dir)
        .map(|r| {
            r.flatten()
                .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
                .map(|e| e.path())
                .collect()
        })
        .unwrap_or_default()
}

fn modified(p: &Path) -> Option<SystemTime> {
    fs::metadata(p).and_then(|m| m.modified()).ok()
}

fn size_of(p: &Path) -> u64 {
    let Ok(meta) = fs::symlink_metadata(p) else {
        return 0;
    };
    if !meta.is_dir() {
        return meta.len();
    }
    fs::read_dir(p)
        .map(|r| r.flatten().map(|e| size_of(&e.path())).sum())
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn unit(root: &Path, krate: &str, hash: &str, age: Duration) {
        let fp = root
            .join("debug/build")
            .join(krate)
            .join(hash)
            .join("fingerprint");
        fs::create_dir_all(&fp).unwrap();
        fs::write(fp.join("x"), vec![0u8; 10]).unwrap();
        let t = SystemTime::now() - age;
        fs::File::open(&fp).unwrap().set_modified(t).unwrap();
    }

    #[test]
    fn old_units_of_a_crate_go_and_the_current_ones_and_lone_old_crates_stay() {
        let dir = std::env::temp_dir().join(format!("xtask-prune-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let h = |n: u64| Duration::from_secs(n * 3600);
        unit(&dir, "core", "new", h(0));
        unit(&dir, "core", "with-it", h(1));
        unit(&dir, "core", "old", h(10));
        unit(&dir, "syn", "only", h(200));
        assert!(prune(&dir) > 0);
        let left = |k: &str, u: &str| dir.join("debug/build").join(k).join(u).exists();
        assert!(
            left("core", "new")
                && left("core", "with-it")
                && !left("core", "old")
                && left("syn", "only")
        );
        fs::remove_dir_all(&dir).unwrap();
    }
}

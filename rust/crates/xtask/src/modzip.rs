//! The mod zip the harness stages and `mod package` writes: the one `engineer-core` embeds (built by its build.rs from `mod/` and
//! `LICENSE`). `verify` checks its members and contents against the tree, so a stale or short zip is caught before it is used.
use crate::R;
use crate::{server::root, zipread};
use std::collections::BTreeMap;
use std::io::Cursor;
use std::path::Path;

fn walk(dir: &Path, base: &Path, out: &mut BTreeMap<String, Vec<u8>>) -> R<()> {
    for e in std::fs::read_dir(dir)
        .map_err(|e| format!("{}: {e}", dir.display()))?
        .flatten()
    {
        let p = e.path();
        if e.file_type().map_err(|e| e.to_string())?.is_dir() {
            walk(&p, base, out)?;
        } else {
            let rel = p
                .strip_prefix(base)
                .expect("under base")
                .to_string_lossy()
                .replace('\\', "/");
            out.insert(
                rel,
                std::fs::read(&p).map_err(|e| format!("{}: {e}", p.display()))?,
            );
        }
    }
    Ok(())
}

/// Every member of the embedded zip is under `ai-engineer-nayfall_<version>/`, `info.json` carries that version, `LICENSE` is the
/// repository's, and the files are exactly `mod/`'s (names and bytes), the migration named after them and `LICENSE`.
pub fn verify(zip: &[u8], tree: &Path) -> R<usize> {
    let folder = format!("ai-engineer-nayfall_{}", engineer_core::VERSION);
    let mut c = Cursor::new(zip);
    let all = zipread::entries(&mut c)?;
    let mut want = BTreeMap::new();
    walk(&tree.join("mod"), &tree.join("mod"), &mut want)?;
    let (name, contents) = engineer_core::stamp::migration(&want);
    want.insert(name, contents.to_vec());
    want.insert(
        "LICENSE".into(),
        std::fs::read(tree.join("LICENSE")).map_err(|e| format!("LICENSE: {e}"))?,
    );
    let mut got = BTreeMap::new();
    for e in all.iter().filter(|e| !e.name.ends_with('/')) {
        let rel = e
            .name
            .strip_prefix(&format!("{folder}/"))
            .ok_or_else(|| format!("{} is outside {folder}/", e.name))?;
        got.insert(
            rel.to_string(),
            zipread::read(&mut c, e, zipread::MAX_MEMBER)?,
        );
    }
    if let Some(name) = want.keys().find(|n| !got.contains_key(*n)) {
        return Err(format!("the zip lacks {name}"));
    }
    if let Some(name) = got.keys().find(|n| !want.contains_key(*n)) {
        return Err(format!("the zip has {name}, which the tree doesn't"));
    }
    for (name, bytes) in &want {
        if got[name] != *bytes {
            return Err(format!("{name} differs between the zip and the tree"));
        }
    }
    let info: serde_json::Value =
        serde_json::from_slice(&got["info.json"]).map_err(|e| format!("info.json: {e}"))?;
    if info["version"] != engineer_core::VERSION {
        return Err(format!(
            "info.json says {} but the app is {}",
            info["version"],
            engineer_core::VERSION
        ));
    }
    Ok(got.len())
}

/// Writes `dist/ai-engineer-nayfall_<version>.zip` (replacing it) after checking the embedded zip.
pub fn package() -> R<std::path::PathBuf> {
    let tree = root();
    let n = verify(engineer_core::modinstall::MOD_ZIP, &tree)?;
    let out = tree
        .join("dist")
        .join(engineer_core::modinstall::zip_name());
    if let Some(d) = out.parent() {
        std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
    }
    let out = engineer_core::modinstall::write_zip(&out)?;
    println!("Wrote {} ({n} files)", out.display());
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_embedded_zip_is_the_tree_with_its_license() {
        assert!(verify(engineer_core::modinstall::MOD_ZIP, &root()).unwrap() > 10);
    }

    #[test]
    fn a_zip_missing_the_license_or_with_a_changed_file_is_refused() {
        let tree = root();
        let folder = format!("ai-engineer-nayfall_{}", engineer_core::VERSION);
        let mut c = Cursor::new(engineer_core::modinstall::MOD_ZIP);
        let all = zipread::entries(&mut c).unwrap();
        let mut files: Vec<(String, Vec<u8>)> = vec![];
        for e in all.iter().filter(|e| !e.name.ends_with('/')) {
            files.push((
                e.name.clone(),
                zipread::read(&mut c, e, zipread::MAX_MEMBER).unwrap(),
            ));
        }
        let no_license: Vec<_> = files
            .iter()
            .filter(|(n, _)| *n != format!("{folder}/LICENSE"))
            .cloned()
            .collect();
        let err = verify(&engineer_core::zipwrite::zip_stored(&no_license), &tree).unwrap_err();
        assert!(err.contains("LICENSE"), "{err}");
        let mut changed = files.clone();
        changed
            .iter_mut()
            .find(|(n, _)| n.ends_with("/control.lua"))
            .unwrap()
            .1
            .push(b'\n');
        let err = verify(&engineer_core::zipwrite::zip_stored(&changed), &tree).unwrap_err();
        assert!(err.contains("control.lua"), "{err}");
    }
}

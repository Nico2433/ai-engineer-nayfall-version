//! Zips ../../../mod (plus LICENSE) into OUT_DIR/ai-engineer-nayfall.zip, laid out as
//! `ai-engineer-nayfall_<version>/...`, deflated and
//! deterministically: sorted entries, fixed timestamps. The app embeds it to install the mod. To `mod/`'s files it adds one
//! migration (src/stamp.rs).
#[path = "src/stamp.rs"]
mod stamp;
#[path = "src/zipwrite.rs"]
#[allow(dead_code)] // `zip_stored` is for the tests
mod zipwrite;

use std::collections::BTreeMap;
use std::io::Write;
use std::path::{Path, PathBuf};

fn deflate(data: &[u8]) -> Vec<u8> {
    let mut enc = flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::best());
    enc.write_all(data).unwrap();
    enc.finish().unwrap()
}

fn walk(dir: &Path, root: &Path, out: &mut Vec<(String, PathBuf)>) {
    println!("cargo:rerun-if-changed={}", dir.display());
    for entry in std::fs::read_dir(dir).unwrap_or_else(|e| panic!("{}: {e}", dir.display())) {
        let entry = entry.unwrap();
        let path = entry.path();
        let kind = entry.file_type().unwrap();
        // A link could pull a file from outside the repo into the zip: refuse it.
        assert!(
            !kind.is_symlink(),
            "{} is a symlink; the mod folder must hold plain files only",
            path.display()
        );
        if kind.is_dir() {
            walk(&path, root, out);
        } else {
            let rel = path.strip_prefix(root).unwrap();
            let rel: Vec<String> = rel
                .components()
                .map(|c| c.as_os_str().to_string_lossy().into_owned())
                .collect();
            out.push((rel.join("/"), path));
        }
    }
}

fn main() {
    let manifest = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap());
    let repo = manifest.join("../../..");
    let mod_dir = repo.join("mod");
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=src/zipwrite.rs");
    println!("cargo:rerun-if-changed=src/stamp.rs");
    println!("cargo:rerun-if-changed={}", repo.join("LICENSE").display());
    let info: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(mod_dir.join("info.json")).unwrap()).unwrap();
    let version = info["version"].as_str().expect("mod/info.json version");
    let pkg = std::env::var("CARGO_PKG_VERSION").unwrap();
    assert_eq!(
        version, pkg,
        "mod/info.json is {version} but the crate is {pkg}: run rust/tools/sync-version.sh"
    );
    let folder = format!("ai-engineer-nayfall_{version}");
    let mut found = Vec::new();
    let root = std::fs::symlink_metadata(&mod_dir).unwrap().file_type();
    assert!(
        root.is_dir() && !root.is_symlink(),
        "{} must be a real folder, not a symlink",
        mod_dir.display()
    );
    walk(&mod_dir, &mod_dir, &mut found);
    assert!(
        !std::fs::symlink_metadata(repo.join("LICENSE"))
            .unwrap()
            .file_type()
            .is_symlink(),
        "LICENSE is a symlink"
    );
    let mut tree: BTreeMap<String, Vec<u8>> = found
        .into_iter()
        .map(|(rel, path)| (rel, std::fs::read(path).unwrap()))
        .collect();
    let (name, contents) = stamp::migration(&tree);
    tree.insert(name, contents.to_vec());
    let mut files: Vec<(String, Vec<u8>)> = tree
        .into_iter()
        .map(|(rel, bytes)| (format!("{folder}/{rel}"), bytes))
        .collect();
    files.push((
        format!("{folder}/LICENSE"),
        std::fs::read(repo.join("LICENSE")).unwrap(),
    ));
    files.sort_by(|a, b| a.0.cmp(&b.0));
    let zip = zipwrite::zip_deflated(&files, deflate);
    let out = PathBuf::from(std::env::var("OUT_DIR").unwrap()).join("ai-engineer-nayfall.zip");
    std::fs::write(out, zip).unwrap();
}

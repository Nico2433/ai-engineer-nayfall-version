//! The one member of the mod's zip that is no file of `mod/`: an empty migration named after those files. The game calls
//! `on_configuration_changed` only when the mod's version or the set of mods changes, or a save gets a JSON migration it hasn't
//! had (a Lua one is run without it). So every build whose mod differs, under the same version too, moves what older saves keep.
//! The name comes from the contents alone: every build of one tree, on every system, has the same zip, as multiplayer needs.
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;

/// The migration's name and contents for a mod of these files (name under `mod/`, bytes).
pub fn migration(files: &BTreeMap<String, Vec<u8>>) -> (String, &'static [u8]) {
    let mut hash = Sha256::new();
    for (name, bytes) in files {
        // (Lengths first: no two file lists read the same.)
        hash.update((name.len() as u64).to_le_bytes());
        hash.update(name);
        hash.update((bytes.len() as u64).to_le_bytes());
        hash.update(bytes);
    }
    let id: String = hash.finalize()[..8]
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    (format!("migrations/build-{id}.json"), b"{}\n")
}

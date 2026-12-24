//! The updater: a release's signed manifest, the files it lists, a staged copy, a switch that happens when the app has
//! exited, the previous bundle kept, and a way back.
//!
//! Trust. The manifest is verified with the minisign public key built into the *installed* app (`UPDATE_PUBLIC_KEY`) before
//! anything in it is read; each file is checked against the manifest's SHA-256 and size *as it is copied into place* (never
//! trusted from an earlier look); the target, the version (strictly newer, `x.y.z` and nothing else) and the minimum version
//! are checked. Nothing in `pending.json` is trusted: its action is an enum, its version must be canonical, and it is bound to
//! one install folder, target and installed version; what it points at is verified again.
//!
//! The switch runs in a *helper*: a copy of the installed release's own `ai-engineer`, hash-checked against the install's
//! record and run from the private update folder (never an executable that came with the update), so it holds the installed
//! key. Key rotation: sign release N with the old key, with the new public key built into release N's binary; N's helper then
//! verifies N+1 with the new key (docs/release.md).
//!
//! Layout: the *bundle* is the folder the binaries are in (it has `bundle.json`: version, target and the SHA-256 of every file);
//! the *work* folder (`<config folder>/updates`, private to the user) holds `staging/<version>`, `previous` (a verified backup),
//! `helper`, `pending.json`, `journal.json` and the transaction `lock`. See updater_fs.rs for what is trusted on disk.
use crate::config::ConfigOptions;
use crate::fsx::{self, Mode};
use crate::updater_fs::*;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

mod fetch;
mod helper;
mod layout;
mod manifest;
mod switch;
pub use fetch::*;
pub use helper::*;
pub use layout::*;
pub use manifest::*;
pub use switch::*;

/// The owner's minisign public key (the base64 line of the `.pub` file). A fork puts its own here, or empties it: with an
/// empty key `verify_manifest` refuses everything.
pub const UPDATE_PUBLIC_KEY: &str = "RWRtE3jO9wbvtD72RNbDuwLMZkK564ihzx8wzVLbg9he5wOVBBv1Pyro";

pub const MARKER: &str = "bundle.json";
const MAX_MANIFEST: u64 = 64 * 1024;
pub(crate) const MAX_SIGNATURE: u64 = 4 * 1024;
pub(crate) const MAX_FILE: u64 = 300 * 1024 * 1024;
const INTERRUPTED: &str = "interrupted";

#[cfg(test)]
mod tests;

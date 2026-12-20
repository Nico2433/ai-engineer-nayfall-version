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

/// The owner's minisign public key (the base64 line of the `.pub` file). A fork puts its own here, or empties it: with an
/// empty key `verify_manifest` refuses everything.
pub const UPDATE_PUBLIC_KEY: &str = "RWRtE3jO9wbvtD72RNbDuwLMZkK564ihzx8wzVLbg9he5wOVBBv1Pyro";

pub const MARKER: &str = "bundle.json";
const MAX_MANIFEST: u64 = 64 * 1024;
pub(crate) const MAX_SIGNATURE: u64 = 4 * 1024;
pub(crate) const MAX_FILE: u64 = 300 * 1024 * 1024;
const INTERRUPTED: &str = "interrupted";

pub fn current_target() -> &'static str {
    if cfg!(all(windows, target_arch = "x86_64")) {
        "x86_64-pc-windows-gnu"
    } else if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
        "x86_64-unknown-linux-gnu"
    } else {
        "unsupported"
    }
}

pub fn exe_name(base: &str, target: &str) -> String {
    if target.contains("windows") {
        format!("{base}.exe")
    } else {
        base.to_string()
    }
}

fn known_target(t: &str) -> bool {
    matches!(t, "x86_64-unknown-linux-gnu" | "x86_64-pc-windows-gnu")
}

/// `x.y.z`, digits only, no leading zeros, no `v`, no suffix: the only form an update version may take (it becomes a folder name).
pub fn strict_version(text: &str) -> Option<[u64; 3]> {
    let mut parts = text.split('.');
    let mut v = [0u64; 3];
    for slot in &mut v {
        let p = parts.next()?;
        if p.is_empty()
            || p.len() > 9
            || !p.bytes().all(|b| b.is_ascii_digit())
            || (p.len() > 1 && p.starts_with('0'))
        {
            return None;
        }
        *slot = p.parse().ok()?;
    }
    parts.next().is_none().then_some(v)
}

fn version_of(text: &str, what: &str) -> Result<[u64; 3], String> {
    strict_version(text).ok_or_else(|| format!("{what} isn't a plain version (x.y.z)."))
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FileEntry {
    pub name: String,
    pub sha256: String,
    pub size: u64,
    /// The release asset this file is downloaded from.
    pub asset: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Manifest {
    pub schema: u32,
    pub version: String,
    pub target: String,
    /// The oldest installed version that may update straight to this one.
    pub min_version: String,
    pub files: Vec<FileEntry>,
}

/// `bundle.json`: what is installed, with the SHA-256 of each of its files.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Marker {
    pub version: String,
    pub target: String,
    #[serde(default)]
    pub files: BTreeMap<String, String>,
}

fn is_sha(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

impl Marker {
    pub fn valid(&self) -> Result<(), String> {
        version_of(&self.version, "The bundle's version")?;
        if !known_target(&self.target) {
            return Err("The bundle's target isn't one this app knows.".into());
        }
        for (name, sha) in &self.files {
            if !allowed_file(name, &self.target) || !is_sha(sha) {
                return Err(format!("The bundle's record of {name} isn't valid."));
            }
        }
        for need in ["ai-engineer", "ai-engineer-desktop"] {
            if !self.files.contains_key(&exe_name(need, &self.target)) {
                return Err("The bundle's record has no inventory of its programs (reinstall from a release bundle).".into());
            }
        }
        Ok(())
    }
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    hex(&Sha256::digest(bytes))
}

fn plain_name(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 120
        && s.chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
        && !s.starts_with('.')
}

/// The file names a bundle for `target` may contain.
fn allowed_file(name: &str, target: &str) -> bool {
    [
        exe_name("ai-engineer", target),
        exe_name("ai-engineer-desktop", target),
        "README.md".into(),
        "LICENSE".into(),
    ]
    .iter()
    .any(|a| a == name)
}

fn is_exe(name: &str) -> bool {
    name.starts_with("ai-engineer")
}

/// Verifies the signature first, then reads and validates the manifest.
pub fn verify_manifest(
    public_key: &str,
    manifest: &[u8],
    signature: &str,
) -> Result<Manifest, String> {
    let key = public_key.trim();
    if key.is_empty() {
        return Err("This build has no update key built in (it is a placeholder until the owner creates real keys), so updates are refused.".into());
    }
    let pk = minisign_verify::PublicKey::from_base64(key).map_err(|_| {
        "The update key built into this app isn't a valid minisign key.".to_string()
    })?;
    let sig = minisign_verify::Signature::decode(signature)
        .map_err(|_| "The manifest's signature can't be read.".to_string())?;
    pk.verify(manifest, &sig, false).map_err(|_| {
        "The manifest's signature is not valid for this app's key: not installing.".to_string()
    })?;
    let m: Manifest = serde_json::from_slice(manifest)
        .map_err(|e| format!("The signed manifest can't be read: {e}"))?;
    if m.schema != 1 {
        return Err(format!(
            "The manifest's format ({}) is not known to this version.",
            m.schema
        ));
    }
    version_of(&m.version, "The manifest's version")?;
    version_of(&m.min_version, "The manifest's minimum version")?;
    if !known_target(&m.target) {
        return Err("The manifest's target isn't one this app knows.".into());
    }
    if m.files.is_empty() || m.files.len() > 8 {
        return Err("The manifest lists no files, or too many.".into());
    }
    let mut seen = std::collections::HashSet::new();
    for f in &m.files {
        if !allowed_file(&f.name, &m.target) || !plain_name(&f.name) {
            return Err(format!(
                "The manifest names a file that isn't part of a bundle: {}",
                f.name
            ));
        }
        if !plain_name(&f.asset) {
            return Err("The manifest names an asset that can't be a file name.".into());
        }
        if !is_sha(&f.sha256) {
            return Err(format!(
                "The manifest's checksum for {} isn't a SHA-256.",
                f.name
            ));
        }
        if f.size == 0 || f.size > MAX_FILE {
            return Err(format!(
                "The manifest's size for {} isn't believable.",
                f.name
            ));
        }
        if !seen.insert(f.name.clone()) {
            return Err(format!("The manifest lists {} twice.", f.name));
        }
    }
    for need in ["ai-engineer", "ai-engineer-desktop"] {
        if !seen.contains(&exe_name(need, &m.target)) {
            return Err(format!(
                "The manifest has no {}.",
                exe_name(need, &m.target)
            ));
        }
    }
    Ok(m)
}

/// Whether `m` may replace the installed `current` on `target`: same target, strictly newer, and `current` is new enough.
pub fn check_manifest(m: &Manifest, current: &str, target: &str) -> Result<(), String> {
    if m.target != target {
        return Err(format!(
            "This update is for {}, not for {target}.",
            m.target
        ));
    }
    let cur = version_of(current, "The installed version")?;
    let new = version_of(&m.version, "The manifest's version")?;
    if new <= cur {
        return Err(format!(
            "Version {} is not newer than {current}: going back or sideways is refused (use rollback to return to the previous bundle).",
            m.version
        ));
    }
    let min = version_of(&m.min_version, "The manifest's minimum version")?;
    if cur < min {
        return Err(format!(
            "Version {} can only be installed over {} or newer: download it from the release page.",
            m.version, m.min_version
        ));
    }
    Ok(())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Action {
    Update,
    Rollback,
}

/// What is waiting to be done when the app has exited, bound to one install (folder, target, installed version).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Pending {
    pub id: String,
    pub action: Action,
    /// The version to install (update) or to go back to (rollback).
    pub version: String,
    pub bundle: String,
    pub target: String,
    pub from: String,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Journal {
    id: String,
    action: Action,
    bundle: String,
    target: String,
    from: String,
    to: String,
}

/// The identity of an install: a hash of its canonical folder and its target. Everything the updater keeps for it (the backup,
/// what is pending, the journal, the helper) lives under this name, and is checked against it before it is used, so one install's
/// state can't be taken for another's.
pub fn install_id(bundle: &Path, target: &str) -> String {
    sha256_hex(format!("{}\0{target}", bundle.to_string_lossy()).as_bytes())[..16].to_string()
}

/// Where this copy of the app is installed, and where its updates are kept. `detect` says why when updates aren't possible.
#[derive(Clone, Debug)]
pub struct InstallLayout {
    pub bundle: PathBuf,
    /// `<updates folder>/<id>`: this install's own folder.
    pub work: PathBuf,
    pub id: String,
}

impl InstallLayout {
    /// `updates_root` is the folder that holds one folder per install.
    pub fn new(bundle: PathBuf, updates_root: PathBuf) -> InstallLayout {
        let bundle = bundle
            .canonicalize()
            .map(crate::updater_fs::without_verbatim_prefix)
            .unwrap_or(bundle);
        let id = install_id(&bundle, current_target());
        InstallLayout {
            work: updates_root.join(&id),
            bundle,
            id,
        }
    }

    /// From the two paths the updater mode is given: `work` must be exactly this install's own folder.
    pub fn from_work(bundle: PathBuf, work: PathBuf) -> Result<InstallLayout, String> {
        let bundle = bundle
            .canonicalize()
            .map(crate::updater_fs::without_verbatim_prefix)
            .map_err(|e| format!("{}: {e}", bundle.display()))?;
        let id = install_id(&bundle, current_target());
        if work.file_name().and_then(|n| n.to_str()) != Some(id.as_str()) {
            return Err("The update folder isn't this install's own.".into());
        }
        Ok(InstallLayout { bundle, work, id })
    }

    /// Err: why updating from the app is off (a package-managed install, a build that isn't a bundle, a folder others can change).
    pub fn detect(options: &ConfigOptions) -> Result<InstallLayout, String> {
        // An AppImage runs from a temporary mount; it updates by saving a new .AppImage file (updater_appimage.rs), not as a bundle.
        if std::env::var_os("APPIMAGE").is_some_and(|a| !a.is_empty()) {
            return Err("This copy is an AppImage: it updates from the app window (Settings > App & updates), not from this command.".into());
        }
        if let Some((_, kind)) = crate::updater_appimage::running_single_file() {
            return Err(format!(
                "This copy is a single {} (nothing is installed beside it): it updates from the app window (Settings > App & updates), not from this command.",
                kind.noun()
            ));
        }
        let exe = std::env::current_exe()
            .and_then(|p| {
                p.canonicalize()
                    .map(crate::updater_fs::without_verbatim_prefix)
            })
            .map_err(|e| format!("Can't tell where the app is installed: {e}"))?;
        let bundle = exe
            .parent()
            .ok_or("Can't tell where the app is installed.")?
            .to_path_buf();
        if is_system_path(&bundle) {
            return Err("This copy is managed by your system's package manager (or an installer): update it there.".into());
        }
        if read_marker(&bundle).is_none() {
            return Err("This copy isn't an installed release bundle (a development build, say), so it doesn't update itself.".into());
        }
        trusted_install_dir(&bundle).map_err(|e| format!("Not updating: {e}"))?;
        let probe = bundle.join(format!(".write-test-{}", uuid::Uuid::new_v4().simple()));
        create_new(&probe, Mode::Private).map_err(|_| {
            "The folder the app is in can't be written by you: update it by hand.".to_string()
        })?;
        let _ = std::fs::remove_file(&probe);
        // The settings folder as an absolute, canonical path (AI_ENGINEER_HOME may be relative); when it can't be resolved,
        // updating is refused rather than guessed.
        let config =
            canonical_dir(&options.dir(true)?).map_err(|e| format!("Not updating: {e}"))?;
        Ok(InstallLayout::new(bundle, config.join("updates")))
    }

    /// The install folder is trusted and the update folders exist, private to the user.
    pub fn verify(&self) -> Result<(), String> {
        trusted_install_dir(&self.bundle)?;
        // The helper runs from here: the whole chain above it must be the user's alone too, not only the folders we make.
        let root = self
            .work
            .parent()
            .ok_or("The update folder has no parent.")?
            .to_path_buf();
        let config = root
            .parent()
            .ok_or("The update folder has no parent.")?
            .to_path_buf();
        trusted_chain(&config)
            .map_err(|e| format!("The settings folder isn't safe to run updates from: {e}"))?;
        private_dir(&root, &config)?;
        private_dir(&self.work, &root)?;
        for sub in ["staging", "helper"] {
            private_dir(&self.work.join(sub), &root)?;
        }
        Ok(())
    }

    /// The backup folder is this install's: its identity file says so.
    fn backup_is_ours(&self) -> Result<(), String> {
        let said = read_small(&self.previous().join("identity"), 64)
            .map_err(|_| "The backup has no identity: not using it.".to_string())?;
        if String::from_utf8_lossy(&said).trim() != self.id {
            return Err("The backup belongs to another install: not using it.".into());
        }
        Ok(())
    }

    fn bundle_str(&self) -> String {
        self.bundle.to_string_lossy().into_owned()
    }
    fn pending_path(&self) -> PathBuf {
        self.work.join("pending.json")
    }
    fn journal_path(&self) -> PathBuf {
        self.work.join("journal.json")
    }
    pub fn staging(&self, version: &str) -> PathBuf {
        self.work.join("staging").join(version)
    }
    pub fn previous(&self) -> PathBuf {
        self.work.join("previous")
    }
    pub fn helper_dir(&self) -> PathBuf {
        self.work.join("helper")
    }
    pub fn installed(&self) -> Option<Marker> {
        read_marker(&self.bundle)
    }
    pub fn previous_version(&self) -> Option<String> {
        read_marker(&self.previous()).map(|m| m.version)
    }
    pub fn pending(&self) -> Option<Pending> {
        read_small(&self.pending_path(), 4096)
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
    }
    /// A switch was interrupted and has not been repaired (status says so; only `repair` or the next switch acts on it).
    pub fn interrupted(&self) -> bool {
        std::fs::symlink_metadata(self.journal_path()).is_ok()
    }
}

fn is_system_path(p: &Path) -> bool {
    let s = p.to_string_lossy().replace('\\', "/").to_lowercase();
    [
        "/usr/",
        "/opt/",
        "/nix/store",
        "/snap/",
        "/var/lib/flatpak",
        "/app/",
        "/bin/",
    ]
    .iter()
    .any(|pre| s.starts_with(pre))
        || s.contains("/program files")
}

/// The marker of a bundle folder if it is there and valid.
pub fn read_marker(dir: &Path) -> Option<Marker> {
    let m: Marker = serde_json::from_slice(&read_small(&dir.join(MARKER), 64 * 1024).ok()?).ok()?;
    m.valid().ok().map(|_| m)
}

pub fn write_marker(dir: &Path, m: &Marker) -> Result<(), String> {
    fsx::write_atomic(
        &dir.join(MARKER),
        serde_json::to_string_pretty(m)
            .unwrap_or_default()
            .as_bytes(),
        Mode::Private,
    )
}

fn write_json<T: Serialize>(path: &Path, v: &T) -> Result<(), String> {
    fsx::write_atomic(
        path,
        serde_json::to_string(v).unwrap_or_default().as_bytes(),
        Mode::Private,
    )
}

/// What it takes to fetch a URL (the real one follows GitHub's own redirects by hand; tests answer from memory).
#[allow(async_fn_in_trait)]
pub trait Fetcher {
    async fn get(&self, url: &str, max: u64) -> Result<Vec<u8>, String>;
}

pub(crate) fn asset_url(release: &Value, name: &str, repo: &str) -> Result<String, String> {
    let url = release["assets"]
        .as_array()
        .and_then(|a| a.iter().find(|x| x["name"] == name))
        .and_then(|x| x["browser_download_url"].as_str())
        .ok_or_else(|| format!("The release has no {name}."))?;
    let prefix = format!("https://github.com/{repo}/releases/download/");
    if !url.starts_with(&prefix) {
        return Err(format!(
            "The release's {name} isn't hosted where this app looks for updates."
        ));
    }
    Ok(url.to_string())
}

pub fn manifest_asset(target: &str) -> String {
    format!("manifest-{target}.json")
}

/// Downloads, verifies and stages the update a release offers, and marks it to be installed when the app exits.
pub async fn stage<F: Fetcher>(
    fetcher: &F,
    public_key: &str,
    release: &Value,
    repo: &str,
    layout: &InstallLayout,
    current: &str,
    target: &str,
) -> Result<String, String> {
    if release["draft"] == true || release["prerelease"] == true {
        return Err("The latest release is a draft or pre-release: not installing it.".into());
    }
    layout.verify()?;
    let _lock = TxLock::take(&layout.work)?;
    let installed = layout
        .installed()
        .ok_or("This copy has no valid bundle record (bundle.json): it doesn't update itself.")?;
    if installed.target != target || installed.version != current {
        return Err(
            "The bundle's record doesn't match the program that is running: not updating.".into(),
        );
    }
    let name = manifest_asset(target);
    if asset_url(release, &name, repo).is_err() {
        // A release carries one program file per system: its updates are that file, saved beside the running one (updater_appimage.rs).
        let file = if target.contains("windows") {
            "AI-Engineer-<version>-windows.exe"
        } else {
            "AI-Engineer-<version>-x86_64.AppImage"
        };
        return Err(format!(
            "This is a folder install, and releases have one program file now: download the new {file} from the release page."
        ));
    }
    let manifest = fetcher
        .get(&asset_url(release, &name, repo)?, MAX_MANIFEST)
        .await?;
    let sig = fetcher
        .get(
            &asset_url(release, &format!("{name}.minisig"), repo)?,
            MAX_SIGNATURE,
        )
        .await?;
    let m = verify_manifest(public_key, &manifest, &String::from_utf8_lossy(&sig))?;
    check_manifest(&m, current, target)?;
    let tag = release["tag_name"]
        .as_str()
        .map(|t| t.trim_start_matches('v'))
        .and_then(strict_version);
    if tag != strict_version(&m.version) {
        return Err("The release's tag and the signed manifest disagree about the version.".into());
    }
    let staging = layout.work.join("staging");
    let dir = layout.staging(&m.version);
    let partial = staging.join(format!("{}.partial", m.version));
    let _ = std::fs::remove_dir_all(&partial);
    let _ = std::fs::remove_dir_all(&dir);
    private_dir(&partial, layout.work.parent().unwrap_or(&layout.work))?;
    let result = async {
        for f in &m.files {
            let bytes = fetcher
                .get(&asset_url(release, &f.asset, repo)?, f.size)
                .await?;
            check_file(f, &bytes)?;
            fsx::write_atomic(
                &partial.join(&f.name),
                &bytes,
                Mode::private(is_exe(&f.name)),
            )?;
        }
        fsx::write_atomic(&partial.join("manifest.json"), &manifest, Mode::Private)?;
        fsx::write_atomic(&partial.join("manifest.json.minisig"), &sig, Mode::Private)?;
        std::fs::rename(&partial, &dir).map_err(|e| e.to_string())?;
        sync_dir(&staging);
        Ok::<(), String>(())
    }
    .await;
    if let Err(e) = result {
        let _ = std::fs::remove_dir_all(&partial);
        return Err(e);
    }
    let pending = Pending {
        id: layout.id.clone(),
        action: Action::Update,
        version: m.version.clone(),
        bundle: layout.bundle_str(),
        target: target.into(),
        from: installed.version,
    };
    write_json(&layout.pending_path(), &pending)?;
    Ok(m.version)
}

fn check_file(f: &FileEntry, bytes: &[u8]) -> Result<(), String> {
    if bytes.len() as u64 != f.size {
        return Err(format!("{} has the wrong size: not installing.", f.name));
    }
    if sha256_hex(bytes) != f.sha256 {
        return Err(format!(
            "{} doesn't match its checksum (it was changed or damaged): not installing.",
            f.name
        ));
    }
    Ok(())
}

/// Every file of a marker's inventory is there, a real file, and has the recorded hash.
fn verify_inventory(dir: &Path, m: &Marker) -> Result<(), String> {
    for (name, sha) in &m.files {
        if hash_file(&dir.join(name))? != *sha {
            return Err(format!(
                "{name} in {} doesn't match its record.",
                dir.display()
            ));
        }
    }
    Ok(())
}

/// Marks the previous bundle to be put back when the app exits (after checking that it is whole).
pub fn schedule_rollback(layout: &InstallLayout, target: &str) -> Result<String, String> {
    layout.verify()?;
    let _lock = TxLock::take(&layout.work)?;
    let installed = layout
        .installed()
        .ok_or("This copy has no valid bundle record: it doesn't update itself.")?;
    let prev =
        read_marker(&layout.previous()).ok_or("There is no previous version to go back to.")?;
    layout.backup_is_ours()?;
    if prev.target != target || installed.target != target {
        return Err("The previous version is for another platform: can't go back to it.".into());
    }
    if version_of(&prev.version, "The previous version")?
        >= version_of(&installed.version, "The installed version")?
    {
        return Err(
            "The previous version isn't older than the installed one: nothing to go back to."
                .into(),
        );
    }
    verify_inventory(&layout.previous(), &prev)
        .map_err(|e| format!("The previous version is incomplete or damaged: {e}"))?;
    let pending = Pending {
        id: layout.id.clone(),
        action: Action::Rollback,
        version: prev.version.clone(),
        bundle: layout.bundle_str(),
        target: target.into(),
        from: installed.version,
    };
    write_json(&layout.pending_path(), &pending)?;
    Ok(prev.version)
}

fn size_in(dir: &Path, name: &str) -> Result<u64, String> {
    Ok(plain_file(&dir.join(name))?.len())
}

/// Brings the bundle back to the previous version a journal says it should be, after verifying the whole backup.
fn recover_locked(layout: &InstallLayout, target: &str) -> Result<bool, String> {
    if !layout.interrupted() {
        return Ok(false);
    }
    let keep = |why: &str| {
        format!(
            "{why} The interrupted update's journal is kept; the install may be inconsistent: reinstall from a release bundle if the programs don't start."
        )
    };
    let j: Journal = serde_json::from_slice(&read_small(&layout.journal_path(), 4096)?)
        .map_err(|_| keep("The journal can't be read."))?;
    if j.id != layout.id || j.bundle != layout.bundle_str() || j.target != target {
        return Err(keep("The journal belongs to another install or platform."));
    }
    layout.backup_is_ours().map_err(|e| keep(&e))?;
    version_of(&j.from, "The journal's version")?;
    version_of(&j.to, "The journal's version")?;
    let prev_dir = layout.previous();
    let prev =
        read_marker(&prev_dir).ok_or_else(|| keep("The backup's record is missing or invalid."))?;
    let expected = match j.action {
        Action::Update => &j.from,
        Action::Rollback => &j.to,
    };
    if prev.target != target || &prev.version != expected {
        return Err(keep("The backup isn't the version this journal expects."));
    }
    verify_inventory(&prev_dir, &prev)
        .map_err(|e| keep(&format!("The backup is damaged ({e}).")))?;
    for (name, sha) in &prev.files {
        put_verified(
            &prev_dir,
            &layout.bundle,
            name,
            sha,
            size_in(&prev_dir, name)?,
            is_exe(name),
        )
        .map_err(|e| keep(&e))?;
    }
    write_marker(&layout.bundle, &prev)?;
    let _ = std::fs::remove_file(layout.journal_path());
    let _ = std::fs::remove_file(layout.pending_path());
    sync_dir(&layout.work);
    Ok(true)
}

/// `update repair`: puts the previous version back if a switch was interrupted. Nothing else does this behind your back
/// except the next switch; `status` only reports it.
pub fn repair(layout: &InstallLayout, target: &str) -> Result<bool, String> {
    layout.verify()?;
    let _lock = TxLock::take(&layout.work)?;
    recover_locked(layout, target)
}

/// Does what `pending.json` says, after checking it belongs to this install. Run by the helper after the app has exited.
/// `stop_after`: a drill's interruption (None in real use).
pub fn apply_pending(
    layout: &InstallLayout,
    public_key: &str,
    target: &str,
    stop_after: Option<usize>,
) -> Result<String, String> {
    layout.verify()?;
    let _lock = TxLock::take(&layout.work)?;
    recover_locked(layout, target)?;
    let pending = layout
        .pending()
        .ok_or("Nothing is waiting to be installed.")?;
    let installed = layout
        .installed()
        .ok_or("The installed bundle has no valid record.")?;
    version_of(&pending.version, "The pending version")?;
    if pending.id != layout.id
        || pending.bundle != layout.bundle_str()
        || pending.target != target
        || installed.target != target
        || pending.from != installed.version
    {
        return Err("What is pending doesn't belong to this install (another folder, platform or version): not doing it.".into());
    }
    let result = match pending.action {
        Action::Update => switch_update(
            layout,
            public_key,
            target,
            &pending.version,
            &installed,
            stop_after,
        ),
        Action::Rollback => {
            switch_rollback(layout, &installed, &pending.version, target, stop_after)
        }
    };
    match result {
        Ok(text) => {
            let _ = std::fs::remove_file(layout.pending_path());
            let _ = std::fs::remove_file(layout.journal_path());
            sync_dir(&layout.work);
            Ok(text)
        }
        // A failure after the journal was written: put the previous version back now (an interruption, a crash, is left for
        // `repair` or the next switch).
        Err(e) if e != INTERRUPTED && layout.interrupted() => {
            match recover_locked(layout, target) {
                Ok(_) => Err(format!("{e} (the previous version was put back)")),
                Err(r) => Err(format!(
                    "{e}; and putting the previous version back failed: {r}"
                )),
            }
        }
        Err(e) => Err(e),
    }
}

fn write_journal(
    layout: &InstallLayout,
    action: Action,
    from: &str,
    to: &str,
    target: &str,
) -> Result<(), String> {
    let j = Journal {
        id: layout.id.clone(),
        action,
        bundle: layout.bundle_str(),
        target: target.into(),
        from: from.into(),
        to: to.into(),
    };
    write_json(&layout.journal_path(), &j)
}

fn switch_update(
    layout: &InstallLayout,
    key: &str,
    target: &str,
    version: &str,
    installed: &Marker,
    stop_after: Option<usize>,
) -> Result<String, String> {
    let dir = layout.staging(version);
    plain_dir(&dir)?;
    // The signature and the rules, from the staged bytes (read once; what is parsed is what was verified).
    let manifest = read_small(&dir.join("manifest.json"), MAX_MANIFEST)
        .map_err(|_| "The staged update is missing.".to_string())?;
    let sig = String::from_utf8_lossy(
        &read_small(&dir.join("manifest.json.minisig"), MAX_SIGNATURE)
            .map_err(|_| "The staged update has no signature.".to_string())?,
    )
    .into_owned();
    let m = verify_manifest(key, &manifest, &sig)?;
    check_manifest(&m, &installed.version, target)?;
    if m.version != version {
        return Err("The staged update isn't the version that was announced.".into());
    }
    for f in &m.files {
        if size_in(&dir, &f.name)? != f.size {
            return Err(format!("The staged {} has the wrong size.", f.name));
        }
    }
    make_backup(layout, installed)?;
    write_journal(layout, Action::Update, &installed.version, version, target)?;
    // Each file is hashed as it is copied into place (the check and the copy are one read), then the record moves last.
    for (i, f) in m.files.iter().enumerate() {
        if stop_after == Some(i) {
            return Err(INTERRUPTED.into());
        }
        put_verified(
            &dir,
            &layout.bundle,
            &f.name,
            &f.sha256,
            f.size,
            is_exe(&f.name),
        )?;
    }
    let files = m
        .files
        .iter()
        .map(|f| (f.name.clone(), f.sha256.clone()))
        .collect();
    write_marker(
        &layout.bundle,
        &Marker {
            version: m.version.clone(),
            target: m.target.clone(),
            files,
        },
    )?;
    let _ = std::fs::remove_dir_all(&dir);
    Ok(format!(
        "Updated from {} to {}.",
        installed.version, m.version
    ))
}

/// A verified copy of the installed bundle (every file hashed as copied and compared with the install's record), flushed,
/// moved into place as `previous`.
fn make_backup(layout: &InstallLayout, installed: &Marker) -> Result<(), String> {
    let partial = layout.work.join("previous.partial");
    let _ = std::fs::remove_dir_all(&partial);
    private_dir(&partial, layout.work.parent().unwrap_or(&layout.work))?;
    for (name, sha) in &installed.files {
        let (got, _) = copy_hashed(&layout.bundle.join(name), &partial.join(name), is_exe(name))?;
        if &got != sha {
            let _ = std::fs::remove_dir_all(&partial);
            return Err(format!(
                "The installed {name} doesn't match the install's record: not updating (reinstall from a release bundle)."
            ));
        }
    }
    write_marker(&partial, installed)?;
    fsx::write_atomic(
        &partial.join("identity"),
        layout.id.as_bytes(),
        Mode::Private,
    )?;
    sync_dir(&partial);
    let _ = std::fs::remove_dir_all(layout.previous());
    std::fs::rename(&partial, layout.previous()).map_err(|e| e.to_string())?;
    sync_dir(&layout.work);
    Ok(())
}

fn switch_rollback(
    layout: &InstallLayout,
    installed: &Marker,
    version: &str,
    target: &str,
    stop_after: Option<usize>,
) -> Result<String, String> {
    let prev_dir = layout.previous();
    let prev = read_marker(&prev_dir).ok_or("There is no previous version to go back to.")?;
    layout.backup_is_ours()?;
    if prev.version != version || prev.target != target {
        return Err("The previous bundle isn't the one that was scheduled.".into());
    }
    if version_of(&prev.version, "The previous version")?
        >= version_of(&installed.version, "The installed version")?
    {
        return Err("The previous version isn't older than the installed one.".into());
    }
    verify_inventory(&prev_dir, &prev)
        .map_err(|e| format!("The previous version is damaged: {e}"))?;
    write_journal(
        layout,
        Action::Rollback,
        &installed.version,
        &prev.version,
        target,
    )?;
    for (i, (name, sha)) in prev.files.iter().enumerate() {
        if stop_after == Some(i) {
            return Err(INTERRUPTED.into());
        }
        put_verified(
            &prev_dir,
            &layout.bundle,
            name,
            sha,
            size_in(&prev_dir, name)?,
            is_exe(name),
        )?;
    }
    write_marker(&layout.bundle, &prev)?;
    Ok(format!(
        "Went back from {} to {}.",
        installed.version, prev.version
    ))
}

/// Where a helper's program comes from: the installed release (an update, a rollback), or the verified backup (a repair: the
/// installed programs may be half replaced then).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum HelperFrom {
    Installed,
    Backup,
}

/// A private copy of a trusted console program, checked against its record: what runs the switch. Returns it with the hash it was
/// checked against, so the caller can check again just before running it.
pub fn prepare_helper(
    layout: &InstallLayout,
    target: &str,
    from: HelperFrom,
) -> Result<(PathBuf, String), String> {
    layout.verify()?;
    let (dir, marker) = match from {
        HelperFrom::Installed => (
            layout.bundle.clone(),
            layout
                .installed()
                .ok_or("This copy has no valid bundle record.")?,
        ),
        HelperFrom::Backup => {
            layout.backup_is_ours()?;
            (
                layout.previous(),
                read_marker(&layout.previous())
                    .ok_or("The backup's record is missing or invalid.")?,
            )
        }
    };
    if marker.target != target {
        return Err("The bundle is for another platform.".into());
    }
    let name = exe_name("ai-engineer", target);
    let expected = marker
        .files
        .get(&name)
        .ok_or("The bundle has no record of its console program.")?
        .clone();
    let helpers = layout.helper_dir();
    // Helpers of earlier updates are removed (a running one can't be on Windows: that is left for next time).
    if let Ok(rd) = std::fs::read_dir(&helpers) {
        for e in rd.flatten() {
            let _ = std::fs::remove_file(e.path());
        }
    }
    let dst = helpers.join(exe_name(
        &format!("ai-engineer-helper-{}", uuid::Uuid::new_v4().simple()),
        target,
    ));
    let (got, _) = copy_hashed(&dir.join(&name), &dst, true)?;
    if got != expected {
        let _ = std::fs::remove_file(&dst);
        return Err("The console program doesn't match its record: not starting an update.".into());
    }
    Ok((dst, expected))
}

/// The updater mode: only from the helper's own folder, only once the app (`parent_pid`) is gone and no copy of it answers;
/// then it applies what is pending, with the installed release's key.
pub fn run_switch(
    bundle: PathBuf,
    work: PathBuf,
    parent_pid: u32,
    repair_mode: bool,
) -> Result<String, String> {
    let work = work
        .canonicalize()
        .map(crate::updater_fs::without_verbatim_prefix)
        .map_err(|e| e.to_string())?;
    let layout = InstallLayout::from_work(bundle, work)?;
    let exe = std::env::current_exe()
        .and_then(|p| {
            p.canonicalize()
                .map(crate::updater_fs::without_verbatim_prefix)
        })
        .map_err(|e| e.to_string())?;
    let helper_dir = layout
        .helper_dir()
        .canonicalize()
        .map(crate::updater_fs::without_verbatim_prefix)
        .map_err(|e| e.to_string())?;
    if exe.parent() != Some(helper_dir.as_path()) {
        return Err("The updater mode only runs from the update folder's helper.".into());
    }
    let finish = |r: Result<String, String>| {
        let line = match &r {
            Ok(t) => t.clone(),
            Err(e) => format!("The update did not install: {e}"),
        };
        let _ = fsx::write_atomic(
            &layout.work.join("last-result.txt"),
            line.as_bytes(),
            Mode::Private,
        );
        r
    };
    // Fail closed: nothing is replaced unless the app has really exited.
    if !wait_gone(parent_pid, 60) {
        return finish(Err("The app didn't exit in time.".into()));
    }
    for _ in 0..50 {
        if !crate::instance::running(crate::instance::PORT) {
            return finish(if repair_mode {
                repair(&layout, current_target()).map(|done| {
                    if done {
                        "An interrupted update was found and the previous version is back in place."
                    } else {
                        "Nothing to repair."
                    }
                    .to_string()
                })
            } else {
                apply_pending(&layout, UPDATE_PUBLIC_KEY, current_target(), None)
            });
        }
        std::thread::sleep(std::time::Duration::from_millis(200));
    }
    finish(Err("A copy of the app is still running.".into()))
}

/// Starts the updater mode from `helper` and lets it go on by itself. Right before it runs, the install's folders are checked
/// again and the helper is hashed again.
pub fn spawn_switch(
    layout: &InstallLayout,
    helper: &Path,
    sha: &str,
    repair_mode: bool,
) -> Result<(), String> {
    layout.verify()?;
    if hash_file(helper)? != sha {
        let _ = std::fs::remove_file(helper);
        return Err("The helper changed after it was checked: not starting it.".into());
    }
    let mut cmd = std::process::Command::new(helper);
    cmd.arg("update-switch")
        .arg(std::process::id().to_string())
        .arg(&layout.bundle)
        .arg(&layout.work)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    if repair_mode {
        cmd.arg("repair");
    }
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        cmd.process_group(0);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP | CREATE_NO_WINDOW
        cmd.creation_flags(0x0000_0008 | 0x0000_0200 | 0x0800_0000);
    }
    cmd.spawn()
        .map(|_| ())
        .map_err(|e| format!("Couldn't start the updater: {e}"))
}

/// Prepares the helper (from the installed release) and starts it for the pending action: when this process ends it does its work.
pub fn spawn_switch_for(layout: &InstallLayout) -> Result<(), String> {
    let (helper, sha) = prepare_helper(layout, current_target(), HelperFrom::Installed)?;
    spawn_switch(layout, &helper, &sha, false)
}

/// `update repair`: when this process ends, a helper taken from the verified backup (not from the install, which may be half
/// replaced, and not from the bundle at all) puts the previous version back. Ok(false): nothing was interrupted.
pub fn spawn_repair(layout: &InstallLayout) -> Result<bool, String> {
    layout.verify()?;
    if !layout.interrupted() {
        return Ok(false);
    }
    let (helper, sha) = prepare_helper(layout, current_target(), HelperFrom::Backup)?;
    spawn_switch(layout, &helper, &sha, true)?;
    Ok(true)
}

/// If an update (or a rollback) is waiting, starts the updater mode for when this process ends. Returns whether it did.
pub fn spawn_pending_switch(options: &ConfigOptions) -> bool {
    let Ok(layout) = InstallLayout::detect(options) else {
        return false;
    };
    layout.pending().is_some() && spawn_switch_for(&layout).is_ok()
}

/// `ai-engineer update secure`: the folder of a release bundle becomes the user's alone to change. Refuses anything that isn't a
/// self-managed bundle (a package-managed or system folder, a folder with no bundle record) *before* changing any permission.
pub fn secure_bundle(dir: &Path) -> Result<(), String> {
    let dir = dir
        .canonicalize()
        .map(crate::updater_fs::without_verbatim_prefix)
        .map_err(|e| format!("{}: {e}", dir.display()))?;
    if is_system_path(&dir) {
        return Err("This copy is managed by your system's package manager (or an installer): its folder isn't changed.".into());
    }
    if read_marker(&dir).is_none() {
        return Err("This folder isn't an installed release bundle (no valid bundle.json): its permissions aren't changed.".into());
    }
    secure_install_dir(&dir)
}

/// Redirects of a release asset go to GitHub's release-asset hosts and nowhere else.
pub fn allowed_redirect_host(host: &str) -> bool {
    matches!(
        host,
        "objects.githubusercontent.com" | "release-assets.githubusercontent.com"
    )
}

/// The real fetcher: HTTPS only, the release's own address first, redirects followed by hand (at most 4) only to the
/// release-asset hosts, size capped.
pub struct HttpFetcher;

impl Fetcher for HttpFetcher {
    async fn get(&self, url: &str, max: u64) -> Result<Vec<u8>, String> {
        use futures_util::StreamExt;
        let mut url = url.to_string();
        for hop in 0..5 {
            let parsed =
                url::Url::parse(&url).map_err(|_| "A download address isn't valid.".to_string())?;
            let host_ok = parsed.host_str().is_some_and(|h| {
                if hop == 0 {
                    h == "github.com"
                } else {
                    allowed_redirect_host(h)
                }
            });
            if parsed.scheme() != "https"
                || !host_ok
                || parsed.username() != ""
                || parsed.password().is_some()
            {
                return Err(
                    "A download points somewhere other than GitHub's release hosts: refused."
                        .into(),
                );
            }
            let response = crate::http::no_redirect_client()
                .get(parsed)
                .header("user-agent", "ai-engineer-updater")
                .timeout(std::time::Duration::from_secs(600))
                .send()
                .await
                .map_err(|e| e.without_url().to_string())?;
            if response.status().is_redirection() {
                let next = response
                    .headers()
                    .get("location")
                    .and_then(|v| v.to_str().ok())
                    .ok_or("A redirect has no destination.")?;
                url = url::Url::parse(&url)
                    .and_then(|b| b.join(next))
                    .map_err(|_| "A redirect has an invalid destination.".to_string())?
                    .to_string();
                continue;
            }
            if !response.status().is_success() {
                return Err(format!(
                    "The download answered {}.",
                    response.status().as_u16()
                ));
            }
            if response.content_length().is_some_and(|n| n > max) {
                return Err("A download is bigger than the manifest says: refused.".into());
            }
            let mut body = Vec::new();
            let mut stream = response.bytes_stream();
            while let Some(chunk) = stream.next().await {
                let chunk = chunk.map_err(|e| e.without_url().to_string())?;
                if body.len() as u64 + chunk.len() as u64 > max {
                    return Err("A download is bigger than the manifest says: refused.".into());
                }
                body.extend_from_slice(&chunk);
            }
            return Ok(body);
        }
        Err("Too many redirects.".into())
    }
}

#[cfg(test)]
mod tests;

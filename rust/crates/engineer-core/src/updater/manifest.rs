//! The release manifest: what is signed and what it may hold.
use super::*;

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

pub(super) fn known_target(t: &str) -> bool {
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

pub(super) fn version_of(text: &str, what: &str) -> Result<[u64; 3], String> {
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

pub(super) fn is_sha(s: &str) -> bool {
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

pub(super) fn plain_name(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 120
        && s.chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
        && !s.starts_with('.')
}

/// The file names a bundle for `target` may contain.
pub(super) fn allowed_file(name: &str, target: &str) -> bool {
    [
        exe_name("ai-engineer", target),
        exe_name("ai-engineer-desktop", target),
        "README.md".into(),
        "LICENSE".into(),
    ]
    .iter()
    .any(|a| a == name)
}

pub(super) fn is_exe(name: &str) -> bool {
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

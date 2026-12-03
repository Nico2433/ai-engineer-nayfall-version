//! The updater: a release's signed manifest, the files it lists, a staged copy, a switch that happens when the app has
//! exited, the previous bundle kept, and a way back.
//!
//! Trust: the manifest is verified with the minisign public key built into the app (`UPDATE_PUBLIC_KEY`) before anything in it is
//! read; each file is then checked against the manifest's SHA-256 and size. The target, the version (never a downgrade, never
//! the same one) and the minimum version it can update from are checked too. The key in the source is a PLACEHOLDER that
//! refuses every update until the owner creates real keys (docs/release.md).
//!
//! Layout: the *bundle* is the directory the running binaries are in (it has `bundle.json`, the marker that says "installed
//! from a release bundle"); the *work* directory (`<config dir>/updates`) holds `staging/<version>`, `previous`, `pending.json`
//! and `journal.json`. Nothing is installed while the app runs: staging only writes into `work`; the switch is done by the
//! *staged* binary in updater mode once the app has exited, so no running file is replaced (Windows keeps them locked).
use crate::config::ConfigOptions;
use crate::updates::parse_version;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};

/// The owner's minisign public key (the base64 line of the `.pub` file). EMPTY on purpose: until it is filled in with a real
/// key, `verify_manifest` refuses everything.
pub const UPDATE_PUBLIC_KEY: &str = "";

pub const MARKER: &str = "bundle.json";
const MAX_MANIFEST: u64 = 64 * 1024;
const MAX_SIGNATURE: u64 = 4 * 1024;
const MAX_FILE: u64 = 300 * 1024 * 1024;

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

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Marker {
    pub version: String,
    pub target: String,
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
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
    parse_version(&m.version).ok_or("The manifest's version isn't a version.")?;
    parse_version(&m.min_version).ok_or("The manifest's minimum version isn't a version.")?;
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
        if f.sha256.len() != 64 || !f.sha256.chars().all(|c| matches!(c, '0'..='9' | 'a'..='f')) {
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
    let cur = parse_version(current).ok_or("The installed version isn't a version.")?;
    let new = parse_version(&m.version).ok_or("The manifest's version isn't a version.")?;
    if new <= cur {
        return Err(format!(
            "Version {} is not newer than {current}: going back or sideways is refused (use rollback to return to the previous bundle).",
            m.version
        ));
    }
    let min =
        parse_version(&m.min_version).ok_or("The manifest's minimum version isn't a version.")?;
    if cur < min {
        return Err(format!(
            "Version {} can only be installed over {} or newer: download it from the release page.",
            m.version, m.min_version
        ));
    }
    Ok(())
}

/// Where this copy of the app is installed, and where its updates are kept. `detect` says why when updates aren't possible.
#[derive(Clone, Debug)]
pub struct InstallLayout {
    pub bundle: PathBuf,
    pub work: PathBuf,
}

impl InstallLayout {
    pub fn new(bundle: PathBuf, work: PathBuf) -> InstallLayout {
        InstallLayout { bundle, work }
    }

    /// Err: why updating from the app is off (a package-managed install, a build that isn't a bundle, a folder that can't be written).
    pub fn detect(options: &ConfigOptions) -> Result<InstallLayout, String> {
        let exe = std::env::current_exe()
            .and_then(|p| p.canonicalize())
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
        let probe = bundle.join(format!(".write-test-{}", std::process::id()));
        std::fs::write(&probe, b"").map_err(|_| {
            "The folder the app is in can't be written by you: update it by hand.".to_string()
        })?;
        let _ = std::fs::remove_file(&probe);
        Ok(InstallLayout {
            bundle,
            work: options.dir(true).join("updates"),
        })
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
    pub fn installed(&self) -> Option<Marker> {
        read_marker(&self.bundle)
    }
    pub fn previous_version(&self) -> Option<String> {
        read_marker(&self.previous()).map(|m| m.version)
    }
    pub fn pending(&self) -> Option<Pending> {
        std::fs::read_to_string(self.pending_path())
            .ok()
            .and_then(|t| serde_json::from_str(&t).ok())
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

pub fn read_marker(dir: &Path) -> Option<Marker> {
    std::fs::read_to_string(dir.join(MARKER))
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
}

pub fn write_marker(dir: &Path, m: &Marker) -> Result<(), String> {
    write_atomic(
        &dir.join(MARKER),
        serde_json::to_string_pretty(m)
            .unwrap_or_default()
            .as_bytes(),
    )
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Pending {
    /// "update" or "rollback".
    pub action: String,
    pub version: String,
}

#[derive(Serialize, Deserialize)]
struct Journal {
    from: String,
    to: String,
}

fn write_atomic(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let tmp = path.with_extension(format!("tmp{}", std::process::id()));
    std::fs::write(&tmp, bytes).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, path).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        e.to_string()
    })
}

fn set_exec(path: &Path) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755));
    }
    let _ = path;
}

/// What it takes to fetch a URL (the real one follows GitHub's own redirects by hand; tests answer from memory).
#[allow(async_fn_in_trait)]
pub trait Fetcher {
    async fn get(&self, url: &str, max: u64) -> Result<Vec<u8>, String>;
}

fn asset_url(release: &Value, name: &str, repo: &str) -> Result<String, String> {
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
    let name = manifest_asset(target);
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
    let tag = release["tag_name"].as_str().and_then(parse_version);
    if tag != parse_version(&m.version) {
        return Err("The release's tag and the signed manifest disagree about the version.".into());
    }
    let dir = layout.staging(&m.version);
    let partial = layout
        .work
        .join("staging")
        .join(format!("{}.partial", m.version));
    let _ = std::fs::remove_dir_all(&partial);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&partial).map_err(|e| e.to_string())?;
    let result = async {
        for f in &m.files {
            let bytes = fetcher
                .get(&asset_url(release, &f.asset, repo)?, f.size)
                .await?;
            check_file(f, &bytes)?;
            let path = partial.join(&f.name);
            std::fs::write(&path, &bytes).map_err(|e| e.to_string())?;
            set_exec(&path);
        }
        std::fs::write(partial.join("manifest.json"), &manifest).map_err(|e| e.to_string())?;
        std::fs::write(partial.join("manifest.json.minisig"), &sig).map_err(|e| e.to_string())?;
        std::fs::rename(&partial, &dir).map_err(|e| e.to_string())
    }
    .await;
    if let Err(e) = result {
        let _ = std::fs::remove_dir_all(&partial);
        return Err(e);
    }
    let pending = Pending {
        action: "update".into(),
        version: m.version.clone(),
    };
    write_atomic(
        &layout.pending_path(),
        serde_json::to_string(&pending)
            .unwrap_or_default()
            .as_bytes(),
    )?;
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

/// Marks the previous bundle to be put back when the app exits.
pub fn schedule_rollback(layout: &InstallLayout) -> Result<String, String> {
    let prev =
        read_marker(&layout.previous()).ok_or("There is no previous version to go back to.")?;
    for base in ["ai-engineer", "ai-engineer-desktop"] {
        if !layout
            .previous()
            .join(exe_name(base, &prev.target))
            .is_file()
        {
            return Err("The previous version is incomplete: can't go back to it.".into());
        }
    }
    std::fs::create_dir_all(&layout.work).map_err(|e| e.to_string())?;
    let pending = Pending {
        action: "rollback".into(),
        version: prev.version.clone(),
    };
    write_atomic(
        &layout.pending_path(),
        serde_json::to_string(&pending)
            .unwrap_or_default()
            .as_bytes(),
    )?;
    Ok(prev.version)
}

fn files_of(dir: &Path) -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(dir)
        .map(|rd| {
            rd.flatten()
                .filter(|e| e.path().is_file())
                .filter_map(|e| e.file_name().into_string().ok())
                .filter(|n| n != MARKER && !n.starts_with('.') && !n.contains(".new"))
                .collect()
        })
        .unwrap_or_default();
    v.sort();
    v
}

/// Copies `name` from `from` into `to` through a temporary name and a rename: the old file stays whole until the new one is.
fn put_file(from: &Path, to: &Path, name: &str) -> Result<(), String> {
    let tmp = to.join(format!("{name}.new"));
    std::fs::copy(from.join(name), &tmp).map_err(|e| format!("copying {name}: {e}"))?;
    set_exec(&tmp);
    std::fs::rename(&tmp, to.join(name)).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        format!("replacing {name}: {e}")
    })
}

/// Puts the files of `src` (and its marker last) into the bundle. `stop_after`: a drill's interruption (None in real use).
fn install_from(
    src: &Path,
    names: &[String],
    bundle: &Path,
    marker: &Marker,
    stop_after: Option<usize>,
) -> Result<(), String> {
    for (i, name) in names.iter().enumerate() {
        if stop_after == Some(i) {
            return Err("interrupted".into());
        }
        put_file(src, bundle, name)?;
    }
    write_marker(bundle, marker)
}

/// Brings the bundle back to the previous version if a switch was interrupted (the journal says one was).
pub fn recover(layout: &InstallLayout) -> Result<bool, String> {
    if !layout.journal_path().exists() {
        return Ok(false);
    }
    let prev = layout.previous();
    if let Some(m) = read_marker(&prev) {
        let names = files_of(&prev);
        install_from(&prev, &names, &layout.bundle, &m, None)?;
    }
    let _ = std::fs::remove_file(layout.journal_path());
    let _ = std::fs::remove_file(layout.pending_path());
    Ok(true)
}

/// Does what `pending.json` says. Run by the staged (or previous) binary after the app has exited, never by the app itself.
pub fn apply_pending(
    layout: &InstallLayout,
    public_key: &str,
    target: &str,
    stop_after: Option<usize>,
) -> Result<String, String> {
    recover(layout)?;
    let pending = layout
        .pending()
        .ok_or("Nothing is waiting to be installed.")?;
    let installed = layout
        .installed()
        .ok_or("The installed bundle has no marker.")?;
    let result = match pending.action.as_str() {
        "update" => switch_update(
            layout,
            public_key,
            target,
            &pending.version,
            &installed,
            stop_after,
        ),
        "rollback" => switch_rollback(layout, &installed, stop_after),
        other => Err(format!("Unknown pending action {other}.")),
    };
    // (An interruption or a failed copy leaves the journal: the next look puts the previous version back whole.)
    if result.is_ok() {
        let _ = std::fs::remove_file(layout.pending_path());
        let _ = std::fs::remove_file(layout.journal_path());
    }
    result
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
    // Everything is checked again from the disk: the signature, the rules, every file's checksum.
    let manifest = std::fs::read(dir.join("manifest.json"))
        .map_err(|_| "The staged update is missing.".to_string())?;
    let sig = std::fs::read_to_string(dir.join("manifest.json.minisig"))
        .map_err(|_| "The staged update has no signature.".to_string())?;
    let m = verify_manifest(key, &manifest, &sig)?;
    check_manifest(&m, &installed.version, target)?;
    if m.version != version {
        return Err("The staged update isn't the version that was announced.".into());
    }
    let mut names = vec![];
    for f in &m.files {
        let bytes = std::fs::read(dir.join(&f.name))
            .map_err(|_| format!("The staged {} is missing.", f.name))?;
        check_file(f, &bytes)?;
        names.push(f.name.clone());
    }
    // Keep the bundle as it is now (a full copy, then renamed into place).
    let partial = layout.work.join("previous.partial");
    let _ = std::fs::remove_dir_all(&partial);
    std::fs::create_dir_all(&partial).map_err(|e| e.to_string())?;
    for n in files_of(&layout.bundle) {
        std::fs::copy(layout.bundle.join(&n), partial.join(&n))
            .map_err(|e| format!("keeping {n}: {e}"))?;
        set_exec(&partial.join(&n));
    }
    write_marker(&partial, installed)?;
    let _ = std::fs::remove_dir_all(layout.previous());
    std::fs::rename(&partial, layout.previous()).map_err(|e| e.to_string())?;
    let journal = Journal {
        from: installed.version.clone(),
        to: version.into(),
    };
    write_atomic(
        &layout.journal_path(),
        serde_json::to_string(&journal)
            .unwrap_or_default()
            .as_bytes(),
    )?;
    install_from(
        &dir,
        &names,
        &layout.bundle,
        &Marker {
            version: m.version.clone(),
            target: m.target.clone(),
        },
        stop_after,
    )?;
    let _ = std::fs::remove_dir_all(&dir);
    Ok(format!(
        "Updated from {} to {}.",
        installed.version, m.version
    ))
}

fn switch_rollback(
    layout: &InstallLayout,
    installed: &Marker,
    stop_after: Option<usize>,
) -> Result<String, String> {
    let prev_dir = layout.previous();
    let prev = read_marker(&prev_dir).ok_or("There is no previous version to go back to.")?;
    let names = files_of(&prev_dir);
    let journal = Journal {
        from: installed.version.clone(),
        to: prev.version.clone(),
    };
    write_atomic(
        &layout.journal_path(),
        serde_json::to_string(&journal)
            .unwrap_or_default()
            .as_bytes(),
    )?;
    // (A rollback that is interrupted is finished by `recover`, which copies the same previous files again.)
    install_from(&prev_dir, &names, &layout.bundle, &prev, stop_after)?;
    Ok(format!(
        "Went back from {} to {}.",
        installed.version, prev.version
    ))
}

/// The updater mode: waits for the app (`parent_pid`) to be gone, then applies what is pending.
pub fn run_switch(bundle: PathBuf, work: PathBuf, parent_pid: u32) -> Result<String, String> {
    wait_for_exit(parent_pid);
    let layout = InstallLayout::new(bundle, work);
    let out = apply_pending(&layout, UPDATE_PUBLIC_KEY, current_target(), None);
    let line = match &out {
        Ok(t) => t.clone(),
        Err(e) => format!("The update did not install: {e}"),
    };
    let _ = std::fs::write(layout.work.join("last-result.txt"), &line);
    out
}

#[cfg(unix)]
fn wait_for_exit(pid: u32) {
    for _ in 0..600 {
        // SAFETY: signal 0 only asks whether the process exists.
        let alive = unsafe { libc::kill(pid as i32, 0) } == 0;
        if !alive {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
}

#[cfg(windows)]
fn wait_for_exit(pid: u32) {
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Threading::{
        OpenProcess, PROCESS_SYNCHRONIZE, WaitForSingleObject,
    };
    // SAFETY: the handle is opened for waiting only, and closed.
    unsafe {
        if let Ok(h) = OpenProcess(PROCESS_SYNCHRONIZE, false, pid) {
            WaitForSingleObject(h, 60_000);
            let _ = CloseHandle(h);
        }
    }
}

/// Starts the updater mode from `exe` (the staged or previous binary, not one in the bundle) and lets it go on by itself.
pub fn spawn_switch(layout: &InstallLayout, exe: &Path) -> Result<(), String> {
    let mut cmd = std::process::Command::new(exe);
    cmd.arg("update-switch")
        .arg(std::process::id().to_string())
        .arg(&layout.bundle)
        .arg(&layout.work)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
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

/// If an update (or a rollback) is waiting, starts the updater mode for when this process ends. Returns whether it did.
pub fn spawn_pending_switch(options: &ConfigOptions) -> bool {
    let Ok(layout) = InstallLayout::detect(options) else {
        return false;
    };
    let Some(p) = layout.pending() else {
        return false;
    };
    let target = layout.installed().map(|m| m.target).unwrap_or_default();
    let exe = match p.action.as_str() {
        "update" => layout
            .staging(&p.version)
            .join(exe_name("ai-engineer", &target)),
        _ => layout.previous().join(exe_name("ai-engineer", &target)),
    };
    exe.is_file() && spawn_switch(&layout, &exe).is_ok()
}

/// The real fetcher: HTTPS only, the hosts GitHub serves release files from, redirects followed by hand (at most 4), size capped.
pub struct HttpFetcher;

fn allowed_download_host(host: &str) -> bool {
    host == "github.com" || host.ends_with(".githubusercontent.com")
}

impl Fetcher for HttpFetcher {
    async fn get(&self, url: &str, max: u64) -> Result<Vec<u8>, String> {
        use futures_util::StreamExt;
        let mut url = url.to_string();
        for _ in 0..5 {
            let parsed =
                url::Url::parse(&url).map_err(|_| "A download address isn't valid.".to_string())?;
            if parsed.scheme() != "https" || !parsed.host_str().is_some_and(allowed_download_host) {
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
#[path = "updater_tests.rs"]
mod tests;

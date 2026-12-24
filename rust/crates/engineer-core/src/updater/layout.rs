//! Where a self-managed install keeps its bundle, its backup and its work.
use super::*;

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
pub(super) struct Journal {
    pub(super) id: String,
    pub(super) action: Action,
    pub(super) bundle: String,
    pub(super) target: String,
    pub(super) from: String,
    pub(super) to: String,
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
    pub(super) fn backup_is_ours(&self) -> Result<(), String> {
        let said = read_small(&self.previous().join("identity"), 64)
            .map_err(|_| "The backup has no identity: not using it.".to_string())?;
        if String::from_utf8_lossy(&said).trim() != self.id {
            return Err("The backup belongs to another install: not using it.".into());
        }
        Ok(())
    }

    pub(super) fn bundle_str(&self) -> String {
        self.bundle.to_string_lossy().into_owned()
    }
    pub(super) fn pending_path(&self) -> PathBuf {
        self.work.join("pending.json")
    }
    pub(super) fn journal_path(&self) -> PathBuf {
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

pub(super) fn is_system_path(p: &Path) -> bool {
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

pub(super) fn write_json<T: Serialize>(path: &Path, v: &T) -> Result<(), String> {
    fsx::write_atomic(
        path,
        serde_json::to_string(v).unwrap_or_default().as_bytes(),
        Mode::Private,
    )
}

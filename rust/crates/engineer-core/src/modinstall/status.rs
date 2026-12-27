//! What the mods folder holds of this mod, and the words the window and the console say about it.
use super::aside::mend;
use super::{Installed, MOD_NAME, MOD_ZIP, factorio_running, ours, zip_name};
use serde_json::Value;
use std::path::{Path, PathBuf};

pub(super) fn version_key(v: &str) -> Vec<u64> {
    v.split('.').map(|p| p.parse().unwrap_or(0)).collect()
}

/// The version of our entry `name` at `path`: in its name, or in a plain folder's info.json ("unknown" when unreadable).
pub(super) fn version_of(name: &str, path: &Path) -> String {
    if name == MOD_NAME {
        let info = std::fs::read_to_string(path.join("info.json"))
            .ok()
            .and_then(|t| serde_json::from_str::<Value>(&t).ok());
        return info
            .and_then(|i| i["version"].as_str().map(String::from))
            .unwrap_or_else(|| "unknown".into());
    }
    let rest = name.strip_prefix(&format!("{MOD_NAME}_")).unwrap_or(name);
    rest.strip_suffix(".zip").unwrap_or(rest).to_string()
}

/// What the mods folder holds of this mod.
#[derive(Clone, Debug, PartialEq)]
pub struct Status {
    pub dir: PathBuf,
    pub dir_exists: bool,
    /// Versions found (folder or zip), newest first.
    pub installed: Vec<String>,
    /// mod-list.json says the mod is enabled (None: no entry or no list).
    pub enabled: Option<bool>,
    /// The version the app ships.
    pub app: String,
    /// The installed zip of the app's version has other bytes than the app's (another build of it).
    pub other_build: bool,
    /// Another version than the app's that mod-list.json pins the mod to.
    pub pinned: Option<String>,
    /// A Factorio game is running here.
    pub running: bool,
    /// Files an older app's failed installation left, which this one couldn't remove: the game doesn't start with them.
    pub leftover: Vec<String>,
}

impl Status {
    /// The newest installed version.
    pub fn installed_version(&self) -> Option<&str> {
        self.installed.first().map(String::as_str)
    }
    /// What is installed isn't what this app ships: another version, more than one copy, or another build of this version.
    pub fn mismatch(&self) -> bool {
        self.installed_version().is_some_and(|v| v != self.app)
            || self.installed.len() > 1
            || self.other_build
            || (self.pinned.is_some() && !self.installed.is_empty())
    }

    /// Why it has to be installed again, when it has to.
    pub fn warning(&self) -> Option<String> {
        if !self.mismatch() {
            return None;
        }
        let v = self.installed_version().unwrap_or("unknown");
        Some(
            if version_key(v) > version_key(&self.app) && v != "unknown" {
                format!(
                    "Mod {v} is installed, a higher number than this app's {} (a test build, or a newer release): Factorio would load it instead. Installing replaces it with {}.",
                    self.app, self.app
                )
            } else if v != self.app {
                format!(
                    "The installed mod is {v} and this app is {}: protocol mismatch likely.",
                    self.app
                )
            } else if self.installed.len() > 1 {
                "More than one copy of the mod is installed: update it.".into()
            } else if let Some(p) = &self.pinned {
                format!("mod-list.json pins the mod to version {p}: install again to load {v}.")
            } else {
                format!("The installed mod is {v}, but another build than this app's: update it.")
            },
        )
    }

    /// What keeps the game from starting, when something of ours does.
    pub fn blocker(&self) -> Option<String> {
        (!self.leftover.is_empty()).then(|| {
            format!(
                "Factorio won't start while {} is in the mods folder: delete it with Factorio closed.",
                self.leftover.join(" and ")
            )
        })
    }

    /// What an open Factorio means for installing, to be read before doing it.
    pub fn running_note(&self) -> Option<&'static str> {
        self.running.then_some(if cfg!(windows) {
            "Factorio is open: close it before installing."
        } else {
            "Factorio is open: restart it after installing."
        })
    }
}

/// Whether the file at `path` holds the app's zip, byte for byte (None: not a file that can be read). Read once for each size
/// and time it has.
fn same_as_shipped(path: &Path) -> Option<bool> {
    type Seen = (PathBuf, std::time::SystemTime, bool);
    static SEEN: std::sync::Mutex<Option<Seen>> = std::sync::Mutex::new(None);
    let meta = std::fs::metadata(path).ok().filter(|m| m.is_file())?;
    if meta.len() != MOD_ZIP.len() as u64 {
        return Some(false);
    }
    let at = meta.modified().ok()?;
    let mut seen = SEEN.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((p, t, same)) = seen.as_ref()
        && p == path
        && *t == at
    {
        return Some(*same);
    }
    let same = std::fs::read(path).ok()? == MOD_ZIP;
    *seen = Some((path.to_path_buf(), at, same));
    Some(same)
}

/// Looks at the mods folder, and removes on the way what an older app left there that stops the game from starting.
pub fn status(dir: &Path) -> Status {
    let leftover = mend(dir);
    let mut installed = Vec::new();
    for (name, path) in ours(dir).unwrap_or_default() {
        installed.push(version_of(&name, &path));
    }
    installed.sort_by_key(|v| std::cmp::Reverse(version_key(v)));
    let entry = std::fs::read_to_string(dir.join("mod-list.json"))
        .ok()
        .and_then(|t| serde_json::from_str::<Value>(&t).ok())
        .and_then(|l| {
            l["mods"]
                .as_array()?
                .iter()
                .find(|m| m["name"] == MOD_NAME)
                .cloned()
        });
    let enabled = entry
        .as_ref()
        .map(|m| m["enabled"].as_bool().unwrap_or(false));
    let pinned = entry
        .and_then(|m| m["version"].as_str().map(String::from))
        .filter(|v| v != crate::VERSION);
    let other_build = installed.first().is_some_and(|v| v == crate::VERSION)
        && same_as_shipped(&dir.join(zip_name())) == Some(false);
    Status {
        other_build,
        pinned,
        running: factorio_running(),
        leftover,
        dir: dir.to_path_buf(),
        dir_exists: dir.is_dir(),
        installed,
        enabled,
        app: crate::VERSION.to_string(),
    }
}

/// The console's `mod status` text.
pub fn status_text(s: &Status) -> String {
    let installed = if s.installed.is_empty() {
        "not installed".to_string()
    } else {
        s.installed.join(", ")
    };
    let mut text = format!(
        "Mods folder: {}{}\nInstalled mod: {installed}\nThis app ships: {}",
        s.dir.display(),
        if s.dir_exists { "" } else { " (missing)" },
        s.app
    );
    if let Some(b) = s.blocker() {
        text.push_str(&format!("\nWarning: {b}"));
    }
    if let Some(w) = s.warning() {
        text.push_str(&format!("\nWarning: {w} Run `ai-engineer mod install`."));
        if let Some(n) = s.running_note() {
            text.push_str(&format!("\n{n}"));
        }
    }
    text
}

/// What the window says of an installation.
pub fn installed_words(i: &Installed, running: bool) -> String {
    let at = i.target.display();
    if i.already {
        return format!("Mod {} is already installed ({at}).", crate::VERSION);
    }
    let warn = if running {
        " Factorio is running: it keeps the old mod until restarted."
    } else {
        ""
    };
    let replaced = replaced_words(i).map_or(String::new(), |w| format!(" {w}"));
    format!(
        "Mod {} installed ({at}). Restart Factorio to load it.{warn}{replaced}",
        crate::VERSION
    )
}

/// "0.3.0 (...) is replaced by 0.2.80.", when a higher number than the app's was removed.
fn replaced_words(i: &Installed) -> Option<String> {
    (!i.replaced_newer.is_empty()).then(|| {
        format!(
            "{} (a higher number than this app's: a test build, or a newer release) is replaced by {}.",
            i.replaced_newer.join(", "),
            crate::VERSION
        )
    })
}

/// The console's `mod install` text.
pub fn install_text(i: &Installed) -> String {
    let mut lines: Vec<String> = i
        .removed
        .iter()
        .map(|p| format!("Removed {}", p.display()))
        .collect();
    lines.extend(replaced_words(i));
    if !i.already && factorio_running() {
        lines.push(
            "Warning: Factorio is running; it keeps the old mod until it is restarted.".into(),
        );
    }
    if i.disabled_original {
        lines.push(
            "The original AI Engineer was disabled: the two can't run together. Its files were left alone.".into(),
        );
    }
    lines.push(if i.already {
        format!("{} is already installed.", i.target.display())
    } else {
        format!(
            "Installed {}. Restart Factorio to load it.",
            i.target.display()
        )
    });
    lines.push(format!("Zip: {}", i.target.display()));
    lines.push("Send this same zip to anyone joining your game.".into());
    lines.join("\n")
}

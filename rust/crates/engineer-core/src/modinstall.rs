//! Installing the Factorio mod this app version ships with (port of scripts/install-mod.ts + package-mod.ts). The zip is built
//! by build.rs and embedded; installing removes older copies of the mod only, writes the zip atomically and enables it in
//! mod-list.json. Other mods are never touched.
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

/// The mod zip for this app's version: top folder `ai-engineer_<version>/`, same contents as scripts/package-mod.ts.
pub const MOD_ZIP: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/ai-engineer.zip"));

/// The zip's file name, `ai-engineer_<version>.zip`.
pub fn zip_name() -> String {
    format!("ai-engineer_{}.zip", crate::VERSION)
}

/// The mods folder to use (`FACTORIO_MODS` wins). It may not exist: callers refuse then.
pub fn mods_dir() -> PathBuf {
    if let Some(p) = std::env::var_os("FACTORIO_MODS").filter(|p| !p.is_empty()) {
        return PathBuf::from(p);
    }
    let home = crate::config::home_dir();
    #[cfg(windows)]
    {
        let base = std::env::var_os("APPDATA")
            .map(PathBuf::from)
            .unwrap_or_else(|| home.join("AppData").join("Roaming"));
        base.join("Factorio").join("mods")
    }
    #[cfg(target_os = "macos")]
    {
        home.join("Library")
            .join("Application Support")
            .join("factorio")
            .join("mods")
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        let normal = home.join(".factorio").join("mods");
        let flatpak = home
            .join(".var/app/com.valvesoftware.Steam/.factorio")
            .join("mods");
        if !normal.exists() && flatpak.exists() {
            flatpak
        } else {
            normal
        }
    }
}

/// Whether this entry of the mods folder is a copy of this mod (folder or zip, any version).
fn is_ours(name: &str) -> bool {
    if name == "ai-engineer" {
        return true;
    }
    let Some(rest) = name.strip_prefix("ai-engineer_") else {
        return false;
    };
    let version = rest.strip_suffix(".zip").unwrap_or(rest);
    !version.is_empty() && version.bytes().all(|b| b.is_ascii_digit() || b == b'.')
}

fn version_key(v: &str) -> Vec<u64> {
    v.split('.').map(|p| p.parse().unwrap_or(0)).collect()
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
}

impl Status {
    /// The newest installed version.
    pub fn installed_version(&self) -> Option<&str> {
        self.installed.first().map(String::as_str)
    }
    /// An installed copy is not this app's version (a protocol mismatch is likely).
    pub fn mismatch(&self) -> bool {
        self.installed_version().is_some_and(|v| v != self.app) || self.installed.len() > 1
    }
}

pub fn status(dir: &Path) -> Status {
    let mut installed = Vec::new();
    if let Ok(read) = std::fs::read_dir(dir) {
        for entry in read.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if !is_ours(&name) {
                continue;
            }
            if name == "ai-engineer" {
                let info = std::fs::read_to_string(entry.path().join("info.json"))
                    .ok()
                    .and_then(|t| serde_json::from_str::<Value>(&t).ok());
                installed.push(
                    info.and_then(|i| i["version"].as_str().map(String::from))
                        .unwrap_or_else(|| "unknown".into()),
                );
            } else {
                let rest = name.strip_prefix("ai-engineer_").unwrap_or(&name);
                installed.push(rest.strip_suffix(".zip").unwrap_or(rest).to_string());
            }
        }
    }
    installed.sort_by_key(|v| std::cmp::Reverse(version_key(v)));
    let enabled = std::fs::read_to_string(dir.join("mod-list.json"))
        .ok()
        .and_then(|t| serde_json::from_str::<Value>(&t).ok())
        .and_then(|l| {
            l["mods"]
                .as_array()?
                .iter()
                .find(|m| m["name"] == "ai-engineer")
                .map(|m| m["enabled"].as_bool().unwrap_or(false))
        });
    Status {
        dir: dir.to_path_buf(),
        dir_exists: dir.is_dir(),
        installed,
        enabled,
        app: crate::VERSION.to_string(),
    }
}

/// What an installation did.
#[derive(Clone, Debug, PartialEq)]
pub struct Installed {
    pub target: PathBuf,
    pub removed: Vec<PathBuf>,
}

/// Writes `bytes` to `path` through a temporary file in the same folder, so a reader sees the old or the new file, never half.
fn write_atomic(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let tmp = tmp_path(path);
    std::fs::write(&tmp, bytes).map_err(|e| format!("{}: {e}", tmp.display()))?;
    std::fs::rename(&tmp, path).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        format!("{}: {e}", path.display())
    })
}

fn tmp_path(path: &Path) -> PathBuf {
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(".aie-tmp");
    path.with_file_name(name)
}

/// Installs this version's zip into `dir`, which must exist. Older `ai-engineer` folders and `ai-engineer_<x.y.z>(.zip)`
/// entries are removed (multiplayer needs identical contents), and the mod is enabled in mod-list.json (created if missing).
/// A damaged mod-list.json or an unwritable folder fails before anything is removed.
pub fn install(dir: &Path) -> Result<Installed, String> {
    if !dir.is_dir() {
        return Err(format!(
            "No Factorio mods folder at {} (set FACTORIO_MODS)",
            dir.display()
        ));
    }
    let list_path = dir.join("mod-list.json");
    let mut list: Value = match std::fs::read_to_string(&list_path) {
        Ok(t) => serde_json::from_str(&t)
            .ok()
            .filter(|l: &Value| l["mods"].is_array())
            .ok_or_else(|| {
                format!(
                    "{} isn't a valid mod list; fix or remove it first",
                    list_path.display()
                )
            })?,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            json!({"mods": [{"name": "base", "enabled": true}]})
        }
        Err(e) => return Err(format!("{}: {e}", list_path.display())),
    };
    let target = dir.join(zip_name());
    // The new zip is written beside its place first: if that fails nothing has been removed.
    let tmp = tmp_path(&target);
    std::fs::write(&tmp, MOD_ZIP).map_err(|e| format!("{}: {e}", tmp.display()))?;
    let mut removed = Vec::new();
    let result = (|| -> Result<(), String> {
        let mut names: Vec<String> = std::fs::read_dir(dir)
            .map_err(|e| format!("{}: {e}", dir.display()))?
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .filter(|n| is_ours(n))
            .collect();
        names.sort();
        for name in names {
            let path = dir.join(&name);
            let gone = if path.is_dir() {
                std::fs::remove_dir_all(&path)
            } else {
                std::fs::remove_file(&path)
            };
            gone.map_err(|e| format!("{}: {e}", path.display()))?;
            removed.push(path);
        }
        std::fs::rename(&tmp, &target).map_err(|e| format!("{}: {e}", target.display()))?;
        let mods = list["mods"].as_array_mut().expect("checked above");
        match mods.iter_mut().find(|m| m["name"] == "ai-engineer") {
            Some(m) => m["enabled"] = json!(true),
            None => mods.push(json!({"name": "ai-engineer", "enabled": true})),
        }
        let text = serde_json::to_string_pretty(&list).map_err(|e| e.to_string())?;
        write_atomic(&list_path, text.as_bytes())
    })();
    if let Err(e) = result {
        let _ = std::fs::remove_file(&tmp);
        return Err(e);
    }
    Ok(Installed { target, removed })
}

/// Writes the zip to `path` (a folder: the zip's own name inside it), atomically; returns where it went.
pub fn write_zip(path: &Path) -> Result<PathBuf, String> {
    let target = if path.is_dir() {
        path.join(zip_name())
    } else {
        path.to_path_buf()
    };
    write_atomic(&target, MOD_ZIP)?;
    Ok(target)
}

/// Where "save the zip for friends" goes when no file dialog is available: the Downloads folder, else home.
pub fn downloads_dir() -> PathBuf {
    let home = crate::config::home_dir();
    let d = home.join("Downloads");
    if d.is_dir() { d } else { home }
}

/// Whether a Factorio game is running here (Linux only; elsewhere unknown, so false).
pub fn factorio_running() -> bool {
    #[cfg(target_os = "linux")]
    {
        std::fs::read_dir("/proc")
            .map(|r| {
                r.flatten().any(|e| {
                    std::fs::read_to_string(e.path().join("comm"))
                        .is_ok_and(|c| c.trim() == "factorio")
                })
            })
            .unwrap_or(false)
    }
    #[cfg(not(target_os = "linux"))]
    {
        false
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
    if s.mismatch() {
        text.push_str(
            "\nWarning: the installed mod differs from this app's (protocol mismatch likely). Run `ai-engineer mod install`.",
        );
    }
    text
}

/// The console's `mod install` text.
pub fn install_text(i: &Installed) -> String {
    let mut lines: Vec<String> = i
        .removed
        .iter()
        .map(|p| format!("Removed {}", p.display()))
        .collect();
    if factorio_running() {
        lines.push(
            "Warning: Factorio is running; it keeps the old mod until it is restarted.".into(),
        );
    }
    lines.push(format!(
        "Installed {}. Restart Factorio to load it.",
        i.target.display()
    ));
    lines.push(format!("Zip: {}", i.target.display()));
    lines.push("Send this same zip to anyone joining your game.".into());
    lines.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("aie-modinstall-{}-{tag}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn install_replaces_old_copies_enables_and_leaves_other_mods() {
        let d = temp("replace");
        std::fs::create_dir_all(d.join("ai-engineer")).unwrap();
        std::fs::write(
            d.join("ai-engineer/info.json"),
            r#"{"name":"ai-engineer","version":"0.0.1"}"#,
        )
        .unwrap();
        std::fs::write(d.join("ai-engineer_0.1.0.zip"), b"old").unwrap();
        std::fs::create_dir_all(d.join("ai-engineer_0.1.1")).unwrap();
        std::fs::write(d.join("ai-engineer-extras_1.0.0.zip"), b"other").unwrap();
        std::fs::write(d.join("ai-engineering_1.0.0.zip"), b"other").unwrap();
        std::fs::write(d.join("mod-settings.dat"), b"settings").unwrap();
        std::fs::write(
            d.join("mod-list.json"),
            r#"{"mods":[{"name":"base","enabled":true},{"name":"ai-engineer","enabled":false},{"name":"other","enabled":true}]}"#,
        )
        .unwrap();
        let done = install(&d).unwrap();
        assert_eq!(done.target, d.join(zip_name()));
        assert_eq!(done.removed.len(), 3);
        assert_eq!(std::fs::read(&done.target).unwrap(), MOD_ZIP);
        assert!(!d.join("ai-engineer").exists());
        assert!(!d.join("ai-engineer_0.1.0.zip").exists());
        assert!(!d.join("ai-engineer_0.1.1").exists());
        for keep in ["ai-engineer-extras_1.0.0.zip", "ai-engineering_1.0.0.zip"] {
            assert_eq!(std::fs::read(d.join(keep)).unwrap(), b"other");
        }
        assert_eq!(
            std::fs::read(d.join("mod-settings.dat")).unwrap(),
            b"settings"
        );
        let list: Value =
            serde_json::from_str(&std::fs::read_to_string(d.join("mod-list.json")).unwrap())
                .unwrap();
        assert_eq!(
            list,
            json!({"mods":[{"name":"base","enabled":true},{"name":"ai-engineer","enabled":true},{"name":"other","enabled":true}]})
        );
        // No temporary file is left behind.
        let names: Vec<String> = std::fs::read_dir(&d)
            .unwrap()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        assert!(!names.iter().any(|n| n.ends_with(".aie-tmp")), "{names:?}");
        // Again: the same result, nothing to remove but itself.
        let again = install(&d).unwrap();
        assert_eq!(again.removed, vec![d.join(zip_name())]);
        assert_eq!(status(&d).installed, vec![crate::VERSION.to_string()]);
        assert!(!status(&d).mismatch());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn install_creates_a_missing_list_and_appends_to_one_without_us() {
        let d = temp("list");
        install(&d).unwrap();
        let list: Value =
            serde_json::from_str(&std::fs::read_to_string(d.join("mod-list.json")).unwrap())
                .unwrap();
        assert_eq!(
            list,
            json!({"mods":[{"name":"base","enabled":true},{"name":"ai-engineer","enabled":true}]})
        );
        std::fs::write(
            d.join("mod-list.json"),
            r#"{"mods":[{"name":"base","enabled":true},{"name":"x","enabled":false}]}"#,
        )
        .unwrap();
        install(&d).unwrap();
        let s = status(&d);
        assert_eq!(s.enabled, Some(true));
        let list: Value =
            serde_json::from_str(&std::fs::read_to_string(d.join("mod-list.json")).unwrap())
                .unwrap();
        assert_eq!(list["mods"][1], json!({"name":"x","enabled":false}));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn install_refuses_a_missing_folder_and_a_damaged_list_before_touching_anything() {
        let d = temp("refuse");
        let missing = d.join("nope");
        assert!(
            install(&missing)
                .unwrap_err()
                .contains("No Factorio mods folder")
        );
        assert!(!missing.exists());
        std::fs::write(d.join("mod-list.json"), "{ not json").unwrap();
        std::fs::write(d.join("ai-engineer_0.1.0.zip"), b"old").unwrap();
        assert!(install(&d).unwrap_err().contains("isn't a valid mod list"));
        assert_eq!(
            std::fs::read(d.join("ai-engineer_0.1.0.zip")).unwrap(),
            b"old"
        );
        assert_eq!(
            std::fs::read_to_string(d.join("mod-list.json")).unwrap(),
            "{ not json"
        );
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn status_reports_versions_and_mismatch() {
        let d = temp("status");
        assert!(status(&d).installed.is_empty());
        assert!(!status(&d).mismatch());
        std::fs::write(d.join("ai-engineer_0.2.9.zip"), b"x").unwrap();
        std::fs::write(d.join("ai-engineer_0.2.10.zip"), b"x").unwrap();
        let s = status(&d);
        assert_eq!(s.installed_version(), Some("0.2.10"));
        assert!(s.mismatch());
        assert!(status_text(&s).contains("protocol mismatch"));
        assert!(!status(&d.join("nope")).dir_exists);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn write_zip_goes_to_a_file_or_into_a_folder() {
        let d = temp("zip");
        let into = write_zip(&d).unwrap();
        assert_eq!(into, d.join(zip_name()));
        let file = d.join("friends.zip");
        assert_eq!(write_zip(&file).unwrap(), file);
        assert_eq!(std::fs::read(&file).unwrap(), MOD_ZIP);
        let _ = std::fs::remove_dir_all(&d);
    }

    /// (name, stored bytes) of every entry, read from the central directory.
    fn entries(zip: &[u8]) -> Vec<(String, Vec<u8>)> {
        let u16at = |o: usize| u16::from_le_bytes([zip[o], zip[o + 1]]) as usize;
        let u32at = |o: usize| u32::from_le_bytes(zip[o..o + 4].try_into().unwrap()) as usize;
        let end = zip.len() - 22;
        assert_eq!(u32at(end), 0x0605_4b50);
        let (count, mut at) = (u16at(end + 10), u32at(end + 16));
        let mut out = Vec::new();
        for _ in 0..count {
            assert_eq!(u32at(at), 0x0201_4b50);
            assert_eq!(u16at(at + 10), 0, "stored");
            let size = u32at(at + 24);
            let (n, x, c) = (u16at(at + 28), u16at(at + 30), u16at(at + 32));
            let local = u32at(at + 42);
            let name = String::from_utf8(zip[at + 46..at + 46 + n].to_vec()).unwrap();
            assert_eq!(u32at(local), 0x0403_4b50);
            let start = local + 30 + u16at(local + 26) + u16at(local + 28);
            out.push((name, zip[start..start + size].to_vec()));
            at += 46 + n + x + c;
        }
        out
    }

    fn tree(dir: &Path, root: &Path, out: &mut Vec<String>) {
        for e in std::fs::read_dir(dir).unwrap().flatten() {
            let p = e.path();
            if p.is_dir() {
                tree(&p, root, out);
            } else {
                out.push(
                    p.strip_prefix(root)
                        .unwrap()
                        .to_string_lossy()
                        .replace('\\', "/"),
                );
            }
        }
    }

    #[test]
    fn the_embedded_zip_is_the_mod_in_package_mod_ts_layout() {
        let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
        let folder = format!("ai-engineer_{}", crate::VERSION);
        let got = entries(MOD_ZIP);
        let names: Vec<&str> = got.iter().map(|(n, _)| n.as_str()).collect();
        let mut sorted = names.clone();
        sorted.sort();
        assert_eq!(names, sorted, "entries sorted");
        let mut want: Vec<String> = Vec::new();
        tree(&repo.join("mod"), &repo.join("mod"), &mut want);
        let mut want: Vec<String> = want.into_iter().map(|f| format!("{folder}/{f}")).collect();
        want.push(format!("{folder}/LICENSE"));
        want.sort();
        assert_eq!(names, want.iter().map(String::as_str).collect::<Vec<_>>());
        for (name, bytes) in &got {
            let rel = name.strip_prefix(&format!("{folder}/")).unwrap();
            let path = if rel == "LICENSE" {
                repo.join("LICENSE")
            } else {
                repo.join("mod").join(rel)
            };
            assert_eq!(bytes, &std::fs::read(path).unwrap(), "{name}");
        }
        let info = got.iter().find(|(n, _)| n.ends_with("/info.json")).unwrap();
        let v: Value = serde_json::from_slice(&info.1).unwrap();
        assert_eq!(v["version"], crate::VERSION);
        assert_eq!(MOD_ZIP, crate::zipwrite::zip_stored(&got), "deterministic");
    }
}

//! The one place that knows where things live: the user's home, the per-user configuration folder, the app's data folder
//! and Factorio's own folders. A folder that can't be worked out is an error, never "." (a service or a stripped
//! environment must not scatter credentials and conversations into whatever the working folder is).
use crate::fsx;
use std::ffi::OsString;
use std::path::{Path, PathBuf};

fn var(get: &dyn Fn(&str) -> Option<OsString>, key: &str) -> Option<PathBuf> {
    get(key)
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
}

fn process_var(key: &str) -> Option<OsString> {
    std::env::var_os(key)
}

/// The home folder from an environment: Windows asks `USERPROFILE` first (`HOME` is set by Git Bash and MSYS to another
/// folder, which would split the data between shells), the others ask `HOME`. Relative or empty values don't count.
pub fn home_in(get: &dyn Fn(&str) -> Option<OsString>, windows: bool) -> Result<PathBuf, String> {
    let order = if windows {
        ["USERPROFILE", "HOME"]
    } else {
        ["HOME", "USERPROFILE"]
    };
    order.iter().find_map(|k| var(get, k)).ok_or_else(|| {
        "The home folder isn't known (HOME / USERPROFILE isn't set to a full path).".to_string()
    })
}

/// The user's home folder.
pub fn home_dir() -> Result<PathBuf, String> {
    home_in(&process_var, cfg!(windows))
}

/// The per-user configuration folder of this platform from an environment: `%APPDATA%` on Windows, `Application Support` on
/// macOS, `XDG_CONFIG_HOME` or `~/.config` elsewhere.
pub fn config_home_in(
    get: &dyn Fn(&str) -> Option<OsString>,
    windows: bool,
    mac: bool,
) -> Result<PathBuf, String> {
    let home = || home_in(get, windows);
    Ok(if windows {
        match var(get, "APPDATA") {
            Some(p) => p,
            None => home()?.join("AppData").join("Roaming"),
        }
    } else if mac {
        home()?.join("Library").join("Application Support")
    } else {
        match var(get, "XDG_CONFIG_HOME") {
            Some(p) => p,
            None => home()?.join(".config"),
        }
    })
}

/// The per-user configuration folder.
pub fn config_home() -> Result<PathBuf, String> {
    config_home_in(&process_var, cfg!(windows), cfg!(target_os = "macos"))
}

/// Factorio's own folder for this user (it holds `config/`, `mods/`, `saves/`). On Linux Steam's Flatpak keeps one
/// of its own: of the two that exist, the one played last.
pub fn factorio_dir_in(
    get: &dyn Fn(&str) -> Option<OsString>,
    windows: bool,
    mac: bool,
) -> Result<PathBuf, String> {
    Ok(if windows {
        config_home_in(get, windows, mac)?.join("Factorio")
    } else if mac {
        config_home_in(get, windows, mac)?.join("factorio")
    } else {
        let home = home_in(get, windows)?;
        let normal = home.join(".factorio");
        let flatpak = home.join(".var/app/com.valvesoftware.Steam/.factorio");
        // (The ordinary one last: it wins a tie, and it is the answer when neither is there.)
        [flatpak, normal.clone()]
            .into_iter()
            .filter(|d| d.is_dir())
            .max_by_key(|d| last_played(d))
            .unwrap_or(normal)
    })
}

/// When the game last wrote in this folder of its own.
fn last_played(dir: &Path) -> Option<std::time::SystemTime> {
    [
        "factorio-current.log",
        "player-data.json",
        "config/config.ini",
    ]
    .iter()
    .filter_map(|f| dir.join(f).metadata().and_then(|m| m.modified()).ok())
    .max()
}

pub fn factorio_dir() -> Result<PathBuf, String> {
    factorio_dir_in(&process_var, cfg!(windows), cfg!(target_os = "macos"))
}

/// Checks a folder named by `AI_ENGINEER_HOME`: a full path; when it exists, a real folder (not a link) that belongs to this
/// user. A missing one is made private (0700 / owner-only ACL) when `create` is set.
pub fn checked_home_override(dir: &Path, create: bool) -> Result<(), String> {
    if !dir.is_absolute() {
        return Err(format!(
            "AI_ENGINEER_HOME ({}) must be a full path.",
            dir.display()
        ));
    }
    match std::fs::symlink_metadata(dir) {
        Ok(meta) => {
            if fsx::is_link(&meta) || !meta.is_dir() {
                return Err(format!(
                    "AI_ENGINEER_HOME ({}) isn't a real folder (links are refused).",
                    dir.display()
                ));
            }
            #[cfg(unix)]
            {
                use std::os::unix::fs::MetadataExt;
                // SAFETY: geteuid has no preconditions.
                if meta.uid() != unsafe { libc::geteuid() } {
                    return Err(format!(
                        "AI_ENGINEER_HOME ({}) belongs to another user.",
                        dir.display()
                    ));
                }
            }
            Ok(())
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            if create {
                fsx::create_private_dir(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
            }
            Ok(())
        }
        Err(e) => Err(format!("{}: {e}", dir.display())),
    }
}

/// The app's data folder (settings, conversations, logs) from an environment. `AI_ENGINEER_HOME` replaces it.
pub fn app_dir_in(
    get: &dyn Fn(&str) -> Option<OsString>,
    windows: bool,
    mac: bool,
) -> Result<PathBuf, String> {
    if let Some(home) = get("AI_ENGINEER_HOME").filter(|v| !v.is_empty()) {
        return Ok(PathBuf::from(home));
    }
    Ok(config_home_in(get, windows, mac)?.join("ai-engineer"))
}

/// The app's data folder, made private when `create` is set. `AI_ENGINEER_HOME` is checked before it is used.
pub fn data_dir(create: bool) -> Result<PathBuf, String> {
    let overridden = std::env::var_os("AI_ENGINEER_HOME").is_some_and(|v| !v.is_empty());
    let dir = app_dir_in(&process_var, cfg!(windows), cfg!(target_os = "macos"))?;
    if overridden {
        checked_home_override(&dir, create)?;
    } else if create {
        if let Some(parent) = dir.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        fsx::create_private_dir(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    }
    Ok(dir)
}

/// The file key of an engineer's conversation, under (save session, owner, engineer id).
pub fn engineer_key(session: &str, owner: i64, id: i64) -> String {
    let session = file_safe(session);
    format!("{session}-o{owner}-e{id}")
}

/// An XDG base folder: the variable's value when it is an absolute path, else `default` under the home folder.
pub fn xdg_home(home: &Path, xdg: Option<&str>, default: &str) -> PathBuf {
    match xdg {
        Some(x) if Path::new(x).is_absolute() => PathBuf::from(x),
        _ => default
            .split('/')
            .fold(home.to_path_buf(), |p, part| p.join(part)),
    }
}

/// `name` with only what is safe in a file name: letters, digits, `_` and `-`.
pub fn file_safe(name: &str) -> String {
    name.chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    /// A full path on every platform: Windows needs a drive for "/x" to count as absolute.
    fn abs(p: &str) -> String {
        if cfg!(windows) {
            format!("C:{p}")
        } else {
            p.to_string()
        }
    }

    fn env(pairs: &[(&str, &str)]) -> impl Fn(&str) -> Option<OsString> {
        let m: HashMap<String, String> = pairs
            .iter()
            .map(|(k, v)| {
                (
                    k.to_string(),
                    if v.starts_with('/') {
                        abs(v)
                    } else {
                        v.to_string()
                    },
                )
            })
            .collect();
        move |k| m.get(k).map(OsString::from)
    }

    #[test]
    fn windows_asks_userprofile_before_home() {
        let e = env(&[("HOME", "/c/msys/home"), ("USERPROFILE", "/users/me")]);
        assert_eq!(home_in(&e, true).unwrap(), PathBuf::from(abs("/users/me")));
        assert_eq!(
            home_in(&e, false).unwrap(),
            PathBuf::from(abs("/c/msys/home"))
        );
    }

    #[test]
    fn no_home_is_an_error_not_the_working_folder() {
        assert!(home_in(&env(&[]), false).is_err());
        assert!(home_in(&env(&[("HOME", ""), ("USERPROFILE", "relative")]), false).is_err());
        assert!(app_dir_in(&env(&[]), false, false).is_err());
    }

    #[test]
    fn config_folders_follow_the_platform() {
        let e = env(&[
            ("HOME", "/h"),
            ("APPDATA", "/ad"),
            ("XDG_CONFIG_HOME", "/x"),
        ]);
        assert_eq!(
            app_dir_in(&e, true, false).unwrap(),
            PathBuf::from(abs("/ad/ai-engineer"))
        );
        assert_eq!(
            app_dir_in(&e, false, false).unwrap(),
            PathBuf::from(abs("/x/ai-engineer"))
        );
        assert_eq!(
            app_dir_in(&e, false, true).unwrap(),
            PathBuf::from(abs("/h/Library/Application Support/ai-engineer"))
        );
        assert_eq!(
            factorio_dir_in(&e, false, false).unwrap(),
            PathBuf::from(abs("/h/.factorio"))
        );
        assert_eq!(
            factorio_dir_in(&e, true, false).unwrap(),
            PathBuf::from(abs("/ad/Factorio"))
        );
        let bare = env(&[("HOME", "/h")]);
        assert_eq!(
            app_dir_in(&bare, false, false).unwrap(),
            PathBuf::from(abs("/h/.config/ai-engineer"))
        );
        assert_eq!(
            app_dir_in(&env(&[("USERPROFILE", "/u")]), true, false).unwrap(),
            PathBuf::from(abs("/u/AppData/Roaming/ai-engineer"))
        );
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn the_factorio_folder_is_steam_flatpaks_when_that_is_the_one_there_or_played_last() {
        let home = std::env::temp_dir().join(format!("aie-fdirs-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        let normal = home.join(".factorio");
        let flatpak = home.join(".var/app/com.valvesoftware.Steam/.factorio");
        let text = home.to_str().unwrap().to_string();
        let get = move |k: &str| (k == "HOME").then(|| OsString::from(&text));
        let chosen = || factorio_dir_in(&get, false, false).unwrap();
        // The game writes its log at each start.
        let played = |dir: &Path, secs: u64| {
            std::fs::create_dir_all(dir).unwrap();
            let log = std::fs::File::create(dir.join("factorio-current.log")).unwrap();
            log.set_modified(std::time::UNIX_EPOCH + std::time::Duration::from_secs(secs))
                .unwrap();
        };

        assert_eq!(chosen(), normal, "none yet: the ordinary one");
        played(&flatpak, 1_000);
        assert_eq!(chosen(), flatpak, "only Steam's Flatpak");
        played(&normal, 2_000);
        assert_eq!(chosen(), normal, "both: the one played last");
        played(&flatpak, 3_000);
        assert_eq!(chosen(), flatpak, "both: the one played last");
        std::fs::remove_dir_all(&home).unwrap();
    }

    #[test]
    fn the_override_must_be_a_full_path_to_a_real_folder_of_ours() {
        assert!(checked_home_override(Path::new("relative"), false).is_err());
        let base =
            std::env::temp_dir().join(format!("aie-paths-{}", uuid::Uuid::new_v4().simple()));
        let dir = base.join("made");
        std::fs::create_dir_all(&base).unwrap();
        checked_home_override(&dir, false).unwrap();
        assert!(!dir.exists(), "no create: nothing made");
        checked_home_override(&dir, true).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(
                std::fs::metadata(&dir).unwrap().permissions().mode() & 0o777,
                0o700
            );
            let link = base.join("link");
            std::os::unix::fs::symlink(&dir, &link).unwrap();
            assert!(checked_home_override(&link, false).is_err());
        }
        let file = base.join("file");
        std::fs::write(&file, "x").unwrap();
        assert!(checked_home_override(&file, false).is_err());
        let _ = std::fs::remove_dir_all(&base);
    }
}

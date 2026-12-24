//! Linux desktop integration: the user-level launcher (`~/.local/share/applications/ai-engineer.desktop`) and the icons
//! (`~/.local/share/icons/hicolor/<size>/apps/ai-engineer.png` + a scalable SVG). KDE and GNOME on Wayland ignore a
//! window's own icon and look the icon up from the window's app id (`ai-engineer`) through that launcher, so without
//! these files the taskbar shows a generic icon. Nothing here is needed on Windows (the exe carries its icon).
//! `$APPIMAGE` (set by an AppImage's runtime) wins over the running binary's path, which is inside a temporary mount.
use crate::config::ConfigOptions;
use crate::fsx::{self, Mode};
use std::path::{Path, PathBuf};

pub const APP_ID: &str = "ai-engineer";
const SVG: &str = include_str!("../../ai-engineer-desktop/assets/icon.svg");
const PNGS: [(u32, &[u8]); 7] = [
    (
        16,
        include_bytes!("../../ai-engineer-desktop/assets/png/icon-16.png"),
    ),
    (
        24,
        include_bytes!("../../ai-engineer-desktop/assets/png/icon-24.png"),
    ),
    (
        32,
        include_bytes!("../../ai-engineer-desktop/assets/png/icon-32.png"),
    ),
    (
        48,
        include_bytes!("../../ai-engineer-desktop/assets/png/icon-48.png"),
    ),
    (
        64,
        include_bytes!("../../ai-engineer-desktop/assets/png/icon-64.png"),
    ),
    (
        128,
        include_bytes!("../../ai-engineer-desktop/assets/png/icon-128.png"),
    ),
    (
        256,
        include_bytes!("../../ai-engineer-desktop/assets/png/icon-256.png"),
    ),
];

/// `XDG_DATA_HOME` when it is absolute, else `~/.local/share`.
pub fn xdg_data_home(home: &Path, xdg: Option<&str>) -> PathBuf {
    crate::paths::xdg_home(home, xdg, ".local/share")
}

/// The launcher's text for the desktop program at `exe`.
pub fn desktop_file(exe: &Path) -> String {
    format!(
        "[Desktop Entry]\nType=Application\nName=AI Engineer\nComment=Your Factorio AI engineer\nExec={}\nIcon={APP_ID}\nStartupWMClass={APP_ID}\nCategories=Game;Utility;\nTerminal=false\n",
        crate::settings::exec_quote(exe)
    )
}

pub fn desktop_path(data_home: &Path) -> PathBuf {
    data_home
        .join("applications")
        .join(format!("{APP_ID}.desktop"))
}

fn icon_paths(data_home: &Path) -> Vec<PathBuf> {
    let base = data_home.join("icons").join("hicolor");
    let mut v: Vec<PathBuf> = PNGS
        .iter()
        .map(|(s, _)| {
            base.join(format!("{s}x{s}"))
                .join("apps")
                .join(format!("{APP_ID}.png"))
        })
        .collect();
    v.push(
        base.join("scalable")
            .join("apps")
            .join(format!("{APP_ID}.svg")),
    );
    v
}

fn put(path: &Path, bytes: &[u8]) -> Result<bool, String> {
    if std::fs::read(path).is_ok_and(|old| old == bytes) {
        return Ok(false);
    }
    std::fs::create_dir_all(path.parent().unwrap()).map_err(|e| e.to_string())?;
    fsx::write_atomic(path, bytes, Mode::Public).map_err(|e| format!("Couldn't write {e}"))?;
    Ok(true)
}

/// Writes the launcher and the icons under `data_home`; refreshes only what differs (so a moved binary gets its new
/// `Exec`). Ok(true) when something changed.
pub fn install(data_home: &Path, exe: &Path) -> Result<bool, String> {
    if !exe.is_absolute() {
        return Err("The app's own path isn't known; can't add it to the launcher.".into());
    }
    let mut changed = put(&desktop_path(data_home), desktop_file(exe).as_bytes())?;
    for ((_, png), path) in PNGS.iter().zip(icon_paths(data_home)) {
        changed |= put(&path, png)?;
    }
    changed |= put(icon_paths(data_home).last().unwrap(), SVG.as_bytes())?;
    Ok(changed)
}

/// Removes what `install` wrote. Ok(true) when something was there.
pub fn remove(data_home: &Path) -> Result<bool, String> {
    let mut any = false;
    for p in std::iter::once(desktop_path(data_home)).chain(icon_paths(data_home)) {
        match std::fs::remove_file(&p) {
            Ok(()) => any = true,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(format!("Couldn't remove {}: {e}", p.display())),
        }
    }
    Ok(any)
}

/// The launcher is there and points at `exe`, and every icon is this version's (a new icon overwrites the old files).
pub fn is_current(data_home: &Path, exe: &Path) -> bool {
    let same = |p: &Path, bytes: &[u8]| std::fs::read(p).is_ok_and(|b| b == bytes);
    let paths = icon_paths(data_home);
    std::fs::read_to_string(desktop_path(data_home)).is_ok_and(|t| t == desktop_file(exe))
        && PNGS.iter().zip(&paths).all(|((_, png), p)| same(p, png))
        && same(paths.last().unwrap(), SVG.as_bytes())
}

/// Starts a desktop tool with no output of its own and doesn't wait for it: the app's window doesn't either.
fn run_quietly(prog: &str, args: &[&std::ffi::OsStr]) {
    use std::process::{Command, Stdio};
    let child = Command::new(prog)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();
    if let Ok(mut child) = child {
        std::thread::spawn(move || child.wait());
    }
}

/// Asks the desktop to notice the new files. Best effort: a missing tool or a failing one is not an error.
pub fn refresh_caches(data_home: &Path) {
    let run = run_quietly;
    run(
        "update-desktop-database",
        &[data_home.join("applications").as_os_str()],
    );
    let theme = data_home.join("icons").join("hicolor");
    run(
        "gtk-update-icon-cache",
        &[
            "-q".as_ref(),
            "-t".as_ref(),
            "-f".as_ref(),
            theme.as_os_str(),
        ],
    );
    for prog in ["kbuildsycoca6", "kbuildsycoca5"] {
        run(prog, &[]);
    }
}

/// The user's data folder: under `options.os_home` when a test names one, else the real one.
pub fn data_home(options: &ConfigOptions) -> Result<PathBuf, String> {
    match &options.os_home {
        Some(h) => Ok(h.join(".local").join("share")),
        None => Ok(xdg_data_home(
            &crate::paths::home_dir()?,
            crate::paths::process_var("XDG_DATA_HOME")
                .and_then(|v| v.into_string().ok())
                .as_deref(),
        )),
    }
}

fn opt_out_marker(options: &ConfigOptions) -> Result<PathBuf, String> {
    Ok(options.dir(false)?.join("no-desktop-integration"))
}

/// The path the launcher should run: the AppImage file when running inside one, else `exe`.
pub fn launch_path(exe: &Path, appimage: Option<&str>) -> PathBuf {
    match appimage {
        Some(a) if !a.is_empty() && Path::new(a).is_absolute() => PathBuf::from(a),
        _ => exe.to_path_buf(),
    }
}

/// The desktop program the launcher should start, as seen from the console or the desktop app itself.
pub fn desktop_program() -> Result<PathBuf, String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let appimage = std::env::var("APPIMAGE").ok();
    if appimage.as_deref().is_some_and(|a| !a.is_empty()) {
        return Ok(launch_path(&exe, appimage.as_deref()));
    }
    let own = exe.file_name().and_then(|n| n.to_str()).unwrap_or("");
    if own.starts_with("ai-engineer-desktop") {
        return Ok(exe);
    }
    let sibling = exe.with_file_name("ai-engineer-desktop");
    if sibling.exists() {
        Ok(sibling)
    } else {
        Err("The desktop app (ai-engineer-desktop) isn't next to this program.".into())
    }
}

/// On a start of the desktop app: put the launcher and icons in place unless the owner removed them on purpose.
/// Never an error to the caller. Ok(true) when something was written.
pub fn ensure(options: &ConfigOptions, exe: &Path) -> bool {
    let (Ok(marker), Ok(dh)) = (opt_out_marker(options), data_home(options)) else {
        return false;
    };
    if marker.exists() {
        return false;
    }
    if is_current(&dh, exe) {
        return false;
    }
    match install(&dh, exe) {
        Ok(changed) => {
            if options.os_home.is_none() {
                refresh_caches(&dh);
            }
            changed
        }
        Err(e) => {
            eprintln!("desktop integration: {e}");
            false
        }
    }
}

/// `ai-engineer integrate [--remove]`: the text to print.
pub fn integrate(options: &ConfigOptions, on: bool) -> Result<String, String> {
    let dh = data_home(options)?;
    if on {
        let exe = desktop_program()?;
        let _ = std::fs::remove_file(opt_out_marker(options)?);
        let changed = install(&dh, &exe)?;
        if options.os_home.is_none() {
            refresh_caches(&dh);
        }
        Ok(format!(
            "{} the launcher ({}) and the icons under {}.",
            if changed { "Wrote" } else { "Already had" },
            desktop_path(&dh).display(),
            dh.join("icons").display()
        ))
    } else {
        let had = remove(&dh)?;
        let dir = options.dir(true)?;
        let _ = fsx::write_atomic(&dir.join("no-desktop-integration"), b"", Mode::Public);
        if options.os_home.is_none() {
            refresh_caches(&dh);
        }
        Ok(if had {
            "Removed the launcher and the icons; the app won't write them again until `ai-engineer integrate`.".into()
        } else {
            "There was no launcher to remove (and the app won't write one until `ai-engineer integrate`).".into()
        })
    }
}

#[cfg(all(test, unix))]
// Linux-only by design: the launcher and icons are XDG files; Windows has nothing of this.
mod tests {
    use super::*;

    fn tmp(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("aie-integ-{}-{tag}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn xdg_data_home_wins_when_absolute() {
        let h = Path::new("/home/u");
        assert_eq!(xdg_data_home(h, Some("/x/data")), PathBuf::from("/x/data"));
        assert_eq!(xdg_data_home(h, Some("rel")), h.join(".local/share"));
        assert_eq!(xdg_data_home(h, None), h.join(".local/share"));
    }

    #[test]
    fn install_writes_launcher_and_icons_and_follows_a_moved_binary() {
        let dh = tmp("install");
        let exe = Path::new("/opt/ai engineer/ai-engineer-desktop");
        assert!(!is_current(&dh, exe));
        assert!(install(&dh, exe).unwrap());
        let text = std::fs::read_to_string(desktop_path(&dh)).unwrap();
        for want in [
            "Exec=\"/opt/ai engineer/ai-engineer-desktop\"",
            "Icon=ai-engineer",
            "StartupWMClass=ai-engineer",
            "Categories=Game;Utility;",
            "Name=AI Engineer",
        ] {
            assert!(text.contains(want), "{want} in {text}");
        }
        for s in [16, 24, 32, 48, 64, 128, 256] {
            let p = dh.join(format!("icons/hicolor/{s}x{s}/apps/ai-engineer.png"));
            assert!(std::fs::read(p).unwrap().starts_with(b"\x89PNG"));
        }
        assert!(
            dh.join("icons/hicolor/scalable/apps/ai-engineer.svg")
                .exists()
        );
        assert!(is_current(&dh, exe));
        assert!(
            !install(&dh, exe).unwrap(),
            "nothing changes the second time"
        );
        let moved = Path::new("/home/u/Apps/ai-engineer-desktop");
        assert!(!is_current(&dh, moved));
        assert!(install(&dh, moved).unwrap());
        assert!(
            std::fs::read_to_string(desktop_path(&dh))
                .unwrap()
                .contains("/home/u/Apps/")
        );
        assert!(install(&dh, Path::new("relative")).is_err());
        assert!(remove(&dh).unwrap());
        assert!(!desktop_path(&dh).exists() && !remove(&dh).unwrap());
    }

    #[test]
    fn inside_an_appimage_the_launcher_runs_the_appimage_file() {
        let mounted = Path::new("/tmp/.mount_abc/usr/bin/ai-engineer-desktop");
        assert_eq!(
            launch_path(mounted, Some("/home/u/AI-Engineer.AppImage")),
            PathBuf::from("/home/u/AI-Engineer.AppImage")
        );
        assert_eq!(launch_path(mounted, None), mounted);
        assert_eq!(launch_path(mounted, Some("")), mounted);
        assert_eq!(launch_path(mounted, Some("rel.AppImage")), mounted);
    }

    #[test]
    fn ensure_respects_a_removal_until_integrate_is_run_again() {
        let dir = tmp("ensure");
        let opts = ConfigOptions {
            data_dir: Some(dir.join("data")),
            os_home: Some(dir.join("home")),
            ..Default::default()
        };
        let exe = Path::new("/opt/aie/ai-engineer-desktop");
        assert!(ensure(&opts, exe));
        assert!(!ensure(&opts, exe));
        assert!(desktop_path(&data_home(&opts).unwrap()).exists());
        integrate_off(&opts);
        assert!(!desktop_path(&data_home(&opts).unwrap()).exists());
        assert!(!ensure(&opts, exe), "removed on purpose: not written again");
        assert!(!desktop_path(&data_home(&opts).unwrap()).exists());
    }

    fn integrate_off(opts: &ConfigOptions) {
        assert!(integrate(opts, false).unwrap().contains("Removed"));
    }

    #[test]
    fn a_slow_desktop_tool_is_not_waited_for() {
        let started = std::time::Instant::now();
        super::run_quietly("sleep", &["20".as_ref()]);
        assert!(started.elapsed().as_secs() < 10, "{:?}", started.elapsed());
    }
}

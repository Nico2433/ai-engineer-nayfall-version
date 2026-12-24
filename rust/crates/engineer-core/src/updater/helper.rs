//! The copy of the program that does the switch once the app has ended.
use super::*;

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

/// The helper's arguments, as `spawn_switch` writes them.
fn switch_args(pid: u32, bundle: &Path, work: &Path, repair: bool) -> Vec<std::ffi::OsString> {
    let mut args: Vec<std::ffi::OsString> = vec![
        "update-switch".into(),
        pid.to_string().into(),
        bundle.into(),
        work.into(),
    ];
    if repair {
        args.push("repair".into());
    }
    args
}

/// The same read back by the helper: the process to wait for, the bundle, its work folder, and whether it repairs.
/// None: not a call of the updater's.
pub fn parse_switch_args(args: &[String]) -> Option<(u32, PathBuf, PathBuf, bool)> {
    let [mode, pid, bundle, work, rest @ ..] = args else {
        return None;
    };
    let pid = (mode == "update-switch").then(|| pid.parse().ok())??;
    Some((pid, bundle.into(), work.into(), rest == ["repair"]))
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
    cmd.args(switch_args(
        std::process::id(),
        &layout.bundle,
        &layout.work,
        repair_mode,
    ))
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

#[cfg(test)]
mod switch_tests {
    use super::*;

    #[test]
    fn what_starts_the_switch_is_what_the_helper_reads() {
        for repair in [false, true] {
            let args: Vec<String> = switch_args(42, Path::new("/a b"), Path::new("/w"), repair)
                .iter()
                .map(|a| a.to_string_lossy().into_owned())
                .collect();
            assert_eq!(
                parse_switch_args(&args),
                Some((42, "/a b".into(), "/w".into(), repair))
            );
        }
        assert_eq!(parse_switch_args(&["run".into()]), None);
    }
}

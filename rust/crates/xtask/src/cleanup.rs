//! Who owns what from before the first spawn to the last reap: the scratch folder and the process groups started for it. A
//! `Cleanup` is made before anything is created, handed to every spawn, and finished explicitly (SIGTERM, wait, SIGKILL, wait until
//! no member of any group remains, remove the folder, report every failure); if it is dropped unfinished (a panic, an early return)
//! the same is done without waiting, as a last resort.
use crate::R;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::process::Child;

#[derive(Default)]
struct Inner {
    dir: Mutex<Option<PathBuf>>,
    groups: Mutex<Vec<i32>>,
}

#[derive(Clone, Default)]
pub struct Cleanup(Arc<Inner>);

/// Whether any process of group `pgid` still exists (a zombie that nobody has waited for counts).
#[cfg(unix)]
fn group_exists(pgid: i32) -> bool {
    unsafe { libc::kill(-pgid, 0) == 0 }
}
#[cfg(not(unix))]
fn group_exists(_: i32) -> bool {
    false
}

/// Ends the group of a process started with `process_group(0)` and waits until nothing of it is left: SIGTERM to the group, the
/// leader waited for up to `grace` (its wait errors are errors), SIGKILL to what remains (the leader, if it ignored the first
/// signal, and every descendant that outlived it), then until `kill(-pgid, 0)` says no member exists.
pub async fn terminate_group(child: Option<&mut Child>, pgid: i32, grace: Duration) -> R<()> {
    let mut problem = None;
    #[cfg(unix)]
    {
        if group_exists(pgid) {
            unsafe { libc::kill(-pgid, libc::SIGTERM) };
        }
        if let Some(c) = child {
            match tokio::time::timeout(grace, c.wait()).await {
                Ok(Ok(_)) => {}
                Ok(Err(e)) => problem = Some(format!("waiting for process {pgid}: {e}")),
                Err(_) => {}
            }
            if group_exists(pgid) {
                unsafe { libc::kill(-pgid, libc::SIGKILL) };
            }
            // (Reaps the leader when the grace ran out.)
            if let Ok(Err(e)) = tokio::time::timeout(Duration::from_secs(10), c.wait()).await {
                problem.get_or_insert(format!("waiting for process {pgid} after SIGKILL: {e}"));
            }
        } else {
            tokio::time::sleep(Duration::from_millis(50)).await;
            if group_exists(pgid) {
                unsafe { libc::kill(-pgid, libc::SIGKILL) };
            }
        }
        let end = Instant::now() + Duration::from_secs(10);
        while group_exists(pgid) {
            if Instant::now() > end {
                return Err(problem.unwrap_or_else(|| {
                    format!("process group {pgid} still has members after SIGKILL")
                }));
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    }
    #[cfg(not(unix))]
    if let Some(c) = child {
        let _ = c.kill().await;
        let _ = c.wait().await;
    }
    problem.map_or(Ok(()), Err)
}

impl Cleanup {
    pub fn new() -> Cleanup {
        Cleanup::default()
    }

    pub fn set_dir(&self, dir: PathBuf) {
        *self.0.dir.lock().unwrap() = Some(dir);
    }

    pub fn add_group(&self, pid: u32) {
        self.0.groups.lock().unwrap().push(pid as i32);
    }

    pub fn forget_group(&self, pid: u32) {
        self.0.groups.lock().unwrap().retain(|g| *g != pid as i32);
    }

    /// Stops every group still registered, then removes the folder. Everything that went wrong is in the error.
    pub async fn finish(&self) -> R<()> {
        let groups: Vec<i32> = std::mem::take(&mut *self.0.groups.lock().unwrap());
        let mut errors = vec![];
        for g in groups {
            if let Err(e) = terminate_group(None, g, Duration::from_secs(15)).await {
                errors.push(e);
            }
        }
        if let Some(dir) = self.0.dir.lock().unwrap().take() {
            if let Err(e) = remove_scratch(&dir) {
                errors.push(e);
            }
        }
        if errors.is_empty() {
            Ok(())
        } else {
            Err(errors.join("; "))
        }
    }
}

/// Removes a scratch folder this harness made: only a real directory (never a link someone put in its place).
pub fn remove_scratch(dir: &Path) -> R<()> {
    match dir.symlink_metadata() {
        Ok(m) if m.is_dir() => {
            std::fs::remove_dir_all(dir).map_err(|e| format!("removing {}: {e}", dir.display()))
        }
        Ok(_) => Err(format!("{} is not a directory: left alone", dir.display())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(format!("{}: {e}", dir.display())),
    }
}

impl Drop for Inner {
    fn drop(&mut self) {
        #[cfg(unix)]
        for g in self.groups.get_mut().unwrap().drain(..) {
            if group_exists(g) {
                unsafe { libc::kill(-g, libc::SIGKILL) };
            }
        }
        if let Some(dir) = self.dir.get_mut().unwrap().take() {
            let _ = remove_scratch(&dir);
        }
    }
}

//! Who owns what from before the first spawn to the last reap: the scratch folder, the processes started for it (their `Child`
//! handles, kept here and not by whoever started them, so an interruption can't lose one) and the background tasks. A `Cleanup` is
//! made before anything is created, handed to every spawn, and finished explicitly (every process group ended and waited for, the
//! tasks aborted and joined, the folder removed, every failure reported); if it is dropped unfinished (a panic, an early return)
//! the same is done without waiting, as a last resort.
//!
//! Signals only go to a group while its leader has **not been reaped**: an unreaped leader (alive, or a zombie) keeps the process
//! id from being given to anything else, so `kill(-pgid, …)` can't reach a stranger. Once the leader is reaped nothing is sent any
//! more; the group is only waited on until it is empty.
use crate::R;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::process::Child;

#[derive(Default)]
struct Inner {
    dir: Mutex<Option<PathBuf>>,
    owned: Mutex<Vec<Arc<Owned>>>,
    tasks: Mutex<Vec<tokio::task::JoinHandle<()>>>,
}

#[derive(Clone, Default)]
pub struct Cleanup(Arc<Inner>);

/// What the leader of a group is doing, without ever reaping it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Leader {
    Running,
    /// Ended, not yet waited for (a zombie: its id is still ours).
    Exited,
    /// Not our child any more (`ECHILD`: reaped, by us or by whoever else): its id may be anyone's, nothing is sent to it.
    Gone,
    /// The kernel said something else (an errno): what the process is isn't known, so nothing is sent to it either.
    Unknown(i32),
}

#[cfg(unix)]
pub fn leader_state(pid: u32) -> Leader {
    let mut info: libc::siginfo_t = unsafe { std::mem::zeroed() };
    let r = unsafe {
        libc::waitid(
            libc::P_PID,
            pid as libc::id_t,
            &mut info,
            libc::WEXITED | libc::WNOHANG | libc::WNOWAIT,
        )
    };
    if r != 0 {
        return match std::io::Error::last_os_error().raw_os_error() {
            Some(libc::ECHILD) => Leader::Gone,
            Some(e) => Leader::Unknown(e),
            None => Leader::Unknown(-1),
        };
    }
    if unsafe { info.si_pid() } == 0 {
        Leader::Running
    } else {
        Leader::Exited
    }
}

#[cfg(not(unix))]
pub fn leader_state(_: u32) -> Leader {
    Leader::Gone
}

/// Whether a signal may be sent to the group: only while the leader is running or an unreaped zombie (its id is pinned).
fn signalable(state: Leader) -> bool {
    matches!(state, Leader::Running | Leader::Exited)
}

/// Whether anyone is left in group `pgid` (probing with signal 0 never harms; an id some stranger has since got reads as "gone"
/// when it isn't ours to signal).
#[cfg(unix)]
fn group_has_members(pgid: i32) -> bool {
    unsafe { libc::kill(-pgid, 0) == 0 }
}
#[cfg(not(unix))]
fn group_has_members(_: i32) -> bool {
    false
}

/// A started process and its group: the leader's handle stays here until the group has been ended.
pub struct Owned {
    pgid: i32,
    child: tokio::sync::Mutex<Option<Child>>,
    /// The leader was waited for (its id is no longer pinned): nothing may be signalled any more.
    reaped: std::sync::atomic::AtomicBool,
}

async fn until_empty(pgid: i32, limit: Duration) -> R<()> {
    let end = Instant::now() + limit;
    while group_has_members(pgid) {
        if Instant::now() > end {
            return Err(format!(
                "process group {pgid} still has members after SIGKILL"
            ));
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    Ok(())
}

impl Owned {
    pub fn pid(&self) -> u32 {
        self.pgid as u32
    }

    /// Whether the leader has ended (not reaping it): exited, or no longer ours to look at.
    pub fn has_exited(&self) -> bool {
        self.reaped.load(std::sync::atomic::Ordering::SeqCst)
            || leader_state(self.pgid as u32) != Leader::Running
    }

    /// Waits for the leader to end by itself for up to `limit` (the map creation); `None` when it didn't. The group is then ended
    /// too (what the leader left running), still before the leader is reaped. The leader counts as reaped only once its wait
    /// succeeded.
    pub async fn wait_exit(&self, limit: Duration) -> R<Option<std::process::ExitStatus>> {
        let end = Instant::now() + limit;
        loop {
            match leader_state(self.pgid as u32) {
                Leader::Running => {
                    if Instant::now() > end {
                        return Ok(None);
                    }
                    tokio::time::sleep(Duration::from_millis(20)).await;
                }
                Leader::Exited => break,
                other => {
                    return Err(format!(
                        "process {} can't be waited for ({other:?})",
                        self.pgid
                    ));
                }
            }
        }
        let mut g = self.child.lock().await;
        let Some(child) = g.as_mut() else {
            return Ok(None);
        };
        #[cfg(unix)]
        if signalable(leader_state(self.pgid as u32)) {
            unsafe { libc::kill(-self.pgid, libc::SIGKILL) }; // (the leader is unreaped: the id is ours)
        }
        let status = child
            .wait()
            .await
            .map_err(|e| format!("waiting for process {}: {e}", self.pgid))?;
        self.reaped.store(true, std::sync::atomic::Ordering::SeqCst);
        *g = None;
        drop(g);
        until_empty(self.pgid, Duration::from_secs(10)).await?;
        Ok(Some(status))
    }

    /// Ends the group and waits until nothing of it is left: SIGTERM to the group, the leader given `grace` to end (waited for
    /// without reaping it), SIGKILL to what remains (the leader if it ignored the first signal, descendants that outlived it), then the
    /// leader is reaped and the group waited on until it is empty. Nothing is sent once the leader is `Gone` or its state is unknown;
    /// the leader counts as reaped only when its wait succeeded (a failed or timed-out wait leaves the handle for another try).
    pub async fn terminate(&self, grace: Duration) -> R<()> {
        let mut g = self.child.lock().await;
        let Some(child) = g.as_mut() else {
            return if self.reaped.load(std::sync::atomic::Ordering::SeqCst) {
                until_empty(self.pgid, Duration::from_secs(10)).await
            } else {
                Ok(())
            };
        };
        #[cfg(unix)]
        {
            let state = leader_state(self.pgid as u32);
            if signalable(state) {
                unsafe { libc::kill(-self.pgid, libc::SIGTERM) };
                let end = Instant::now() + grace;
                while leader_state(self.pgid as u32) == Leader::Running && Instant::now() < end {
                    tokio::time::sleep(Duration::from_millis(20)).await;
                }
                if signalable(leader_state(self.pgid as u32)) {
                    unsafe { libc::kill(-self.pgid, libc::SIGKILL) };
                }
            } else if let Leader::Unknown(e) = state {
                return Err(format!(
                    "process {}: waitid failed ({e}); nothing was sent to it",
                    self.pgid
                ));
            }
        }
        #[cfg(not(unix))]
        let _ = child.kill().await;
        match tokio::time::timeout(Duration::from_secs(10), child.wait()).await {
            Ok(Ok(_)) => {
                self.reaped.store(true, std::sync::atomic::Ordering::SeqCst);
                *g = None;
            }
            Ok(Err(e)) => return Err(format!("waiting for process {}: {e}", self.pgid)),
            Err(_) => return Err(format!("process {} didn't end after SIGKILL", self.pgid)),
        }
        drop(g);
        until_empty(self.pgid, Duration::from_secs(10)).await
    }
}

impl Cleanup {
    pub fn new() -> Cleanup {
        Cleanup::default()
    }

    pub fn set_dir(&self, dir: PathBuf) {
        *self.0.dir.lock().unwrap() = Some(dir);
    }

    /// Takes over a started process (it must lead a group of its own); from here on it is this cleanup's to end.
    pub fn adopt(&self, child: Child) -> Option<Arc<Owned>> {
        let pid = child.id()?;
        let owned = Arc::new(Owned {
            pgid: pid as i32,
            child: tokio::sync::Mutex::new(Some(child)),
            reaped: Default::default(),
        });
        self.0.owned.lock().unwrap().push(owned.clone());
        Some(owned)
    }

    /// A background task that must not outlive the run (aborted and joined by `finish`/`abort_tasks`).
    pub fn add_task(&self, handle: tokio::task::JoinHandle<()>) {
        self.0.tasks.lock().unwrap().push(handle);
    }

    pub async fn abort_tasks(&self) {
        let tasks: Vec<_> = std::mem::take(&mut *self.0.tasks.lock().unwrap());
        for t in tasks {
            t.abort();
            let _ = t.await;
        }
    }

    /// Ends everything still owned, then removes the folder. Everything that went wrong is in the error.
    pub async fn finish(&self) -> R<()> {
        self.abort_tasks().await;
        let owned: Vec<Arc<Owned>> = std::mem::take(&mut *self.0.owned.lock().unwrap());
        let mut errors = vec![];
        for o in owned {
            if let Err(e) = o.terminate(Duration::from_secs(15)).await {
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
        for t in self.tasks.get_mut().unwrap().drain(..) {
            t.abort();
        }
        #[cfg(unix)]
        for o in self.owned.get_mut().unwrap().drain(..) {
            // Only a leader that hasn't been reaped pins its group's id: otherwise nothing is sent.
            let still_ours = !o.reaped.load(std::sync::atomic::Ordering::SeqCst)
                && o.child.try_lock().is_ok_and(|g| g.is_some())
                && signalable(leader_state(o.pgid as u32));
            if still_ours {
                unsafe { libc::kill(-o.pgid, libc::SIGKILL) };
            }
        }
        if let Some(dir) = self.dir.get_mut().unwrap().take() {
            let _ = remove_scratch(&dir);
        }
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn a_process_that_is_not_ours_to_wait_for_is_gone_and_gets_nothing() {
        // Not our child: waitid says ECHILD.
        assert_eq!(leader_state(1), Leader::Gone);
        assert!(
            !signalable(Leader::Gone)
                && !signalable(Leader::Unknown(22))
                && signalable(Leader::Running)
                && signalable(Leader::Exited)
        );
    }

    #[tokio::test(flavor = "current_thread")]
    async fn terminating_a_leader_that_is_gone_sends_nothing_to_whoever_has_its_id() {
        // A bystander: a grandchild of ours (so not our child) that stands in for a stranger holding the id.
        let out = std::process::Command::new("/bin/sh")
            .args(["-c", "sleep 60 >/dev/null 2>&1 & echo $!"])
            .output()
            .unwrap();
        let stranger: i32 = String::from_utf8_lossy(&out.stdout).trim().parse().unwrap();
        // The "leader" is a child of ours that ended and is waited for; its recorded id is the stranger's.
        let mut dummy = tokio::process::Command::new("/bin/true").spawn().unwrap();
        dummy.wait().await.unwrap();
        let owned = Owned {
            pgid: stranger,
            child: tokio::sync::Mutex::new(Some(dummy)),
            reaped: Default::default(),
        };
        let _ = owned.terminate(Duration::from_millis(200)).await;
        assert_eq!(
            unsafe { libc::kill(stranger, 0) },
            0,
            "the stranger was signalled"
        );
        unsafe { libc::kill(stranger, libc::SIGKILL) };
    }
}

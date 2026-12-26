//! Quit ends the process within a bounded time: the turns are stopped and the children killed (the worker's `Stop`), the tray
//! icon is dropped, and if anything still hangs (the window's teardown, the core, a child) a watchdog ends the process anyway.
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

/// How long Quit may take before the process is ended regardless.
pub const DEADLINE: Duration = Duration::from_secs(8);

static ARMED: AtomicBool = AtomicBool::new(false);

/// Starts the watchdog once: after `deadline` it runs `then` (the real one logs and exits). Later calls do nothing.
pub fn arm_with(deadline: Duration, then: impl FnOnce() + Send + 'static) -> bool {
    arm_flag(&ARMED, deadline, then)
}

fn arm_flag(flag: &AtomicBool, deadline: Duration, then: impl FnOnce() + Send + 'static) -> bool {
    if flag.swap(true, Ordering::SeqCst) {
        return false;
    }
    let _ = std::thread::Builder::new()
        .name("ai-engineer-quit-watchdog".into())
        .spawn(move || {
            std::thread::sleep(deadline);
            then();
        });
    true
}

/// The real watchdog: the process ends after `DEADLINE` whatever is still running.
pub fn arm() {
    arm_with(DEADLINE, || {
        ai_engineer::events::log(&format!(
            "Quit took more than {} s: ending the process now.",
            DEADLINE.as_secs()
        ));
        crate::finish();
        std::process::exit(0);
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc::channel;

    /// Quit waits for a Stop as long as the core gives the turns to end: one that takes 5 s is still heard.
    #[test]
    fn quit_hears_a_stop_that_takes_as_long_as_the_core_gives_it() {
        let (tx, rx) = channel();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_secs(5));
            let _ = tx.send(crate::worker::Update::Stopped);
        });
        assert!(crate::wait_stopped(&rx));
        // (The watchdog ends the process only past that wait.)
        assert!(DEADLINE > crate::worker::STOP_WAIT);
    }

    #[test]
    fn the_watchdog_runs_its_action_after_the_deadline_and_only_once() {
        let flag = AtomicBool::new(false);
        let (tx, rx) = channel();
        let tx2 = tx.clone();
        assert!(arm_flag(&flag, Duration::from_millis(30), move || tx
            .send(1)
            .unwrap()));
        assert!(!arm_flag(&flag, Duration::from_millis(1), move || tx2
            .send(2)
            .unwrap()));
        assert_eq!(rx.recv_timeout(Duration::from_secs(5)), Ok(1));
        assert!(rx.recv_timeout(Duration::from_millis(100)).is_err());
    }
}

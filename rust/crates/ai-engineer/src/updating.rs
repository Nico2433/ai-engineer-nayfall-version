//! What both front ends say about updates, in one place: what a newer release is and how this copy gets it. Only a one-file
//! install updates itself (`engineer_core::updater_appimage`).
use engineer_core::updates::{self, UpdateInfo};
use serde_json::Value;

pub const NO_KEY: &str = "This build has no update key built in yet (the owner creates it, see docs/release.md), so installing updates from the app is refused. Download the release by hand.";

/// Said to a copy that isn't a one-file install (a folder of programs, say).
pub const NOT_SINGLE: &str = "This kind of install no longer updates itself: download the single file from https://github.com/Nico2433/ai-engineer-nayfall-version/releases/latest";

/// The latest release is newer than this app: what to offer.
pub fn newer(release: &Value) -> Result<Option<UpdateInfo>, String> {
    let i = updates::check(release, engineer_core::VERSION)?;
    Ok(i.newer.then_some(i))
}

/// Why `update apply` and its like do nothing here: the window updates a one-file install, nothing updates another.
pub fn console_refusal() -> String {
    match engineer_core::updater_appimage::running_single_file() {
        Some((_, kind)) => format!(
            "This copy is a single {}: it updates from the app window (Settings > App & updates), not from this command.",
            kind.noun()
        ),
        None => NOT_SINGLE.into(),
    }
}

/// The lines of `update status` after the policy.
pub fn status() -> Vec<String> {
    vec![
        format!(
            "version: {} ({})",
            engineer_core::VERSION,
            engineer_core::updater::current_target()
        ),
        format!("self-update: not from the console. {}", console_refusal()),
    ]
}

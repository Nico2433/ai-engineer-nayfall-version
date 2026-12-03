//! What both front ends do about updates, in one place: whether this copy can update itself, downloading and staging the
//! latest release, the rollback, and the plain-words status. The checks and the switch are `engineer_core::updater`.
use engineer_core::config::ConfigOptions;
use engineer_core::updater::{self, Fetcher, InstallLayout};
use engineer_core::updates::{self, UpdateInfo};
use serde_json::Value;

pub const NO_KEY: &str = "This build has no update key built in yet (the owner creates it, see docs/release.md), so installing updates from the app is refused. Download the release by hand.";

/// How this copy is installed: Ok when it can update itself, else the reason it can't.
pub fn layout(opts: &ConfigOptions) -> Result<InstallLayout, String> {
    InstallLayout::detect(opts)
}

/// The latest release is newer than this app: what to offer.
pub fn newer(release: &Value) -> Result<Option<UpdateInfo>, String> {
    let i = updates::check(release, engineer_core::VERSION)?;
    Ok(i.newer.then_some(i))
}

/// Downloads, verifies and stages `release`; it installs when the app exits (or when the console command that asked ends).
pub async fn stage_release<F: Fetcher>(
    fetcher: &F,
    layout: &InstallLayout,
    key: &str,
    release: &Value,
    target: &str,
) -> Result<String, String> {
    if key.trim().is_empty() {
        return Err(NO_KEY.into());
    }
    if newer(release)?.is_none() {
        return Err("Already up to date.".into());
    }
    updater::stage(
        fetcher,
        key,
        release,
        updates::UPDATE_REPO,
        layout,
        engineer_core::VERSION,
        target,
    )
    .await
}

/// Marks the previous bundle to come back when the app exits.
pub fn rollback(layout: &InstallLayout) -> Result<String, String> {
    updater::schedule_rollback(layout, updater::current_target())
}

/// The status page of `update status`, also the Settings line.
pub fn status(layout: &Result<InstallLayout, String>) -> Vec<String> {
    let mut v = vec![format!(
        "version: {} ({})",
        engineer_core::VERSION,
        updater::current_target()
    )];
    match layout {
        Err(why) => v.push(format!("self-update: off ({why})")),
        Ok(l) => {
            v.push(format!(
                "self-update: on (installed in {})",
                l.bundle.display()
            ));
            v.push(match l.previous_version() {
                Some(p) => format!(
                    "previous version kept: {p} (`ai-engineer update rollback` returns to it)"
                ),
                None => "previous version kept: none yet".into(),
            });
            if let Some(p) = l.pending() {
                let what = match p.action {
                    updater::Action::Update => "update",
                    updater::Action::Rollback => "rollback",
                };
                v.push(format!("waiting to install: {what} {}", p.version));
            }
            if l.interrupted() {
                v.push("an interrupted update was found: stop the app and run `ai-engineer update repair`".into());
            }
            if let Ok(t) = std::fs::read_to_string(l.work.join("last-result.txt")) {
                v.push(format!("last switch: {}", t.trim()));
            }
        }
    }
    v
}

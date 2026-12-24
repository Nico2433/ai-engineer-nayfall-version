//! The app's log file (`logs/ai-engineer.log` in the data folder) and the recent activity read from it. The console writes
//! every line it prints here too (no line holds a secret: they are the lines the owner already sees); the file is
//! rotated at 1 MiB (the old one kept as `.1`).
use crate::config::ConfigOptions;
use std::io::Write;
use std::path::PathBuf;

pub const MAX_BYTES: u64 = 1024 * 1024;
/// A line that starts a run: the activity of the latest run is what follows the last one.
pub const SESSION_MARK: &str = "=== session start ===";

pub fn log_dir(options: &ConfigOptions) -> Option<PathBuf> {
    options.dir(false).ok().map(|d| d.join("logs"))
}

pub fn log_path(options: &ConfigOptions) -> Option<PathBuf> {
    log_dir(options).map(|d| d.join("ai-engineer.log"))
}

/// Appends a line (best effort: a log that can't be written never stops the app). Bearer values and key shapes are
/// scrubbed first: the log's promise that no line holds a secret doesn't rest on every caller.
pub fn append(options: &ConfigOptions, line: &str) {
    let Some(dir) = log_dir(options) else {
        return;
    };
    if crate::fsx::create_private_dir(&dir).is_err() {
        return;
    }
    let path = dir.join("ai-engineer.log");
    if std::fs::metadata(&path).is_ok_and(|m| m.len() >= MAX_BYTES) {
        let _ = std::fs::rename(&path, dir.join("ai-engineer.log.1"));
    }
    if let Ok(mut f) = crate::fsx::open_append_private(&path) {
        let _ = writeln!(
            f,
            "{}",
            crate::secret::redact_secrets(line).replace(['\r', '\n'], " ")
        );
    }
}

pub fn session_start(options: &ConfigOptions) {
    append(options, SESSION_MARK);
}

fn lines_of(path: &std::path::Path) -> Vec<String> {
    std::fs::read_to_string(path)
        .map(|t| t.lines().map(String::from).collect())
        .unwrap_or_default()
}

/// The log file as it is now, to tell whether it changed: its length and when it was written.
pub type Stamp = (u64, std::time::SystemTime);

pub fn stamp(options: &ConfigOptions) -> Option<Stamp> {
    let m = std::fs::metadata(log_path(options)?).ok()?;
    Some((m.len(), m.modified().ok()?))
}

/// The last `n` lines (the rotated file fills in when the current one is short).
pub fn tail(options: &ConfigOptions, n: usize) -> Vec<String> {
    let Some(dir) = log_dir(options) else {
        return vec![];
    };
    let mut lines = lines_of(&dir.join("ai-engineer.log.1"));
    lines.extend(lines_of(&dir.join("ai-engineer.log")));
    let from = lines.len().saturating_sub(n);
    lines.split_off(from)
}

/// What happened since the latest run started, the last `n` lines of it (the marker itself isn't one).
pub fn activity(options: &ConfigOptions, n: usize) -> Vec<String> {
    let lines = log_path(options).map(|p| lines_of(&p)).unwrap_or_default();
    let start = lines
        .iter()
        .rposition(|l| l == SESSION_MARK)
        .map(|i| i + 1)
        .unwrap_or(0);
    let run: Vec<String> = lines[start..].to_vec();
    let from = run.len().saturating_sub(n);
    run[from..].to_vec()
}

//! The app's log file (`logs/ai-engineer.log` in the data folder) and the recent activity read from it. The console writes
//! every line it prints here too (no line holds a secret: they are the lines the owner already sees); the file is
//! rotated at 1 MiB (the old one kept as `.1`).
use crate::config::ConfigOptions;
use std::io::Write;
use std::path::PathBuf;

pub const MAX_BYTES: u64 = 1024 * 1024;
/// A line that starts a run: the activity of the latest run is what follows the last one.
pub const SESSION_MARK: &str = "=== session start ===";

pub fn log_dir(options: &ConfigOptions) -> PathBuf {
    options.dir(false).join("logs")
}

pub fn log_path(options: &ConfigOptions) -> PathBuf {
    log_dir(options).join("ai-engineer.log")
}

/// Appends a line (best effort: a log that can't be written never stops the app).
pub fn append(options: &ConfigOptions, line: &str) {
    let dir = log_dir(options);
    if crate::cli::proc::make_private(&dir).is_err() {
        return;
    }
    let path = log_path(options);
    if std::fs::metadata(&path).is_ok_and(|m| m.len() >= MAX_BYTES) {
        let _ = std::fs::rename(&path, dir.join("ai-engineer.log.1"));
    }
    let mut open = std::fs::OpenOptions::new();
    open.create(true).append(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut open, 0o600);
    if let Ok(mut f) = open.open(&path) {
        let _ = writeln!(f, "{}", line.replace(['\r', '\n'], " "));
    }
}

pub fn session_start(options: &ConfigOptions) {
    append(options, SESSION_MARK);
}

fn lines_of(path: &PathBuf) -> Vec<String> {
    std::fs::read_to_string(path)
        .map(|t| t.lines().map(String::from).collect())
        .unwrap_or_default()
}

/// The last `n` lines (the rotated file fills in when the current one is short).
pub fn tail(options: &ConfigOptions, n: usize) -> Vec<String> {
    let mut lines = lines_of(&log_dir(options).join("ai-engineer.log.1"));
    lines.extend(lines_of(&log_path(options)));
    let from = lines.len().saturating_sub(n);
    lines.split_off(from)
}

/// What happened since the latest run started, the last `n` lines of it (the marker itself isn't one).
pub fn activity(options: &ConfigOptions, n: usize) -> Vec<String> {
    let lines = lines_of(&log_path(options));
    let start = lines
        .iter()
        .rposition(|l| l == SESSION_MARK)
        .map(|i| i + 1)
        .unwrap_or(0);
    let run: Vec<String> = lines[start..].to_vec();
    let from = run.len().saturating_sub(n);
    run[from..].to_vec()
}

//! The one-engineer app's conversation, given to the engineer it belongs to.
use super::*;

/// What adopting the one-engineer app's conversation came to.
#[derive(Debug, PartialEq)]
pub enum Adoption {
    /// Nothing old to adopt (none, or already adopted).
    None,
    Adopted,
    /// There is an old conversation but whose it is can't be told: left untouched, with why.
    Ambiguous(String),
}

/// A conversation of the one-engineer app (files named for the save alone) goes to the owner's first engineer, once, and only with
/// trusted provenance: the old saved state itself records the owner index it was kept for (`"owner"`) and it is this owner's, and the
/// mod says this engineer is the one from before ids (`legacy`, the only one). The one-engineer app never wrote an owner, so its
/// files can't be matched to anyone: they are left exactly where they are, and the engineer starts clean (the log says so). The
/// files are renamed to the engineer's key, all or none; `<session>.adopted` is written only after they all moved.
pub fn adopt_legacy(
    dir: &Path,
    session: &str,
    owner: i64,
    key: &str,
    entry: &RosterEntry,
    legacy_engineers: usize,
) -> Adoption {
    let old = session_key(session);
    let marker = dir.join(format!("{old}.adopted"));
    if marker.exists() {
        return Adoption::None;
    }
    let history = dir.join(format!("{old}.json"));
    let state = dir.join(format!("{old}.state"));
    if !history.exists() && !state.exists() {
        return Adoption::None;
    }
    let recorded = std::fs::read_to_string(&state)
        .ok()
        .and_then(|t| engineer_core::wire::parse(&t).ok())
        .and_then(|v| v["owner"].as_i64());
    match recorded {
        None => {
            return Adoption::Ambiguous(
                "the old saved conversation doesn't record whose it is, so it can't be given to anyone; this engineer starts clean".into(),
            );
        }
        Some(o) if o != owner => {
            return Adoption::Ambiguous(format!(
                "the old saved conversation was kept for player {o}, not for this owner ({owner})"
            ));
        }
        Some(_) => {}
    }
    if !entry.legacy || legacy_engineers != 1 {
        return Adoption::Ambiguous(format!(
            "#{} {} isn't the one engineer that existed before ids ({} of them)",
            entry.number, entry.name, legacy_engineers
        ));
    }
    if dir.join(format!("{key}.json")).exists() || dir.join(format!("{key}.state")).exists() {
        return Adoption::Ambiguous("this engineer already has a conversation of its own".into());
    }
    // Everything the old conversation kept: the history, the state and what hangs off them (a handoff of an earlier model).
    let mut moves: Vec<(PathBuf, PathBuf)> = vec![];
    if let Ok(entries) = std::fs::read_dir(dir) {
        for e in entries.flatten() {
            let name = e.file_name().to_string_lossy().to_string();
            if let Some(rest) = name.strip_prefix(&format!("{old}."))
                && rest != "adopted"
            {
                moves.push((e.path(), dir.join(format!("{key}.{rest}"))));
            }
        }
    }
    moves.sort();
    let mut done: Vec<(PathBuf, PathBuf)> = vec![];
    for (from, to) in &moves {
        if let Err(e) = std::fs::rename(from, to) {
            // (All or none: what moved goes back, no marker is written.)
            for (f, t) in done.iter().rev() {
                let _ = std::fs::rename(t, f);
            }
            return Adoption::Ambiguous(format!("the old files couldn't be moved ({e})"));
        }
        done.push((from.clone(), to.clone()));
    }
    if fsx::write_atomic(&marker, owner.to_string().as_bytes(), fsx::Mode::Private).is_err() {
        for (f, t) in done.iter().rev() {
            let _ = std::fs::rename(t, f);
        }
        return Adoption::Ambiguous("the adoption couldn't be recorded".into());
    }
    Adoption::Adopted
}

/// Removes an engineer's conversation files (it was removed for good: ids are never given again).
pub fn forget_files(dir: &Path, key: &str) {
    if let Ok(entries) = std::fs::read_dir(dir) {
        for e in entries.flatten() {
            let name = e.file_name().to_string_lossy().to_string();
            if name.starts_with(&format!("{key}.")) {
                let _ = std::fs::remove_file(e.path());
            }
        }
    }
}

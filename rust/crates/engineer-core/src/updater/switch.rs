//! Putting a staged bundle in place, rollback and recovery.
use super::*;

/// Every file of a marker's inventory is there, a real file, and has the recorded hash.
pub(super) fn verify_inventory(dir: &Path, m: &Marker) -> Result<(), String> {
    for (name, sha) in &m.files {
        if hash_file(&dir.join(name))? != *sha {
            return Err(format!(
                "{name} in {} doesn't match its record.",
                dir.display()
            ));
        }
    }
    Ok(())
}

/// Marks the previous bundle to be put back when the app exits (after checking that it is whole).
pub fn schedule_rollback(layout: &InstallLayout, target: &str) -> Result<String, String> {
    layout.verify()?;
    let _lock = TxLock::take(&layout.work)?;
    let installed = layout
        .installed()
        .ok_or("This copy has no valid bundle record: it doesn't update itself.")?;
    let prev = previous_marker(layout)?;
    if prev.target != target || installed.target != target {
        return Err("The previous version is for another platform: can't go back to it.".into());
    }
    check_previous(&layout.previous(), &prev, &installed.version)?;
    let pending = Pending {
        id: layout.id.clone(),
        action: Action::Rollback,
        version: prev.version.clone(),
        bundle: layout.bundle_str(),
        target: target.into(),
        from: installed.version,
    };
    write_json(&layout.pending_path(), &pending)?;
    Ok(prev.version)
}

pub(super) fn size_in(dir: &Path, name: &str) -> Result<u64, String> {
    Ok(plain_file(&dir.join(name))?.len())
}

/// Brings the bundle back to the previous version a journal says it should be, after verifying the whole backup.
pub(super) fn recover_locked(layout: &InstallLayout, target: &str) -> Result<bool, String> {
    if !layout.interrupted() {
        return Ok(false);
    }
    let keep = |why: &str| {
        format!(
            "{why} The interrupted update's journal is kept; the install may be inconsistent: reinstall from a release bundle if the programs don't start."
        )
    };
    let j: Journal = serde_json::from_slice(&read_small(&layout.journal_path(), 4096)?)
        .map_err(|_| keep("The journal can't be read."))?;
    if j.id != layout.id || j.bundle != layout.bundle_str() || j.target != target {
        return Err(keep("The journal belongs to another install or platform."));
    }
    layout.backup_is_ours().map_err(|e| keep(&e))?;
    version_of(&j.from, "The journal's version")?;
    version_of(&j.to, "The journal's version")?;
    let prev_dir = layout.previous();
    let prev =
        read_marker(&prev_dir).ok_or_else(|| keep("The backup's record is missing or invalid."))?;
    let expected = match j.action {
        Action::Update => &j.from,
        Action::Rollback => &j.to,
    };
    if prev.target != target || &prev.version != expected {
        return Err(keep("The backup isn't the version this journal expects."));
    }
    verify_inventory(&prev_dir, &prev)
        .map_err(|e| keep(&format!("The backup is damaged ({e}).")))?;
    restore_backup(layout, &prev, None).map_err(|e| keep(&e))?;
    let _ = std::fs::remove_file(layout.journal_path());
    let _ = std::fs::remove_file(layout.pending_path());
    sync_dir(&layout.work);
    Ok(true)
}

/// `update repair`: puts the previous version back if a switch was interrupted. Nothing else does this behind your back
/// except the next switch; `status` only reports it.
pub fn repair(layout: &InstallLayout, target: &str) -> Result<bool, String> {
    layout.verify()?;
    let _lock = TxLock::take(&layout.work)?;
    recover_locked(layout, target)
}

/// Does what `pending.json` says, after checking it belongs to this install. Run by the helper after the app has exited.
/// `stop_after`: a drill's interruption (None in real use).
pub fn apply_pending(
    layout: &InstallLayout,
    public_key: &str,
    target: &str,
    stop_after: Option<usize>,
) -> Result<String, String> {
    layout.verify()?;
    let _lock = TxLock::take(&layout.work)?;
    recover_locked(layout, target)?;
    let pending = layout
        .pending()
        .ok_or("Nothing is waiting to be installed.")?;
    let installed = layout
        .installed()
        .ok_or("The installed bundle has no valid record.")?;
    version_of(&pending.version, "The pending version")?;
    if pending.id != layout.id
        || pending.bundle != layout.bundle_str()
        || pending.target != target
        || installed.target != target
        || pending.from != installed.version
    {
        return Err("What is pending doesn't belong to this install (another folder, platform or version): not doing it.".into());
    }
    let result = match pending.action {
        Action::Update => switch_update(
            layout,
            public_key,
            target,
            &pending.version,
            &installed,
            stop_after,
        ),
        Action::Rollback => {
            switch_rollback(layout, &installed, &pending.version, target, stop_after)
        }
    };
    match result {
        Ok(text) => {
            let _ = std::fs::remove_file(layout.pending_path());
            let _ = std::fs::remove_file(layout.journal_path());
            sync_dir(&layout.work);
            Ok(text)
        }
        // A failure after the journal was written: put the previous version back now (an interruption, a crash, is left for
        // `repair` or the next switch).
        Err(e) if e != INTERRUPTED && layout.interrupted() => {
            match recover_locked(layout, target) {
                Ok(_) => Err(format!("{e} (the previous version was put back)")),
                Err(r) => Err(format!(
                    "{e}; and putting the previous version back failed: {r}"
                )),
            }
        }
        Err(e) => Err(e),
    }
}

pub(super) fn write_journal(
    layout: &InstallLayout,
    action: Action,
    from: &str,
    to: &str,
    target: &str,
) -> Result<(), String> {
    let j = Journal {
        id: layout.id.clone(),
        action,
        bundle: layout.bundle_str(),
        target: target.into(),
        from: from.into(),
        to: to.into(),
    };
    write_json(&layout.journal_path(), &j)
}

pub(super) fn switch_update(
    layout: &InstallLayout,
    key: &str,
    target: &str,
    version: &str,
    installed: &Marker,
    stop_after: Option<usize>,
) -> Result<String, String> {
    let dir = layout.staging(version);
    plain_dir(&dir)?;
    // The signature and the rules, from the staged bytes (read once; what is parsed is what was verified).
    let manifest = read_small(&dir.join("manifest.json"), MAX_MANIFEST)
        .map_err(|_| "The staged update is missing.".to_string())?;
    let sig = String::from_utf8_lossy(
        &read_small(&dir.join("manifest.json.minisig"), MAX_SIGNATURE)
            .map_err(|_| "The staged update has no signature.".to_string())?,
    )
    .into_owned();
    let m = verify_manifest(key, &manifest, &sig)?;
    check_manifest(&m, &installed.version, target)?;
    if m.version != version {
        return Err("The staged update isn't the version that was announced.".into());
    }
    for f in &m.files {
        if size_in(&dir, &f.name)? != f.size {
            return Err(format!("The staged {} has the wrong size.", f.name));
        }
    }
    make_backup(layout, installed)?;
    write_journal(layout, Action::Update, &installed.version, version, target)?;
    // Each file is hashed as it is copied into place (the check and the copy are one read), then the record moves last.
    for (i, f) in m.files.iter().enumerate() {
        if stop_after == Some(i) {
            return Err(INTERRUPTED.into());
        }
        put_verified(
            &dir,
            &layout.bundle,
            &f.name,
            &f.sha256,
            f.size,
            is_exe(&f.name),
        )?;
    }
    let files = m
        .files
        .iter()
        .map(|f| (f.name.clone(), f.sha256.clone()))
        .collect();
    write_marker(
        &layout.bundle,
        &Marker {
            version: m.version.clone(),
            target: m.target.clone(),
            files,
        },
    )?;
    let _ = std::fs::remove_dir_all(&dir);
    Ok(format!(
        "Updated from {} to {}.",
        installed.version, m.version
    ))
}

/// A verified copy of the installed bundle (every file hashed as copied and compared with the install's record), flushed,
/// moved into place as `previous`.
pub(super) fn make_backup(layout: &InstallLayout, installed: &Marker) -> Result<(), String> {
    let partial = layout.work.join("previous.partial");
    let _ = std::fs::remove_dir_all(&partial);
    private_dir(&partial, layout.work.parent().unwrap_or(&layout.work))?;
    for (name, sha) in &installed.files {
        let (got, _) = copy_hashed(&layout.bundle.join(name), &partial.join(name), is_exe(name))?;
        if &got != sha {
            let _ = std::fs::remove_dir_all(&partial);
            return Err(format!(
                "The installed {name} doesn't match the install's record: not updating (reinstall from a release bundle)."
            ));
        }
    }
    write_marker(&partial, installed)?;
    fsx::write_atomic(
        &partial.join("identity"),
        layout.id.as_bytes(),
        Mode::Private,
    )?;
    sync_dir(&partial);
    let _ = std::fs::remove_dir_all(layout.previous());
    std::fs::rename(&partial, layout.previous()).map_err(|e| e.to_string())?;
    sync_dir(&layout.work);
    Ok(())
}

/// The record of the version kept to go back to, from a backup folder of our own.
pub(super) fn previous_marker(layout: &InstallLayout) -> Result<Marker, String> {
    let prev =
        read_marker(&layout.previous()).ok_or("There is no previous version to go back to.")?;
    layout.backup_is_ours()?;
    Ok(prev)
}

/// The previous version may be gone back to only when it is older than the installed one and every file of it is intact.
/// Asked when a rollback is scheduled and again when it is carried out: what is pending on disk isn't trusted.
pub(super) fn check_previous(
    prev_dir: &Path,
    prev: &Marker,
    installed: &str,
) -> Result<(), String> {
    if version_of(&prev.version, "The previous version")?
        >= version_of(installed, "The installed version")?
    {
        return Err(
            "The previous version isn't older than the installed one: nothing to go back to."
                .into(),
        );
    }
    verify_inventory(prev_dir, prev)
        .map_err(|e| format!("The previous version is incomplete or damaged: {e}"))
}

/// Copies the backup over the bundle, each file verified, and writes its record last. `stop_after`: the tests' interruption.
pub(super) fn restore_backup(
    layout: &InstallLayout,
    prev: &Marker,
    stop_after: Option<usize>,
) -> Result<(), String> {
    let prev_dir = layout.previous();
    for (i, (name, sha)) in prev.files.iter().enumerate() {
        if stop_after == Some(i) {
            return Err(INTERRUPTED.into());
        }
        put_verified(
            &prev_dir,
            &layout.bundle,
            name,
            sha,
            size_in(&prev_dir, name)?,
            is_exe(name),
        )?;
    }
    write_marker(&layout.bundle, prev)
}

pub(super) fn switch_rollback(
    layout: &InstallLayout,
    installed: &Marker,
    version: &str,
    target: &str,
    stop_after: Option<usize>,
) -> Result<String, String> {
    let prev_dir = layout.previous();
    let prev = previous_marker(layout)?;
    if prev.version != version || prev.target != target {
        return Err("The previous bundle isn't the one that was scheduled.".into());
    }
    check_previous(&prev_dir, &prev, &installed.version)?;
    write_journal(
        layout,
        Action::Rollback,
        &installed.version,
        &prev.version,
        target,
    )?;
    restore_backup(layout, &prev, stop_after)?;
    Ok(format!(
        "Went back from {} to {}.",
        installed.version, prev.version
    ))
}

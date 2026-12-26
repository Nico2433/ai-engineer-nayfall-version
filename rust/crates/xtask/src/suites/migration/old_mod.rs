//! The old release's mod taken from git, made able to run beside the new one.
use super::*;

/// The old release's `mod/` folder, taken from git once and kept under `<cache>/<commit id>/mod`. The reference is resolved to a
/// commit id first (`git rev-parse --verify <ref>^{commit}`), so what names the cache is 40 hex digits and never the reference's own
/// text (no dots, no slashes). The archive is extracted into a directory made exclusively inside the cache and published by one
/// rename only after it checked out; nothing that already exists is ever removed (only the temporary directory this call made).
pub fn old_mod_dir(top: &Path, cache: &Path, reference: &str) -> R<PathBuf> {
    if reference.is_empty()
        || reference.starts_with('-')
        || !reference
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "._/-".contains(c))
    {
        return Err(format!("OLD_REF {reference:?} isn't a plain git reference"));
    }
    let resolved = std::process::Command::new("git")
        .args([
            "rev-parse",
            "--verify",
            "--quiet",
            "--end-of-options",
            &format!("{reference}^{{commit}}"),
        ])
        .current_dir(top)
        .output()
        .map_err(|e| format!("git rev-parse: {e}"))?;
    let id = String::from_utf8_lossy(&resolved.stdout).trim().to_string();
    if !resolved.status.success() || id.len() != 40 || !id.chars().all(|c| c.is_ascii_hexdigit()) {
        return Err(format!(
            "OLD_REF {reference:?} isn't a commit of this repository"
        ));
    }
    let published = cache.join(&id);
    if published.join("mod").join("info.json").exists() {
        return finish_old_mod(&published, reference, &id);
    }
    let temp = exclusive_dir(cache, ".extracting")?;
    let extracted = extract_mod(top, &id, &temp).and_then(|_| {
        if temp.join("mod").join("info.json").exists() {
            // (Renamed here, not after publishing: another run of this tree may be copying the published mod.)
            adopt_current_name(&temp.join("mod"))
        } else {
            Err(format!("{id} has no mod/info.json"))
        }
    });
    if let Err(e) = extracted {
        let _ = remove_scratch(&temp); // (our own directory, made a moment ago)
        return Err(e);
    }
    match std::fs::rename(&temp, &published) {
        Ok(()) => {}
        // Someone published the same commit first: theirs is as good, ours goes.
        Err(_) if published.join("mod").join("info.json").exists() => {
            let _ = remove_scratch(&temp);
        }
        Err(e) => {
            let _ = remove_scratch(&temp);
            return Err(format!("publishing {}: {e}", published.display()));
        }
    }
    finish_old_mod(&published, reference, &id)
}

pub(super) fn extract_mod(top: &Path, id: &str, into: &Path) -> R<()> {
    let mut git = std::process::Command::new("git")
        .args(["archive", id, "mod"])
        .current_dir(top)
        .stdout(std::process::Stdio::piped())
        .spawn()
        .map_err(|e| format!("git archive: {e}"))?;
    let tar = std::process::Command::new("tar")
        .arg("-x")
        .arg("-C")
        .arg(into)
        .stdin(git.stdout.take().expect("piped"))
        .status()
        .map_err(|e| format!("tar: {e}"))?;
    let archived = git.wait().map_err(|e| e.to_string())?;
    if archived.success() && tar.success() {
        Ok(())
    } else {
        Err(format!(
            "couldn't extract mod/ of {id} (git archive {archived}, tar {tar})"
        ))
    }
}

pub(super) fn finish_old_mod(published: &Path, reference: &str, id: &str) -> R<PathBuf> {
    let mod_dir = published.join("mod");
    adopt_current_name(&mod_dir)?;
    let info: Value = serde_json::from_str(
        &std::fs::read_to_string(mod_dir.join("info.json")).map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())?;
    println!(
        "old mod {reference} ({}): version {}",
        &id[..10],
        info["version"]
    );
    Ok(mod_dir)
}

/// An old ref from before the rename (info.json name `ai-engineer`) is made loadable as the current mod: its info.json `name` and
/// `title` become the current ones and every `__ai-engineer__` path in its Lua files becomes `__ai-engineer-nayfall__`, so the save
/// it makes loads under the same mod name and exercises the migration. Idempotent (a ref already named so is left alone).
pub(super) fn adopt_current_name(mod_dir: &Path) -> R<()> {
    let current: Value = serde_json::from_str(
        &std::fs::read_to_string(root().join("mod/info.json")).map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())?;
    let info_path = mod_dir.join("info.json");
    let mut info: Value =
        serde_json::from_str(&std::fs::read_to_string(&info_path).map_err(|e| e.to_string())?)
            .map_err(|e| e.to_string())?;
    if info["name"] == current["name"] {
        return Ok(());
    }
    info["name"] = current["name"].clone();
    info["title"] = current["title"].clone();
    std::fs::write(
        &info_path,
        serde_json::to_string_pretty(&info).map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())?;
    let (from, to) = ("__ai-engineer__", "__ai-engineer-nayfall__");
    let mut stack = vec![mod_dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        for e in std::fs::read_dir(&d).map_err(|e| e.to_string())?.flatten() {
            let p = e.path();
            if p.is_dir() {
                stack.push(p);
            } else if p.extension().is_some_and(|x| x == "lua") {
                let text = std::fs::read_to_string(&p).map_err(|e| e.to_string())?;
                if text.contains(from) {
                    std::fs::write(&p, text.replace(from, to)).map_err(|e| e.to_string())?;
                }
            }
        }
    }
    Ok(())
}

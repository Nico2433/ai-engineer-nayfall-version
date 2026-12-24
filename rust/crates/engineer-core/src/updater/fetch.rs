//! Downloading a release and staging it.
use super::*;

/// What it takes to fetch a URL (the real one follows GitHub's own redirects by hand; tests answer from memory).
#[allow(async_fn_in_trait)]
pub trait Fetcher {
    async fn get(&self, url: &str, max: u64) -> Result<Vec<u8>, String>;
}

pub(crate) fn asset_url(release: &Value, name: &str, repo: &str) -> Result<String, String> {
    let url = release["assets"]
        .as_array()
        .and_then(|a| a.iter().find(|x| x["name"] == name))
        .and_then(|x| x["browser_download_url"].as_str())
        .ok_or_else(|| format!("The release has no {name}."))?;
    let prefix = format!("https://github.com/{repo}/releases/download/");
    if !url.starts_with(&prefix) {
        return Err(format!(
            "The release's {name} isn't hosted where this app looks for updates."
        ));
    }
    Ok(url.to_string())
}

pub fn manifest_asset(target: &str) -> String {
    format!("manifest-{target}.json")
}

/// Downloads, verifies and stages the update a release offers, and marks it to be installed when the app exits.
pub async fn stage<F: Fetcher>(
    fetcher: &F,
    public_key: &str,
    release: &Value,
    repo: &str,
    layout: &InstallLayout,
    current: &str,
    target: &str,
) -> Result<String, String> {
    if release["draft"] == true || release["prerelease"] == true {
        return Err("The latest release is a draft or pre-release: not installing it.".into());
    }
    layout.verify()?;
    let _lock = TxLock::take(&layout.work)?;
    let installed = layout
        .installed()
        .ok_or("This copy has no valid bundle record (bundle.json): it doesn't update itself.")?;
    if installed.target != target || installed.version != current {
        return Err(
            "The bundle's record doesn't match the program that is running: not updating.".into(),
        );
    }
    let name = manifest_asset(target);
    if asset_url(release, &name, repo).is_err() {
        // A release carries one program file per system: its updates are that file, saved beside the running one (updater_appimage.rs).
        let file = if target.contains("windows") {
            "AI-Engineer-<version>-windows.exe"
        } else {
            "AI-Engineer-<version>-x86_64.AppImage"
        };
        return Err(format!(
            "This is a folder install, and releases have one program file now: download the new {file} from the release page."
        ));
    }
    let manifest = fetcher
        .get(&asset_url(release, &name, repo)?, MAX_MANIFEST)
        .await?;
    let sig = fetcher
        .get(
            &asset_url(release, &format!("{name}.minisig"), repo)?,
            MAX_SIGNATURE,
        )
        .await?;
    let m = verify_manifest(public_key, &manifest, &String::from_utf8_lossy(&sig))?;
    check_manifest(&m, current, target)?;
    let tag = release["tag_name"]
        .as_str()
        .map(|t| t.trim_start_matches('v'))
        .and_then(strict_version);
    if tag != strict_version(&m.version) {
        return Err("The release's tag and the signed manifest disagree about the version.".into());
    }
    let staging = layout.work.join("staging");
    let dir = layout.staging(&m.version);
    let partial = staging.join(format!("{}.partial", m.version));
    let _ = std::fs::remove_dir_all(&partial);
    let _ = std::fs::remove_dir_all(&dir);
    private_dir(&partial, layout.work.parent().unwrap_or(&layout.work))?;
    let result = async {
        for f in &m.files {
            let bytes = fetcher
                .get(&asset_url(release, &f.asset, repo)?, f.size)
                .await?;
            check_file(f, &bytes)?;
            fsx::write_atomic(
                &partial.join(&f.name),
                &bytes,
                Mode::private(is_exe(&f.name)),
            )?;
        }
        fsx::write_atomic(&partial.join("manifest.json"), &manifest, Mode::Private)?;
        fsx::write_atomic(&partial.join("manifest.json.minisig"), &sig, Mode::Private)?;
        std::fs::rename(&partial, &dir).map_err(|e| e.to_string())?;
        sync_dir(&staging);
        Ok::<(), String>(())
    }
    .await;
    if let Err(e) = result {
        let _ = std::fs::remove_dir_all(&partial);
        return Err(e);
    }
    let pending = Pending {
        id: layout.id.clone(),
        action: Action::Update,
        version: m.version.clone(),
        bundle: layout.bundle_str(),
        target: target.into(),
        from: installed.version,
    };
    write_json(&layout.pending_path(), &pending)?;
    Ok(m.version)
}

pub(super) fn check_file(f: &FileEntry, bytes: &[u8]) -> Result<(), String> {
    if bytes.len() as u64 != f.size {
        return Err(format!("{} has the wrong size: not installing.", f.name));
    }
    if sha256_hex(bytes) != f.sha256 {
        return Err(format!(
            "{} doesn't match its checksum (it was changed or damaged): not installing.",
            f.name
        ));
    }
    Ok(())
}

/// Redirects of a release asset go to GitHub's release-asset hosts and nowhere else.
pub fn allowed_redirect_host(host: &str) -> bool {
    matches!(
        host,
        "objects.githubusercontent.com" | "release-assets.githubusercontent.com"
    )
}

/// The real fetcher: HTTPS only, the release's own address first, redirects followed by hand (at most 4) only to the
/// release-asset hosts, size capped.
pub struct HttpFetcher;

impl Fetcher for HttpFetcher {
    async fn get(&self, url: &str, max: u64) -> Result<Vec<u8>, String> {
        use futures_util::StreamExt;
        let mut url = url.to_string();
        for hop in 0..5 {
            let parsed =
                url::Url::parse(&url).map_err(|_| "A download address isn't valid.".to_string())?;
            let host_ok = parsed.host_str().is_some_and(|h| {
                if hop == 0 {
                    h == "github.com"
                } else {
                    allowed_redirect_host(h)
                }
            });
            if parsed.scheme() != "https"
                || !host_ok
                || parsed.username() != ""
                || parsed.password().is_some()
            {
                return Err(
                    "A download points somewhere other than GitHub's release hosts: refused."
                        .into(),
                );
            }
            let response = crate::http::no_redirect_client()
                .get(parsed)
                .header("user-agent", "ai-engineer-updater")
                .timeout(std::time::Duration::from_secs(600))
                .send()
                .await
                .map_err(|e| e.without_url().to_string())?;
            if response.status().is_redirection() {
                let next = response
                    .headers()
                    .get("location")
                    .and_then(|v| v.to_str().ok())
                    .ok_or("A redirect has no destination.")?;
                url = url::Url::parse(&url)
                    .and_then(|b| b.join(next))
                    .map_err(|_| "A redirect has an invalid destination.".to_string())?
                    .to_string();
                continue;
            }
            if !response.status().is_success() {
                return Err(format!(
                    "The download answered {}.",
                    response.status().as_u16()
                ));
            }
            if response.content_length().is_some_and(|n| n > max) {
                return Err("A download is bigger than the manifest says: refused.".into());
            }
            let mut body = Vec::new();
            let mut stream = response.bytes_stream();
            while let Some(chunk) = stream.next().await {
                let chunk = chunk.map_err(|e| e.without_url().to_string())?;
                if body.len() as u64 + chunk.len() as u64 > max {
                    return Err("A download is bigger than the manifest says: refused.".into());
                }
                body.extend_from_slice(&chunk);
            }
            return Ok(body);
        }
        Err("Too many redirects.".into())
    }
}

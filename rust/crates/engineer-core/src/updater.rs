//! What the one-file updater (updater_appimage.rs) needs of a release: the key its signature is checked with, the download,
//! and the form of a version. Key rotation: docs/release.md.
use serde_json::Value;

/// The owner's minisign public key (the base64 line of the `.pub` file). A fork puts its own here, or empties it: with an
/// empty key every update is refused.
pub const UPDATE_PUBLIC_KEY: &str = "RWRtE3jO9wbvtD72RNbDuwLMZkK564ihzx8wzVLbg9he5wOVBBv1Pyro";

pub(crate) const MAX_SIGNATURE: u64 = 4 * 1024;
pub(crate) const MAX_FILE: u64 = 300 * 1024 * 1024;

pub fn current_target() -> &'static str {
    if cfg!(all(windows, target_arch = "x86_64")) {
        "x86_64-pc-windows-gnu"
    } else if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
        "x86_64-unknown-linux-gnu"
    } else {
        "unsupported"
    }
}

/// `x.y.z`, digits only, no leading zeros, no `v`, no suffix: the only form an update version may take (it becomes part of a file's name).
pub fn strict_version(text: &str) -> Option<[u64; 3]> {
    let mut parts = text.split('.');
    let mut v = [0u64; 3];
    for slot in &mut v {
        let p = parts.next()?;
        if p.is_empty()
            || p.len() > 9
            || !p.bytes().all(|b| b.is_ascii_digit())
            || (p.len() > 1 && p.starts_with('0'))
        {
            return None;
        }
        *slot = p.parse().ok()?;
    }
    parts.next().is_none().then_some(v)
}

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
                return Err("A download is bigger than allowed: refused.".into());
            }
            let mut body = Vec::new();
            let mut stream = response.bytes_stream();
            while let Some(chunk) = stream.next().await {
                let chunk = chunk.map_err(|e| e.without_url().to_string())?;
                if body.len() as u64 + chunk.len() as u64 > max {
                    return Err("A download is bigger than allowed: refused.".into());
                }
                body.extend_from_slice(&chunk);
            }
            return Ok(body);
        }
        Err("Too many redirects.".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_version_is_x_y_z_and_nothing_else_because_it_becomes_part_of_a_file_name() {
        for good in ["0.2.20", "10.0.1", "0.0.0"] {
            assert!(strict_version(good).is_some(), "{good}");
        }
        for bad in [
            "v0.2.20",
            "0.2.20-evil",
            "0.2.20+1",
            "0.2",
            "0.2.20.1",
            "01.2.3",
            "0.2.20/../x",
            "../0.2.1",
            "0.2.",
            "",
            "0.2.-1",
            " 0.2.20",
            "0.2.20\n",
        ] {
            assert!(strict_version(bad).is_none(), "{bad:?}");
        }
    }

    #[test]
    fn redirects_of_a_release_asset_go_only_to_the_release_asset_hosts() {
        assert!(allowed_redirect_host("objects.githubusercontent.com"));
        assert!(allowed_redirect_host(
            "release-assets.githubusercontent.com"
        ));
        for bad in [
            "raw.githubusercontent.com",
            "evil.githubusercontent.com",
            "githubusercontent.com",
            "github.com",
            "objects.githubusercontent.com.evil.example",
            "gist.githubusercontent.com",
        ] {
            assert!(!allowed_redirect_host(bad), "{bad}");
        }
    }
}

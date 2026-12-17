//! Updates, read-only for now: whether GitHub has a newer release of this repository than the running version. Nothing
//! is downloaded or installed here; the updater (signed manifest, staged install, rollback) comes in milestone 7, and
//! `apply` says so. Both front ends use this.
use serde_json::Value;
use std::cmp::Ordering;

/// The GitHub repository whose releases are looked at: this fork (the repository's `origin`).
pub const UPDATE_REPO: &str = "Nico2433/ai-engineer-nayfall-version";

pub fn releases_url(repo: &str) -> String {
    format!("https://api.github.com/repos/{repo}/releases/latest")
}

/// `1.2.3` or `v1.2.3` (a pre-release or build suffix is ignored) as numbers.
pub fn parse_version(text: &str) -> Option<[u64; 3]> {
    let t = text.trim().trim_start_matches(['v', 'V']);
    let core = t.split(['-', '+']).next()?;
    let mut parts = core.split('.');
    let v = [
        parts.next()?.parse().ok()?,
        parts.next()?.parse().ok()?,
        parts.next()?.parse().ok()?,
    ];
    parts.next().is_none().then_some(v)
}

#[derive(Clone, Debug, PartialEq)]
pub struct UpdateInfo {
    pub current: String,
    pub latest: String,
    pub newer: bool,
    pub url: String,
    pub prerelease: bool,
}

/// What a GitHub "latest release" answer says about `current`. A draft or pre-release is never offered; an answer without
/// a readable version is an error, not "up to date".
pub fn check(release: &Value, current: &str) -> Result<UpdateInfo, String> {
    let tag = release["tag_name"]
        .as_str()
        .ok_or("GitHub's answer has no release tag.")?;
    let latest = parse_version(tag).ok_or_else(|| {
        format!(
            "The latest release's tag \"{}\" isn't a version.",
            tag.chars().take(40).collect::<String>()
        )
    })?;
    let mine = parse_version(current)
        .ok_or_else(|| format!("This app's version \"{current}\" isn't a version."))?;
    let draft_or_pre = release["draft"] == true || release["prerelease"] == true;
    let url = release["html_url"]
        .as_str()
        .filter(|u| u.starts_with("https://github.com/"))
        .unwrap_or("")
        .to_string();
    Ok(UpdateInfo {
        current: current.into(),
        latest: format!("{}.{}.{}", latest[0], latest[1], latest[2]),
        newer: !draft_or_pre && latest.cmp(&mine) == Ordering::Greater,
        url,
        prerelease: draft_or_pre,
    })
}

/// A repository name that can go in the URL: `owner/name`, letters, digits, `.`, `_`, `-`.
pub fn valid_repo(repo: &str) -> bool {
    let ok = |s: &str| {
        s.chars().next().is_some_and(|c| c.is_ascii_alphanumeric())
            && s.len() <= 100
            && s.chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
    };
    repo.split_once('/')
        .is_some_and(|(a, b)| ok(a) && ok(b) && !b.contains('/'))
}

/// Asks GitHub for the latest release (one GET, nothing else sent, no redirect followed).
pub async fn fetch_latest(repo: &str) -> Result<Value, String> {
    if !valid_repo(repo) {
        return Err("The update repository isn't a GitHub owner/name.".into());
    }
    let response = crate::http::no_redirect_client()
        .get(releases_url(repo))
        .header("accept", "application/vnd.github+json")
        .header("user-agent", "ai-engineer-update-check")
        .timeout(std::time::Duration::from_secs(15))
        .send()
        .await
        .map_err(|e| e.without_url().to_string())?;
    if !response.status().is_success() {
        return Err(format!("GitHub answered {}.", response.status().as_u16()));
    }
    response.json::<Value>().await.map_err(|e| e.to_string())
}

/// What `update apply` says until the updater exists.
pub fn apply_message(info: Option<&UpdateInfo>) -> String {
    let at = info
        .filter(|i| !i.url.is_empty())
        .map(|i| {
            format!(
                " Download {} from {} and replace the app by hand.",
                i.latest, i.url
            )
        })
        .unwrap_or_default();
    format!(
        "Installing updates from the app isn't built yet (the signed updater comes with the packaging milestone).{at}"
    )
}

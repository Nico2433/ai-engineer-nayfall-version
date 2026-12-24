//! Looking for, downloading and describing updates.
use super::*;

impl Worker {
    /// What the updater knows, for Settings.
    pub(super) fn push_self_update(&self) {
        let mut su = self.su.borrow_mut();
        su.off = if updater_appimage::running_single_file().is_none() {
            Some(updating::NOT_SINGLE.to_string())
        } else {
            updater::UPDATE_PUBLIC_KEY
                .trim()
                .is_empty()
                .then(|| updating::NO_KEY.to_string())
        };
        self.send(Update::SelfUpdate(su.clone()));
    }

    /// Looks at GitHub; with the policy on auto it also downloads what it finds (it installs when the app is quit).
    pub(super) async fn check_updates(self: &Rc<Self>, auto: bool) {
        let policy = load_app_settings(&self.opts).updates;
        if policy == UpdatePolicy::Off {
            if !auto {
                self.send(Update::Release(
                    "Updates are off: nothing is looked up.".into(),
                ));
            }
            return;
        }
        let busy = (!auto).then(|| self.busy("Checking for updates"));
        let looked = match updates::fetch_latest(updates::UPDATE_REPO).await {
            Ok(r) => updating::newer(&r).map(|i| (r, i)),
            Err(e) => Err(e),
        };
        let text = match looked {
            Ok((release, Some(i))) => {
                self.su.borrow_mut().available = Some(i.latest.clone());
                if policy == UpdatePolicy::Auto {
                    match self.stage(&release).await {
                        Ok(v) => staged_text(&v),
                        Err(e) => format!(
                            "Version {} is available. It can't be installed from here: {e}",
                            i.latest
                        ),
                    }
                } else {
                    format!("Version {} is available: {}", i.latest, i.url)
                }
            }
            Ok((_, None)) => {
                self.su.borrow_mut().available = None;
                format!("Up to date ({}).", engineer_core::VERSION)
            }
            Err(e) => format!("Couldn't check for updates: {e}"),
        };
        drop(busy);
        self.send(Update::Release(text));
        self.push_self_update();
    }

    pub(super) async fn stage(&self, release: &serde_json::Value) -> Result<String, String> {
        let Some((running, kind)) = updater_appimage::running_single_file() else {
            return Err(updating::NOT_SINGLE.into());
        };
        let (v, path) = updater_appimage::install_single(
            kind,
            &updater::HttpFetcher,
            updater::UPDATE_PUBLIC_KEY,
            release,
            updates::UPDATE_REPO,
            &running,
            engineer_core::VERSION,
        )
        .await?;
        self.su.borrow_mut().restart = Some(path);
        Ok(v)
    }

    /// The "Install update" button: download and check the latest release now.
    pub(super) async fn install_update(self: &Rc<Self>) {
        let busy = self.busy("Downloading the update");
        let r = match updates::fetch_latest(updates::UPDATE_REPO).await {
            Ok(release) => self.stage(&release).await,
            Err(e) => Err(format!("Couldn't check for updates: {e}")),
        };
        drop(busy);
        self.notice(r.map(|v| staged_text(&v)));
        self.push_self_update();
    }
}

/// What to tell after an update was downloaded and checked (it is saved beside the running file).
pub(super) fn staged_text(v: &str) -> String {
    let noun = updater_appimage::running_single_file().map_or("program", |(_, kind)| kind.noun());
    format!(
        "Version {v} is downloaded, signature-checked and saved next to this {noun} (the old file stays). Restart to use it."
    )
}

//! Looking for, downloading and describing updates.
use super::*;

impl Worker {
    /// What the updater knows, for Settings.
    pub(super) fn push_self_update(&self) {
        let layout = updating::layout(&self.opts);
        let mut su = self.su.borrow_mut();
        if updater_appimage::running_single_file().is_some() {
            // A one-file install (AppImage, Windows .exe) updates by saving the new file next to itself; there is no staged bundle or rollback.
            su.off = updater::UPDATE_PUBLIC_KEY
                .trim()
                .is_empty()
                .then(|| updating::NO_KEY.to_string());
            su.previous = None;
            su.staged = None;
            self.send(Update::SelfUpdate(su.clone()));
            return;
        }
        match &layout {
            Err(why) => {
                su.off = Some(why.clone());
                su.previous = None;
                su.staged = None;
            }
            Ok(l) => {
                su.off = updater::UPDATE_PUBLIC_KEY
                    .trim()
                    .is_empty()
                    .then(|| updating::NO_KEY.to_string());
                su.previous = l.previous_version();
                su.staged = l.pending().map(|p| {
                    let what = match p.action {
                        updater::Action::Update => "update",
                        updater::Action::Rollback => "rollback",
                    };
                    format!("{what} {}", p.version)
                });
                su.interrupted = l.interrupted();
            }
        }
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
        if !auto {
            self.send(Update::Busy(Some("Checking for updates".into())));
        }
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
        if !auto {
            self.send(Update::Busy(None));
        }
        self.send(Update::Release(text));
        self.push_self_update();
    }

    pub(super) async fn stage(&self, release: &serde_json::Value) -> Result<String, String> {
        if let Some((running, kind)) = updater_appimage::running_single_file() {
            // Already downloaded and saved for this very version: don't fetch it again.
            let tag = release["tag_name"]
                .as_str()
                .map(|t| t.trim_start_matches('v'));
            if let (Some(v), Some(saved)) = (tag, self.su.borrow().restart.clone())
                && saved.is_file()
                && saved.file_name().and_then(|n| n.to_str()) == Some(kind.asset(v).as_str())
            {
                return Ok(v.to_string());
            }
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
            return Ok(v);
        }
        let layout = updating::layout(&self.opts)?;
        updating::stage_release(
            &updater::HttpFetcher,
            &layout,
            updater::UPDATE_PUBLIC_KEY,
            release,
            updater::current_target(),
        )
        .await
    }

    /// The "Install update" button: download and check the latest release now.
    pub(super) async fn install_update(self: &Rc<Self>) {
        self.send(Update::Busy(Some("Downloading the update".into())));
        let r = match updates::fetch_latest(updates::UPDATE_REPO).await {
            Ok(release) => self.stage(&release).await,
            Err(e) => Err(format!("Couldn't check for updates: {e}")),
        };
        self.send(Update::Busy(None));
        self.notice(r.map(|v| staged_text(&v)));
        self.push_self_update();
    }
}

/// What to tell after an update was downloaded and checked (a bundle installs on quit; an AppImage is saved beside the old one).
pub(super) fn staged_text(v: &str) -> String {
    if let Some((_, kind)) = updater_appimage::running_single_file() {
        format!(
            "Version {v} is downloaded, signature-checked and saved next to this {} (the old file stays). Restart to use it.",
            kind.noun()
        )
    } else {
        format!(
            "Version {v} is downloaded and checked: it is installed when you quit the app. The version you have now is kept."
        )
    }
}

//! OpenCode as the window shows and signs in to it.
use super::*;
use ai_engineer::opencode as oc;

/// How often, and for how long, the window looks for the end of an OpenCode terminal sign-in.
pub(super) const OPENCODE_POLL_EVERY: Duration = Duration::from_secs(5);

pub(super) const OPENCODE_POLL_FOR: Duration = Duration::from_secs(5 * 60);

/// Looks (one look at a time, `every` apart) until `changed` says the value is new, or `limit` has passed in all (reads
/// included): the value that changed, or None.
pub(super) async fn poll_until<T>(
    mut read: impl AsyncFnMut() -> T,
    changed: impl Fn(&T) -> bool,
    every: Duration,
    limit: Duration,
) -> Option<T> {
    tokio::time::timeout(limit, async {
        loop {
            tokio::time::sleep(every).await;
            let v = read().await;
            if changed(&v) {
                return v;
            }
        }
    })
    .await
    .ok()
}

/// Where OpenCode is and its home in the app's folder.
pub(super) fn find_opencode(opts: &ConfigOptions) -> Result<(String, oc::Home), String> {
    let path = oc::find(opts.cli_path.as_deref()).ok_or("OpenCode isn't installed.")?;
    Ok((path, oc::home(oc::root_of(opts).as_deref())?))
}

/// OpenCode as the window shows it: installed, and the providers signed in to in its own home.
pub(super) fn read_opencode(opts: &ConfigOptions) -> OpenCodeInfo {
    if oc::find(opts.cli_path.as_deref()).is_none() {
        return OpenCodeInfo::default();
    }
    OpenCodeInfo {
        installed: true,
        signed: find_opencode(opts)
            .map(|(path, h)| oc::signed_in(&path, &h))
            .unwrap_or_default(),
        has_terminal: oc::has_terminal(),
        integrations: vec![],
    }
}

impl Worker {
    /// A change of what OpenCode is signed in to, made by its private server and noted for the app's other programs.
    pub(super) async fn opencode_sign(
        self: &Rc<Self>,
        doing: &str,
        done: String,
        change: impl FnOnce(&str, &oc::Home) -> Result<(), String> + Send + 'static,
    ) {
        let result = {
            let _busy = self.busy(doing);
            self.off_thread(move |opts| {
                let (path, home) = find_opencode(opts)?;
                change(&path, &home)?;
                Ok(match oc::touch_signin(oc::root_of(opts).as_deref()) {
                    Ok(()) => done,
                    Err(why) => format!("{done} {why}"),
                })
            })
            .await
        };
        self.notice(result);
        self.refresh_models();
    }

    /// OpenCode's own sign-in or sign-out in a terminal (interactive; its home is the app's, not the owner's), then a look every
    /// few seconds until what is signed in changes, so the provider picker follows.
    pub(super) async fn opencode_terminal(self: &Rc<Self>, verb: &'static str) {
        let opened = self
            .off_thread(move |opts| {
                let (path, home) = find_opencode(opts)?;
                let before = oc::signed_in(&path, &home);
                Ok((oc::open_terminal(&path, &home, &["auth", verb])?, before))
            })
            .await;
        let (term, before) = match opened {
            Ok(o) => o,
            Err(e) => return self.notice(Err(e)),
        };
        self.notice(Ok(format!(
            "A terminal ({term}) opened for OpenCode's own {}. It is for the app only; your own OpenCode is not changed.",
            if verb == "login" { "sign-in" } else { "sign-out" }
        )));
        // One look at a time, ending five minutes after the terminal opened; a new sign-in replaces it.
        if let Some(old) = self.oc_poll.borrow_mut().take() {
            old.abort();
        }
        let me = self.clone();
        *self.oc_poll.borrow_mut() = Some(tokio::task::spawn_local(async move {
            let changed = poll_until(
                async || me.off_thread(|o| Ok(read_opencode(o).signed)).await.ok(),
                |now| now.as_ref().is_some_and(|n| *n != before),
                OPENCODE_POLL_EVERY,
                OPENCODE_POLL_FOR,
            )
            .await;
            if changed.is_some() {
                if let Err(why) = oc::touch_signin(oc::root_of(&me.opts).as_deref()) {
                    me.notice(Err(why));
                }
                me.refresh_models();
            }
        }));
    }
}

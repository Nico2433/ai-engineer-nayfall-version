//! OpenCode as the window shows and signs in to it.
use super::*;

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

/// OpenCode as the window shows it: installed, and the providers signed in to in its own home.
pub(super) fn read_opencode() -> OpenCodeInfo {
    use ai_engineer::opencode as oc;
    let Some(path) = oc::find(None) else {
        return OpenCodeInfo::default();
    };
    OpenCodeInfo {
        installed: true,
        signed: oc::home(None)
            .map(|h| oc::signed_in(&path, &h))
            .unwrap_or_default(),
        has_terminal: oc::has_terminal(),
        integrations: vec![],
    }
}

impl Worker {
    /// OpenCode's own sign-in or sign-out in a terminal (interactive; its home is the app's, not the owner's), then a look every
    /// few seconds until what is signed in changes, so the provider picker follows.
    pub(super) fn opencode_terminal(self: &Rc<Self>, verb: &'static str) {
        use ai_engineer::opencode as oc;
        let Some(path) = oc::find(None) else {
            return self.notice(Err("OpenCode isn't installed.".into()));
        };
        let home = match oc::home(None) {
            Ok(h) => h,
            Err(e) => return self.notice(Err(e)),
        };
        let before = oc::signed_in(&path, &home);
        match oc::open_terminal(&path, &home, &["auth", verb]) {
            Err(e) => self.notice(Err(e)),
            Ok(term) => {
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
                        async || {
                            tokio::task::spawn_blocking(read_opencode)
                                .await
                                .map(|i| i.signed)
                                .ok()
                        },
                        |now| now.as_ref().is_some_and(|n| *n != before),
                        OPENCODE_POLL_EVERY,
                        OPENCODE_POLL_FOR,
                    )
                    .await;
                    if changed.is_some() {
                        if let Err(why) = ai_engineer::opencode::touch_signin(None) {
                            me.notice(Err(why));
                        }
                        me.refresh_models();
                    }
                }));
            }
        }
    }
}

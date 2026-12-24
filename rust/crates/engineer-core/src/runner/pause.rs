//! The wait after a turn that failed: longer after each one, said once, ended by a player's message or a turn that works.
use super::friendly;
use super::*;
use crate::failure::{FailureKind, Front};
use std::time::Duration;
use tokio::time::Instant;

/// The first wait; each failure doubles it, up to the last.
pub const PAUSE_FIRST: Duration = Duration::from_secs(30);
pub const PAUSE_LAST: Duration = Duration::from_secs(30 * 60);

pub(super) struct Pause {
    until: Instant,
    failures: u32,
    /// What the player was told, so that the same trouble isn't said again.
    told: FailureKind,
    /// The turn may be answered later: it is asked again when the wait is over.
    again: bool,
}

/// "30 seconds", "4 minutes".
fn spoken(d: Duration) -> String {
    match d.as_secs() {
        s if s < 60 => format!("{s} seconds"),
        s if s < 120 => "a minute".into(),
        s => format!("{} minutes", s / 60),
    }
}

impl Runner {
    /// A turn failed: how long nothing starts by itself. The words for the player, when this trouble is news.
    pub(super) fn turn_failed(&self, error: &AgentError) -> Option<String> {
        let kind = error.kind();
        let again = kind.passes();
        let mut i = self.inner.borrow_mut();
        let failures = i.pause.as_ref().map_or(0, |p| p.failures);
        // A model that isn't there doesn't come back by itself: the turn waits for another model or a message.
        let gone = kind == FailureKind::Model;
        let wait = if gone {
            Duration::from_secs(365 * 24 * 60 * 60)
        } else {
            (PAUSE_FIRST * 2u32.pow(failures.min(10)))
                .min(PAUSE_LAST)
                .max(error.wait().unwrap_or_default())
        };
        let told = i.pause.as_ref().is_some_and(|p| p.told == kind);
        i.pause = Some(Pause {
            until: Instant::now() + wait,
            failures: failures + 1,
            told: kind,
            again,
        });
        // (The turn it takes to ask again isn't one the engineer chose to make.)
        i.auto_turns = i.auto_turns.max(1);
        if told {
            return None;
        }
        drop(i);
        let server = self
            .agent
            .plain_model()
            .and_then(|l| l.url)
            .map(|u| redact_url(&u));
        let model = (self.agent.plain_model())
            .and_then(|l| l.model)
            .unwrap_or_else(|| self.agent.config().model);
        let mut words = friendly(error, server.as_deref(), Some(&model), Front::current());
        if again && !gone {
            words.push_str(&format!(
                " I'll try again by myself in {}, then less and less often; write to me to try at once.",
                spoken(wait)
            ));
        }
        Some(words)
    }

    /// Whether turns wait because the last one failed.
    pub(super) fn paused(&self) -> bool {
        let i = self.inner.borrow();
        i.pause.as_ref().is_some_and(|p| Instant::now() < p.until)
    }

    /// Whether the wait is over and the turn it cut is still unanswered.
    pub(super) fn asks_again(&self) -> bool {
        let again = self.inner.borrow().pause.as_ref().is_some_and(|p| p.again);
        again && !self.paused() && self.agent.unfinished()
    }

    /// Another model answers from now on: nothing to wait for.
    pub(super) fn end_wait(&self) {
        if let Some(p) = &mut self.inner.borrow_mut().pause {
            p.until = Instant::now();
            p.failures = 0;
        }
    }
}

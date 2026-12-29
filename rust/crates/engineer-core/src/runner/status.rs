//! The status line the game shows, and what it says the engineer is at.
use super::*;

/// What the status line says the engineer is at.
#[derive(Clone, Copy)]
pub(super) enum Busy {
    No,
    Thinking,
    Working,
}

impl Runner {
    /// The chat window's status, with the estimated spend for this save (only Claude has a price here: no spend shown for others).
    pub(super) async fn set_status(&self, busy: Busy) -> Result<(), String> {
        let (base, busy) = match busy {
            Busy::No => ("", ""),
            Busy::Thinking => ("Thinking...", "thinking"),
            Busy::Working => ("Working...", "working"),
        };
        let spent = self.inner.borrow().spent;
        let text = if self.agent.plain_model().is_some() || self.agent.uses_cli() {
            base.to_string()
        } else if !base.is_empty() {
            format!("{base} · {}", dollars(spent))
        } else {
            format!("{} spent", dollars(spent))
        };
        if self.inner.borrow().last_status.as_deref() == Some(text.as_str()) {
            return Ok(());
        }
        self.inner.borrow_mut().last_status = Some(text.clone());
        if let Some(f) = &self.on_status {
            f(base);
        }
        let sent = self.game.status(&text, busy).await;
        if sent.is_err() {
            self.inner.borrow_mut().last_status = None;
        }
        sent
    }
}

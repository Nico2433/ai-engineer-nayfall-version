//! The effort a run is given: what is sent, what the CLI refuses, and the silence a long think is allowed.
use super::*;

impl CliDriver {
    /// The level this turn's run is given: decided each turn, as a CLI's list may have changed since.
    pub(super) fn effort(&self) -> Option<String> {
        if self.effort_refused.get() {
            return None;
        }
        let model = self.options.model.as_deref().unwrap_or("");
        let sent = crate::effort::decide(self.kind.as_str(), model, self.options.effort.as_deref());
        if sent.line != self.effort_said.replace(sent.line.clone())
            && let Some(line) = &sent.line
        {
            self.note(line);
        }
        sent.level
    }

    /// Whether `failure` is the CLI's refusal of the level it was sent: it is left out from now on, and said.
    pub(super) fn drop_refused_effort(&self, failure: &str) -> bool {
        let Some(level) = self.effort().filter(|_| crate::effort::refuses(failure)) else {
            return false;
        };
        self.effort_refused.set(true);
        let model = self.options.model.as_deref().unwrap_or("");
        self.note(&crate::effort::refused_line(model, &level));
        true
    }

    fn note(&self, line: &str) {
        if self.options.root.is_none() {
            crate::applog::append(&crate::config::ConfigOptions::default(), line);
        }
    }

    /// How long a run may show nothing before it is stopped. A level that thinks long is one the player chose, and no
    /// CLI says anything all through a think: it gets the whole turn's limit.
    pub fn silence_allowed(&self) -> Duration {
        if let Some(set) = self.options.silence {
            return set;
        }
        let usual = if self.options.local.is_some() {
            SILENCE_LOCAL
        } else {
            SILENCE
        };
        let model = self.options.model.as_deref().unwrap_or("");
        match self.effort() {
            Some(level) if crate::effort::runs_long(self.kind.as_str(), model, &level) => {
                usual.max(self.options.turn.unwrap_or(TURN))
            }
            _ => usual,
        }
    }
}

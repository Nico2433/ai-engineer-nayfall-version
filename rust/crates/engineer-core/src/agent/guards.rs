//! The refusals every backend's tool calls go through, and what they are decided on.
use super::*;

impl State {
    /// What the owner's words in `input` settle about later calls (lines of nobody, or of others, settle nothing).
    pub(super) fn heard(&mut self, input: &str) {
        if let Some(cancels) = owner_cancels(input) {
            self.owner_cancels = cancels;
        }
        if let Some(all) = owner_takes_all(input) {
            self.owner_takes_all = all;
        }
    }

    /// `take` with all=true empties a chest: its own text says only when the owner explicitly asked. Qwen3.5-9B emptied a
    /// chest of armors, capsules and ammo it had no use for. Refused unless the owner's latest words ask for everything.
    pub(super) fn refused_take_all(&self, name: &str, input: &Value) -> Option<&'static str> {
        (name == "take" && input["all"] == true && !self.owner_takes_all).then_some(
            "Your owner didn't ask you to take everything: name the items you need with item and count. To equip yourself, call defense arm: it takes what the plan uses by itself.",
        )
    }
}

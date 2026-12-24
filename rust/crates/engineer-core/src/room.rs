//! How much of a local model's context is left for the conversation (its reply's reserve, the instructions and the tools take the
//! rest), when that is too little for a turn to finish, and what the owner is told then.

/// Tokens one turn of a local model needs at least: its input with a look around (up to ~2,500), two more looks (up to
/// ~2,500 each: a newer replaces an older, but the older is sent until the turn is shortened) and about 1,000 for calls and
/// replies. With less room than this a turn can't finish.
pub const ROOM_TURN: i64 = 8000;

/// 6000 as "6,000".
pub fn thousands(n: i64) -> String {
    let digits = n.abs().to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    if n < 0 { format!("-{out}") } else { out }
}

/// Whether `room` tokens of a `context` are too few: under what one turn needs, or a fifth of the context.
pub fn is_small(room: i64, context: i64) -> bool {
    room < ROOM_TURN || room * 5 < context
}

/// "about 6,000 of 32,768 tokens", rounded to hundreds.
pub fn of_context(room: i64, context: i64) -> String {
    format!(
        "{} of {} tokens",
        thousands(room.max(0) / 100 * 100),
        thousands(context)
    )
}

/// The context that leaves two turns' room for the conversation with the same reserve, instructions and tools, in steps of 4,096.
pub fn wanted_context(room: i64, context: i64) -> i64 {
    (context - room + 2 * ROOM_TURN + 4095) / 4096 * 4096
}

/// The sentence appended to the one that ends a turn when the room is small.
pub fn hint(room: i64, context: i64) -> String {
    format!(
        " Only about {} are left for my conversation (my reply, instructions and tools take the rest): raising the context length (in Model & keys, and on the model's server) is what helps.",
        of_context(room, context)
    )
}

/// What the owner is told at start when the room is small (`settings`: where the context is set, or empty).
pub fn warning(room: i64, context: i64, think: bool, settings: &str) -> String {
    format!(
        "Only about {} are left for the conversation (its reply{}, my instructions and tools take the rest). The engineer will forget things and stop early. Raising the context length is what helps: run the model with more (llama-server -c {}, or Ollama's context length) and set the same \"context\" in Model & keys{}{}.",
        of_context(room, context),
        if think { " and thinking" } else { "" },
        wanted_context(room, context),
        if settings.is_empty() {
            String::new()
        } else {
            format!(" ({settings})")
        },
        if think {
            ", or set \"think\": false"
        } else {
            ""
        }
    )
}

/// Tokens the engineer's instructions and tools take of a model's context (measured on a live 32K model).
pub const INSTRUCTIONS: i64 = 18_600;

/// The most tokens a local model is asked to write in one reply: room for reasoning when it thinks.
pub fn local_output_tokens(context: i64, think: bool) -> i64 {
    8192.min(context * if think { 3 } else { 1 } / 8)
}

/// What a form says about a context the engineer needs more of than it has (under `LOCAL_CONTEXT`): the entry is accepted, and the
/// room it leaves is told as at start (estimated: the instructions and tools aren't built yet). None when it is enough.
pub fn form_warning(context: i64, think: bool) -> Option<String> {
    if context >= crate::config::LOCAL_CONTEXT {
        return None;
    }
    let room = context - local_output_tokens(context, think) - INSTRUCTIONS;
    Some(warning(room, context, think, ""))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_numbers_are_told_in_thousands_and_a_small_room_is_what_a_turn_cant_fit_or_a_fifth() {
        assert_eq!(thousands(6000), "6,000");
        assert_eq!(thousands(1234567), "1,234,567");
        assert_eq!(thousands(0), "0");
        assert!(is_small(6000, 32768) && is_small(7999, 262_144) && is_small(9000, 65536 * 2));
        assert!(!is_small(38_800, 65536) && !is_small(100_000, 131_072));
        assert_eq!(of_context(6049, 32768), "6,000 of 32,768 tokens");
        // 26,768 are the reserve, instructions and tools: two turns' room more.
        assert_eq!(wanted_context(6000, 32768), 45_056);
        assert!(
            hint(6000, 32768).contains("about 6,000 of 32,768 tokens are left for my conversation")
        );
        assert!(warning(6000, 32768, true, "config.json").contains("llama-server -c 45056"));
        // A form accepts a small context and says so with the same words; enough context says nothing.
        let said = form_warning(16384, false).expect("small");
        assert!(
            said.starts_with("Only about 0 of 16,384 tokens are left")
                && said.contains("Model & keys."),
            "{said}"
        );
        assert!(
            form_warning(24576, true)
                .unwrap()
                .contains("of 24,576 tokens")
        );
        assert_eq!(form_warning(32768, true), None);
    }
}

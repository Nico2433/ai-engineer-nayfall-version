//! The app's refusals of a tool call: what both the API loop and a CLI turn check, and every text they answer with.
use super::*;

/// How each refusal of the app's own begins: the summary doesn't list them as what the game refused (the mod has its own
/// "Not started: ..." and "You already have ..." errors, so these are the whole openings).
const OPENINGS: &[&str] = &[
    "Invalid input",
    "Unknown tool",
    "Stopped by your owner",
    "Your tool call was cut off",
    "No more tools",
    "Your turn is over",
    "Not started: you already started a job",
    "Not started: that was only",
    "Not saved: an order or a forget",
    "Cheats only work on your owner's requests, and the latest",
    "A guest has written here",
    "Your owner asked you to defend",
    "Your owner asked to automate",
    "Your owner asked for ",
    "Your owner didn't ask you to take",
    "That goal is what your owner asked for",
    "That goal was added moments ago",
    "You already called ",
    "You already tried exactly this",
    "You already sent exactly this",
];

pub(crate) fn is_refusal(text: &str) -> bool {
    OPENINGS.iter().any(|o| text.starts_with(o))
}

/// The calls a call really runs, itself first: the steps of a chain, a queued task, a chain in the queue. Every refusal of a call
/// goes over it.
pub(crate) fn calls_in<'a>(name: &'a str, input: &'a Value) -> Vec<(&'a str, &'a Value)> {
    let mut calls = vec![(name, input)];
    if name == "steps" {
        let steps = input["steps"].as_array().into_iter().flatten();
        calls.extend(steps.filter_map(|s| Some((s["action"].as_str()?, s))));
    } else if name == "queue"
        && let Some(tool) = input["tool"].as_str()
    {
        calls.extend(calls_in(tool, &input["args"]));
    }
    calls
}

const TAKE_ALL: &str = "Your owner didn't ask you to take everything: name the items you need with item and count. To equip yourself, call defense arm: it takes what the plan uses by itself.";
pub(crate) const STOPPED: &str = "Stopped by your owner before this ran.";
pub(crate) const CUT_OFF: &str = "Your tool call was cut off; try again with less text.";
pub(crate) const NO_MORE_TOOLS: &str = "No more tools this turn: answer your owner now, in words.";
pub(crate) const ONE_JOB_A_TURN: &str = "Not started: you already started a job in this turn, and only one runs at a time. Start this one after its job_done.";
pub(crate) const ONE_JOB_A_REPLY: &str = "Not started: you already started a job in this response, and only one runs at a time. Start this one after its job_done.";
pub(crate) const TURN_OVER: &str = "Your turn is over: a job is running. Tell your owner what you started, in a sentence, and stop.";
pub(crate) const GREETING_ONLY: &str =
    "Not started: that was only a greeting or thanks, not a request. Just reply briefly.";
pub(crate) const CHEATS_WITH_A_GUEST: &str =
    "A guest has written here: the owner has to ask for this themselves.";
pub(crate) const CHEATS_NOT_THE_OWNERS: &str = "Cheats only work on your owner's requests, and the latest request is from another player. Do it the normal way.";
pub(crate) const NOT_ASKED_TO_SAVE: &str = "Not saved: an order or a forget has to be asked for in somebody's message this turn, not made on your own. A fact you learned goes in action note.";
pub(crate) const DEFEND_BY_HAND: &str = "Your owner asked you to defend a place: call fortify with its x, y first (it plans the ring of turrets, loads them and puts walls in front; don't place turrets by hand).";

pub(crate) fn unknown_tool(name: &str) -> String {
    format!("Unknown tool {name}")
}

pub(crate) fn invalid_input(why: &str) -> String {
    format!("Invalid input: {why}")
}

/// Hand work refused while the owner asked for automation of `wanted`, to be reached through a goal with `with`.
pub(super) fn automate_by_hand(wanted: &str, with: &str, placing: bool) -> String {
    if placing {
        format!(
            "Your owner asked to automate {wanted}: call goal with {with} first (it researches, builds, places and feeds what {wanted} needs itself); don't build it by hand."
        )
    } else {
        format!(
            "Your owner asked to automate {wanted}: call goal with {with} first (it researches, builds and feeds what {wanted} needs itself); don't make it by hand."
        )
    }
}

pub(super) fn wanted_once(count: impl std::fmt::Display, wanted: &str) -> String {
    format!(
        "Your owner asked for {count} {wanted} once, not automation: make them and hand them over with give (or insert into a chest), item and count."
    )
}

pub(super) fn cancel_of_asked_goal(wanted: &str) -> String {
    format!(
        "That goal is what your owner asked for ({wanted}); goals take minutes. Check it with goal status instead of cancelling; cancel only if your owner asks or it's BLOCKED."
    )
}

pub(super) const CANCEL_OF_FRESH_GOAL: &str = "That goal was added moments ago and is still being planned and built; goals take minutes. Check it with goal status instead of cancelling; cancel only if your owner asks or it's BLOCKED.";

/// A local model's job that failed already, sent unchanged.
pub(super) fn already_sent(reason: &str) -> String {
    format!(
        "You already sent exactly this call and it failed: {reason}. Change the arguments (see the error) or do something else."
    )
}

/// A turn's calls that worked and failed, and how often one failed the same way: the repeat guards.
#[derive(Default)]
pub(super) struct Repeats {
    failed: HashMap<String, String>,
    failure_counts: HashMap<String, usize>,
    succeeded: HashMap<String, usize>,
}

impl Repeats {
    /// Why this call, sent before in the turn, isn't run again. (A job may be: it changes the game.)
    pub(super) fn refused(&self, name: &str, input: &Value, is_job: bool) -> Option<String> {
        let key = call_key(name, input);
        if !is_job && self.succeeded.get(&key).copied().unwrap_or(0) >= MAX_SAME_CALLS {
            return Some(format!(
                "You already called {name} with these arguments {MAX_SAME_CALLS} times this turn, and nothing has changed since: its result is above. Act on it (start a job, queue work) or reply to your owner."
            ));
        }
        self.failed.get(&key).map(|before| {
            format!(
                "You already tried exactly this and it failed: {before} Don't repeat it: try something different, or tell your owner what's blocking you."
            )
        })
    }

    /// Remembers a failure; what to add to its result once the tool keeps failing the same way.
    pub(super) fn failed(&mut self, name: &str, input: &Value, error: &str) -> Option<String> {
        self.failed.insert(call_key(name, input), error.to_string());
        failure_guard(&mut self.failure_counts, name, error)
    }

    pub(super) fn worked(&mut self, name: &str, input: &Value) {
        *self.succeeded.entry(call_key(name, input)).or_insert(0) += 1;
    }

    /// A stop changes what can work (a refusal for being busy): earlier failures are asked again.
    pub(super) fn stopped(&mut self) {
        self.failed.clear();
    }
}

/// A call as text with its object keys sorted, so the same arguments in another order are the same call.
pub(super) fn call_key(name: &str, input: &Value) -> String {
    fn sorted(v: &Value) -> Value {
        match v {
            Value::Array(a) => Value::Array(a.iter().map(sorted).collect()),
            Value::Object(o) => {
                let mut keys: Vec<&String> = o.keys().collect();
                keys.sort();
                Value::Object(
                    keys.iter()
                        .map(|k| ((*k).clone(), sorted(&o[*k])))
                        .collect(),
                )
            }
            other => other.clone(),
        }
    }
    format!("{name} {}", stringify_input(&sorted(input)))
}

impl Agent {
    /// Whether a guest has written in this conversation: in what is sent of it, what was said mid-turn, the summary a model
    /// switch kept or a request still unanswered. From then on anything the model does may be their words.
    pub fn guest_wrote(&self) -> bool {
        let (messages, spoken, _) = self.seen();
        let s = self.st.borrow();
        s.guest_open
            || spoken.iter().any(|m| guests_words(&m.text))
            || (s.handoff.iter()).any(|e| e.kind == "request" && e.text.starts_with("Player "))
            || (messages.iter().filter(|m| is_user(m)).flat_map(blocks_of))
                .any(|b| text_of(&b).is_some_and(guests_words))
    }
}

impl State {
    /// What the owner's words in `input` settle about later calls (lines of nobody, or of others, settle nothing).
    pub(super) fn heard(&mut self, input: &str) {
        self.guest_open |= guests_words(input);
        if let Some(cancels) = owner_cancels(input) {
            self.asked.owner_cancels = cancels;
        }
        if let Some(all) = owner_takes_all(input) {
            self.asked.owner_takes_all = all;
        }
    }

    /// `take` with all=true empties a chest: its own text says only when the owner explicitly asked. Qwen3.5-9B emptied a
    /// chest of armors, capsules and ammo it had no use for. Refused unless the owner's latest words ask for everything.
    pub(super) fn refused_take_all(&self, name: &str, input: &Value) -> Option<&'static str> {
        let all = |(name, input): &(&str, &Value)| *name == "take" && input["all"] == true;
        (calls_in(name, input).iter().any(all) && !self.asked.owner_takes_all).then_some(TAKE_ALL)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_summary_lists_the_games_refusals_and_none_of_the_apps() {
        let ours = [
            STOPPED,
            CUT_OFF,
            NO_MORE_TOOLS,
            ONE_JOB_A_TURN,
            ONE_JOB_A_REPLY,
            TURN_OVER,
            GREETING_ONLY,
            CHEATS_NOT_THE_OWNERS,
            CHEATS_WITH_A_GUEST,
            NOT_ASKED_TO_SAVE,
            DEFEND_BY_HAND,
            TAKE_ALL,
            CANCEL_OF_FRESH_GOAL,
        ]
        .map(String::from)
        .into_iter()
        .chain([
            unknown_tool("x"),
            invalid_input("x"),
            automate_by_hand("x", "y", false),
            automate_by_hand("x", "y", true),
            wanted_once(1, "x"),
            cancel_of_asked_goal("x"),
            already_sent("x"),
        ]);
        let mut repeats = Repeats::default();
        let input = json!({});
        repeats.failed("a", &input, "no");
        for _ in 0..MAX_SAME_CALLS {
            repeats.worked("b", &input);
        }
        let repeated = ["a", "b"].map(|n| repeats.refused(n, &input, false).unwrap());
        for text in ours.chain(repeated) {
            assert!(is_refusal(&text), "{text}");
        }
        for game in [
            "Not started: the way to the corpse is under fire",
            "You already have 5 chests: forget one first",
        ] {
            assert!(!is_refusal(game), "{game}");
        }
    }
}

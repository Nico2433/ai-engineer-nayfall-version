//! What the owner asked and the reply claims, read from their words: the nudges and the guards they feed.
use super::*;

pub const NUDGE: &str = "[App] You said what you'll do but called no tool, so nothing happened in the game. Call the tool for the first step now (one job), with at most one short sentence.";
/// What stands in the conversation where the owner stopped the engineer.
pub(super) const STOP_NOTE: &str = "[App] Your owner stopped you here: what was asked above is over. Don't go on with it unless asked again.";
pub const CUT_NUDGE: &str = "[App] Your reasoning ran too long and was cut off. Decide in a few sentences and call one tool now.";
pub const GIVE_NUDGE: &str = "[App] You said you gave your owner something, but you never called give, so it's still in your inventory. Call give now, with at most one short sentence.";
pub const REQUEST_NUDGE: &str = "[App] That was a request, but you only replied, so nothing happened in the game. Start it now: call the tool for the first step, with at most one short sentence.";
pub const SILENT_NUDGE: &str = "[App] Your reply was empty and nothing is running, so your owner's request stopped. Call the tool for the next step now, or tell your owner in one sentence why you can't.";
pub const INSERT_NUDGE: &str = "[App] You said you put items into a building or chest, but you never called insert, so nothing went in. Call insert with the requested item and count; report its result.";
pub const HAND_OVER_NUDGE: &str = "[App] Your owner asked you to give them something, and it isn't in their inventory yet. Call give with the requested item and count, even if you don't have them yet; report its result.";

pub const YOURS_NUDGE: &str = "[App] Your owner gave you something to keep, but you didn't save it: call memory now (action chest with x, y and role, or vehicle), then tell them in one short sentence.";

pub fn give_count_nudge(given: f64, item: &str) -> String {
    format!(
        "[App] Your give handed over only {} {item}, not what you said. Tell your owner the real number in one short sentence (and, if you can, get the rest and give it).",
        wire::show(Some(&json!(given)))
    )
}

pub(super) fn straight(s: &str) -> String {
    s.replace(['‘', '’'], "'")
}

pub(super) fn is_speaker_line(line: &str) -> bool {
    rx!(r"^\[(Your owner says|Player .+ says)\]").is_match(line)
}

pub(super) fn spoken_lines(input: &str) -> Vec<&str> {
    input.split('\n').filter(|l| is_speaker_line(l)).collect()
}

/// Whether the input holds a line a guest said.
pub(crate) fn guests_words(input: &str) -> bool {
    spoken_lines(input)
        .iter()
        .any(|l| l.starts_with("[Player "))
}

pub(super) fn strip_label(line: &str) -> String {
    straight(&rx!(r"^\[[^\]]+\]").replace(line, ""))
}

pub(super) fn asks_for_action(input: &str) -> bool {
    let action = rx!(
        r"\b(collect|get|gather|mine|chop|cut|make|craft|build|place|put|insert|give|bring|fetch|go|set ?up|smelt|take|follow|fuel|fill|empty|pick|move|clear|find|explore|start|fix|feed|come|walk|stand|head|return|keep|defend|protect|fortify|destroy|kill)(s|es|ing|ting|ed)?\b|\b(equip(ped|ping)?|arm|wear)\b|\b(making|taking|giving|placing|coming|mining|moving|storing)\b|\bover here\b",
        i
    );
    let not_doing = rx!(
        r"\b(not doing|aren't doing|isn't doing|not moving|standing still|still waiting|nothing (is )?happening|are you stuck|you're stuck)\b",
        i
    );
    spoken_lines(input).iter().any(|line| {
        let t = strip_label(line);
        action.is_match(&t) || not_doing.is_match(&t)
    })
}

pub(super) fn announces_action(text: &str, catalog: &Catalog) -> bool {
    rx!(r"\b(I'll|I will|I'm going to|I am going to|let me)\b", i).is_match(text)
        // (Said as already under way, with no tool called: "I'm fortifying the base right now".)
        || rx!(r"\b(I'm|I am|we're|we are)\s+(now\s+)?\w+ing\b[^.?!]*\b(right now|now|at once|immediately)\b", i).is_match(text)
        || rx!(r"^\W*(coming|following|heading|walking|on my way|omw)\b", i).is_match(text.trim())
        || catalog.tools.iter().any(|t| {
            let bare: String = text
                .trim()
                .chars()
                .filter(|c| !"`.!".contains(*c))
                .collect();
            t["name"] == bare.as_str()
        })
}

/// A reply that says the running job will be left to finish.
pub fn lets_job_finish(text: &str) -> bool {
    rx!(r"\b(let (it|that|the (job|mining|crafting|build|goal)) (finish|run|complete|go on|continue)|(wait|waiting) (for|until) (it|that|the (job|mining|crafting|build|goal))|once (it|that|the job) (finishes|is done|completes)|(it|that)'s (already )?(running|in progress))\b", i).is_match(text)
}

/// A reply that asks the owner a real choice.
pub fn asks_owner(text: &str) -> bool {
    rx!(r"\b(would you (like|prefer|rather)|do you want|which (one|would you|do you|should)|let me know (what|which)|or would you|shall I|should I)\b", i).is_match(text)
        || rx!(r"\bor\b[^.!?]*\?", i).is_match(text)
}

/// The item a `goal` call asks to add, if that's what it is.
pub(super) fn goal_add_item<'a>(name: &str, input: &'a Value) -> Option<&'a str> {
    (name == "goal" && matches!(input["action"].as_str(), None | Some("add")))
        .then(|| input["item"].as_str())?
}

/// Whether a goal's result says it is running.
pub(super) fn goal_is_active(result: &Value) -> bool {
    result["status"] == "ACTIVE"
}

pub(crate) fn starts_goal(input: &Value) -> bool {
    let action = input.get("action").filter(|a| !a.is_null());
    let resolved = match action {
        Some(a) => a.as_str().map(String::from),
        None => Some(
            if input.get("item").is_some_and(|i| {
                !i.is_null() && i != &json!("") && i != &json!(0) && i != &json!(false)
            }) {
                "add"
            } else {
                "status"
            }
            .to_string(),
        ),
    };
    matches!(resolved.as_deref(), Some("add") | Some("resume"))
}

/// How long a goal the model added counts as just added: cancelling it then is refused once.
pub(super) const FRESH_GOAL: Duration = Duration::from_secs(120);

/// Whether the owner's latest words in `input` ask to cancel or stop (None: the owner said nothing).
pub(super) fn owner_cancels(input: &str) -> Option<bool> {
    owner_asks(
        input,
        rx!(r"\b(cancel\w*|stop\w*|abort|remove|delete|drop|scrap)\b", i),
    )
}

/// Whether the owner's latest words in `input` ask to take everything from somewhere (None: the owner said nothing).
pub(super) fn owner_takes_all(input: &str) -> Option<bool> {
    owner_asks(
        input,
        rx!(
            r"\b(everything|all (of )?(it|the|its|that|those|them|items|stuff)|the whole|empty (it|the)|todo)\b",
            i
        ),
    )
}

/// Whether any of the owner's lines in `input` says what `asked` matches (None: the owner said nothing).
fn owner_asks(input: &str, asked: &regex::Regex) -> Option<bool> {
    let owner: Vec<&str> = spoken_lines(input)
        .into_iter()
        .filter(|l| l.starts_with("[Your owner says]"))
        .collect();
    (!owner.is_empty()).then(|| owner.iter().any(|l| asked.is_match(&strip_label(l))))
}

pub(super) fn gives_ownership(text: &str) -> bool {
    rx!(r"\b(is|are) (now )?yours\b|\b(es|son) tuy[oa]s?\b", i).is_match(text)
}

pub(super) fn claims_inserted(text: &str) -> bool {
    rx!(r"\b(filled|put|placed|inserted|stored|added|loaded)\b[^.]*\b(in|into|inside)\b[^.]*\b(chest|box|furnace|drill|machine|lab)\b", i).is_match(text)
        || rx!(r"\bfilled (the |a |your )?[\w-]*\s*(chest|box|furnace)", i).is_match(text)
}

pub(super) fn claims_given(text: &str) -> bool {
    rx!(r"\b(gave|given|handed)\b[^.?!]{0,40}\byou\b|\b(here you go|here (are|is) your|in your inventory|you now have|you('ve| have) got)\b", i).is_match(text)
}

/// The last finished give in some text: `"given":N,"item":"x"`.
pub(super) fn last_give(text: &str) -> Option<(f64, String)> {
    let m = rx!(r#""given":(\d+)"#).captures_iter(text).last()?;
    let at = m.get(0).unwrap().start();
    let open = text[..at].rfind('{')?;
    let close = text[at..]
        .find('}')
        .map(|c| at + c + 1)
        .unwrap_or(text.len());
    let result = &text[open..close];
    let item = rx!(r#""item":"([^"]+)""#)
        .captures(result)
        .map(|c| c[1].to_string())
        .unwrap_or_else(|| "items".into());
    Some((m[1].parse::<f64>().unwrap_or(0.0), item))
}

pub(super) fn numbers_in(text: &str) -> Vec<f64> {
    rx!(r"\b(\d+)\b")
        .captures_iter(text)
        .filter_map(|m| m[1].parse::<f64>().ok())
        .collect()
}

/// A message that's only a greeting or thanks.
pub fn is_greeting(message: &str) -> bool {
    rx!(
        r"^\[[^\]]+\]\s*((ok(ay)?|alright|cool|nice|great|awesome|perfect|good job|well done|good|yes|yep)[,!. ]*)?(hi|hello|hey|hiya|yo|howdy|greetings|good (morning|afternoon|evening)|thanks|thank you|thx|ty|cheers|ok(ay)?|cool|nice|great|awesome|perfect|good job|well done)( again| so much| a lot| there| engineer| buddy| friend)?\s*[!.?]*\s*$",
        i
    )
    .is_match(&straight(message))
}

pub(super) fn asks_for_items(input: &str) -> bool {
    spoken_lines(input).iter().any(|line| {
        rx!(r"\b(give|bring|get|fetch|hand|grab)\b[^.?!]*\b(me|us)\b|\bcan i (get|have)\b|\b(didn'?t|don'?t|did not|do not|haven'?t|never|still)\b[^.?!]*\b(get|got|have|received?)\b", i).is_match(&strip_label(line))
    })
}

/// An item name as a request and a goal both spell it: lowercase, hyphenated, singular.
pub(super) fn item_name(words: &str) -> String {
    let name = words
        .to_lowercase()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join("-");
    if let Some(stem) = name.strip_suffix("ies") {
        format!("{stem}y")
    } else if ["sses", "xes", "ches", "shes"]
        .iter()
        .any(|e| name.ends_with(e))
    {
        name[..name.len() - 2].to_string()
    } else if name.ends_with('s') && !name.ends_with("ss") {
        name[..name.len() - 1].to_string()
    } else {
        name
    }
}

/// The count and item of an owner's one-time "make me 10 stone bricks" (not a rate, not automation).
pub(super) fn one_time_count(input: &str) -> Option<(String, String)> {
    spoken_lines(input).iter().rev().find_map(|line| {
        if !line.starts_with("[Your owner says]")
            || rx!(r"\bautomat(e|ed|es|ing)\b|\bkeep\b|\b(per|a|an|every|each) (second|sec|minute|min)\b|/\s*(s|sec|m|min)\b", i).is_match(line)
        {
            return None;
        }
        let text = strip_label(line).to_lowercase();
        let m = rx!(r"\b(?:make|craft|get|give|bring)\s+(?:(?:me|us)\s+)?(\d+)\s+(?:more\s+)?([a-z][a-z0-9 -]*)").captures(&text)?;
        let words: Vec<&str> = m[2]
            .split_whitespace()
            .take_while(|w| {
                !matches!(*w, "and" | "then" | "for" | "please" | "pls" | "in" | "into" | "to" | "from" | "now" | "so" | "with" | "on" | "by" | "before" | "thanks")
            })
            .collect();
        (!words.is_empty()).then(|| (m[1].to_string(), item_name(&words.join(" "))))
    })
}

/// The item an owner asked to keep producing: "automate X", "keep making X", "N X per minute".
pub(super) fn automate_item(input: &str) -> Option<String> {
    spoken_lines(input).iter().rev().find_map(|line| {
        if !line.starts_with("[Your owner says]") {
            return None;
        }
        let text = strip_label(line).to_lowercase();
        let m = rx!(r"\b(?:automate|keep (?:making|producing|crafting))\s+([a-z][a-z0-9 -]*)")
            .captures(&text)
            .or_else(|| rx!(r"\b\d+(?:\.\d+)?\s+([a-z][a-z0-9 -]*?)\s*(?:(?:per|a|an|every|each) (?:second|sec|minute|min)\b|/\s*(?:s|sec|m|min)\b)").captures(&text))?;
        let words: Vec<&str> = m[1]
            .split_whitespace()
            .skip_while(|w| matches!(*w, "the" | "a" | "an" | "some" | "more" | "production" | "of" | "making" | "producing" | "crafting"))
            .take_while(|w| {
                !matches!(*w, "and" | "then" | "for" | "please" | "pls" | "in" | "into" | "to" | "from" | "now" | "so" | "with" | "on" | "by" | "before" | "thanks" | "at" | "using" | "near" | "here" | "automatically" | "per" | "every" | "each" | "a" | "an")
            })
            .collect();
        (!words.is_empty()).then(|| item_name(&words.join(" ")))
    })
}

/// What the owner asked to automate: an item they named, or some science pack ("the first science pack this planet
/// needs").
pub(super) enum Target {
    Item(String),
    Pack,
}

impl Target {
    pub(super) fn covers(&self, item: &str) -> bool {
        match self {
            // A name containing it counts: "iron" -> iron-plate.
            Target::Item(wanted) => format!("-{item}-").contains(&format!("-{wanted}-")),
            Target::Pack => item.ends_with("-science-pack"),
        }
    }

    pub(super) fn name(&self) -> &str {
        match self {
            Target::Item(wanted) => wanted,
            Target::Pack => "a science pack",
        }
    }

    /// The argument of the goal call that would do it.
    pub(super) fn goal_with(&self) -> String {
        match self {
            Target::Item(wanted) => format!("item {wanted}"),
            Target::Pack => {
                "the first science pack's item name (the research and plan results name it)".into()
            }
        }
    }
}

pub(super) fn automate_target(input: &str) -> Option<Target> {
    let item = automate_item(input);
    let describes = |item: &str| {
        let generic = |w: &str| {
            matches!(
                w,
                "first"
                    | "next"
                    | "new"
                    | "basic"
                    | "starter"
                    | "any"
                    | "whatever"
                    | "this"
                    | "planet"
                    | "red"
                    | "green"
                    | "blue"
                    | "black"
                    | "purple"
                    | "yellow"
                    | "white"
            )
        };
        match item.strip_suffix("-science-pack") {
            Some(kind) => kind.split('-').any(generic),
            None => item
                .split('-')
                .any(|w| generic(w) || matches!(w, "science" | "research")),
        }
    };
    let science = || {
        spoken_lines(input).iter().any(|line| {
            line.starts_with("[Your owner says]")
                && rx!(
                    r"\b(automate|keep (making|producing|crafting))\b[^.?!]*\b(science|research)\b",
                    i
                )
                .is_match(&strip_label(line))
        })
    };
    match item {
        Some(item) if !describes(&item) => Some(Target::Item(item)),
        _ if science() => Some(Target::Pack),
        item => item.map(Target::Item),
    }
}

/// The owner's request to automate something, open until a goal for it is done.
pub(super) struct Automate {
    pub(super) target: Target,
    /// Ids of the goals for it that are being worked on.
    pub(super) goals: Vec<String>,
    /// Another item a goal was added for while it had none, until nudged.
    pub(super) other: Option<String>,
    /// Another item whose goal finished while it had none, until nudged.
    pub(super) done_other: Option<String>,
    /// Hand crafting or mining refused so far (all of it once a goal for it was tried).
    pub(super) hand_refusals: usize,
    /// A goal for it was tried.
    pub(super) goal_tried: bool,
    /// Hand placing or steps refused so far.
    pub(super) place_refusals: usize,
    pub(super) cancel_refusals: usize,
}

impl Automate {
    pub(super) fn new(target: Target) -> Self {
        Automate {
            target,
            goals: vec![],
            other: None,
            done_other: None,
            hand_refusals: 0,
            goal_tried: false,
            place_refusals: 0,
            cancel_refusals: 0,
        }
    }
}

/// How often cancelling the goal the owner asked for is refused before it's let through.
pub(super) const MAX_CANCEL_REFUSALS: usize = 3;

/// How often hand crafting or mining is refused before the goal exists (a few: a model that was refused once crafted for 36 calls).
pub(super) const MAX_HAND_REFUSALS: usize = 3;

/// How often hand placing (a machine away from where it works) or hand steps are refused before the goal exists.
pub(super) const MAX_PLACE_REFUSALS: usize = 3;

/// The owner asked to defend, fortify or protect a place (or said it is about to be attacked).
pub(super) fn asks_to_defend(input: &str) -> bool {
    rx!(r"\b(defend|fortify|protect|about to be attacked|under attack)\b")
        .is_match(&input.to_lowercase())
}

/// Placing a turret or a wall by hand.
pub(super) fn defence_by_hand(name: &str, input: &Value) -> bool {
    calls_in(name, input).iter().any(|(name, input)| {
        *name == "place"
            && input["item"]
                .as_str()
                .is_some_and(|i| i.contains("turret") || i.contains("wall"))
    })
}

/// Building by hand: a `place`, or a chain or a queued task that crafts, mines or places.
pub(super) fn builds_by_hand(name: &str, input: &Value) -> bool {
    let inside = &calls_in(name, input)[1..];
    name == "place"
        || inside
            .iter()
            .any(|(name, _)| matches!(*name, "craft" | "mine" | "place"))
}

// ---------------------------------------------------------------------------------------------------------------------
// Conversation files, handoff

#[cfg(test)]
mod defend_guard_tests {
    use super::*;

    #[test]
    fn defend_requests_are_recognised() {
        assert!(asks_to_defend(
            "the base at (27.5,0.5) is about to be attacked by biters, defend it"
        ));
        assert!(asks_to_defend("Fortify the north gate"));
        assert!(!asks_to_defend("mine 20 iron plates"));
    }

    #[test]
    fn turrets_and_walls_by_hand_are_defence_by_hand() {
        assert!(defence_by_hand(
            "place",
            &json!({"item": "gun-turret", "x": 1, "y": 2})
        ));
        assert!(defence_by_hand("place", &json!({"item": "stone-wall"})));
        assert!(!defence_by_hand("place", &json!({"item": "wooden-chest"})));
        assert!(!defence_by_hand("fortify", &json!({"item": "gun-turret"})));
    }
}

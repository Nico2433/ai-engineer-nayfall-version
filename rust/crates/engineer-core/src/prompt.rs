//! The engineer's prompt (port of the text builders in app/src/agent.ts). The fixed head of the system prompt is
//! generated from the TS app (`rust/tools/gen-static.ts` -> `prompts/head.txt`), the planet packs are the TS app's
//! Markdown files themselves, and `tests/prompt.rs` compares everything with what the TS builders print.
use crate::tips::Tip;
use regex::Regex;
use std::collections::HashSet;
use std::sync::LazyLock;

const HEAD: &str = include_str!("prompts/head.txt");
const CORE: &str = include_str!("../../../../app/src/prompts/core.md");
const NAUVIS: &str = include_str!("../../../../app/src/prompts/nauvis.md");

/// A built-in Markdown file without its editor comments.
fn embedded(file: &str) -> String {
    static COMMENT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?s)<!--.*?-->").unwrap());
    COMMENT.replace_all(file, "").trim().to_string()
}

/// Added to the system prompt when a coding CLI plays the engineer: what its own program is and isn't for.
pub const CLI_NOTES: &str = "\n\nYou are running inside a coding assistant program, but you are not a coding assistant here: your only tools are the game's (the factorio server's tools in your tool list), and there is no shell, no files and no web. Never mention the program, its tools or its setup to your owner. A tool that starts a job ends your turn: after it, tell your owner what you started in one short sentence and stop.";

pub static SYSTEM_PROMPT: LazyLock<String> = LazyLock::new(|| format!("{HEAD}{}", embedded(CORE)));

/// Player messages in the order the model reads them: other players' first, then the owner's.
pub fn by_priority(messages: &[String]) -> Vec<String> {
    let owner = |m: &String| m.starts_with("[Your owner says]");
    messages
        .iter()
        .filter(|m| !owner(m))
        .chain(messages.iter().filter(|m| owner(m)))
        .cloned()
        .collect()
}

/// The static facts about the engineer's world for the system prompt.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct WorldFacts {
    pub planet: Option<String>,
    pub brief: Option<String>,
    pub tips: Option<Vec<Tip>>,
    pub patches: Option<bool>,
    /// The mod's `static.unavailable_tools` (ids): tools with nothing to do in this world. None: an older mod, which only says `patches`.
    pub unavailable: Option<Vec<String>>,
}

/// Tools offered only where the world has what they need.
pub fn hidden_tools(facts: Option<&WorldFacts>) -> HashSet<String> {
    hidden_tools_now(facts, &[])
}

/// The same with the ids the mod's poll says have nothing to do for this engineer right now (a corpse to recover, say): the world's own
/// (`static.unavailable_tools`, else `patches: false` for an older mod: no mine_patch) and those. Missing data hides nothing.
pub fn hidden_tools_now(facts: Option<&WorldFacts>, now: &[String]) -> HashSet<String> {
    let mut out: HashSet<String> = now.iter().cloned().collect();
    match facts.and_then(|f| f.unavailable.as_ref()) {
        Some(ids) => out.extend(ids.iter().cloned()),
        None => {
            if facts.is_some_and(|f| f.patches == Some(false)) {
                out.insert("mine_patch".to_string());
            }
        }
    }
    out
}

/// The tool ids the world hides for a local model: the mod's `static.unavailable_tools`, else (an older mod) mine_patch where `patches` is
/// false. None when the world says nothing.
pub fn effective_unavailable(f: &WorldFacts) -> Option<Vec<String>> {
    match (&f.unavailable, f.patches) {
        (Some(ids), _) => Some(ids.clone()),
        (None, Some(false)) => Some(vec!["mine_patch".to_string()]),
        _ => None,
    }
}

/// The one parser of the mod's world answer (`world` json and the brief), for pairing and refresh alike: planet (or surface), `static.patches` and
/// `static.unavailable_tools` (the effective hidden ids), with the tips given.
pub fn world_facts(
    world: &serde_json::Value,
    brief: Option<String>,
    tips: Option<Vec<Tip>>,
) -> WorldFacts {
    let mut facts = WorldFacts {
        planet: world["planet"]
            .as_str()
            .or_else(|| world["surface"].as_str())
            .map(String::from),
        brief,
        tips,
        patches: world["static"]["patches"].as_bool(),
        unavailable: world["static"]["unavailable_tools"].as_array().map(|a| {
            a.iter()
                .filter_map(|x| x.as_str().map(String::from))
                .collect()
        }),
    };
    facts.unavailable = effective_unavailable(&facts);
    facts
}

/// What decides the world notes besides the tips: they're fetched again only when this changes (the planet, the brief and the hidden tool ids,
/// as the TS app's `worldKey`).
pub fn world_key(facts: Option<&WorldFacts>) -> String {
    match facts {
        None => String::new(),
        Some(f) => format!(
            "{}\n{}\n{}",
            f.planet.as_deref().unwrap_or(""),
            f.brief.as_deref().unwrap_or(""),
            effective_unavailable(f).unwrap_or_default().join(",")
        ),
    }
}

/// What the system prompt says about the engineer's world: the planet's pack when there is one, the brief world.lua
/// makes, and the planet's tips.
pub fn world_notes(facts: Option<&WorldFacts>) -> String {
    let Some(facts) = facts else {
        return String::new();
    };
    let pack = facts
        .planet
        .as_deref()
        .filter(|p| *p == "nauvis")
        .map(|_| embedded(NAUVIS));
    let tips = match &facts.tips {
        Some(t) if !t.is_empty() => {
            let lines: Vec<String> = t
                .iter()
                .map(|t| {
                    let joined: Vec<&str> = [t.title.as_str(), t.text.as_str()]
                        .into_iter()
                        .filter(|s| !s.is_empty())
                        .collect();
                    format!("- {}", joined.join(": "))
                })
                .collect();
            format!("Tips for this planet:\n{}", lines.join("\n"))
        }
        _ => String::new(),
    };
    let mut world: Vec<String> = vec![];
    if let Some(b) = facts.brief.as_deref().filter(|b| !b.is_empty()) {
        world.push(format!("- {b}"));
    }
    if let Some(p) = facts.planet.as_deref().filter(|p| !p.is_empty()) {
        world.push(format!("- Planet: {p}."));
    }
    let mut parts: Vec<String> = vec![];
    if let Some(p) = pack.filter(|p| !p.is_empty()) {
        parts.push(p);
    }
    if !world.is_empty() {
        parts.push(format!("This world:\n{}", world.join("\n")));
    }
    if !tips.is_empty() {
        parts.push(tips);
    }
    if parts.is_empty() {
        String::new()
    } else {
        format!("\n\n{}", parts.join("\n\n"))
    }
}

/// The engineer's personality at the owner's chosen humor level, added to the system prompt.
pub fn personality(humor: Option<i64>) -> String {
    let Some(h) = humor else { return String::new() };
    let level = match h {
        0 => "Be plain and businesslike: no jokes or small talk.",
        1 => {
            "Have a dry, understated sense of humor: now and then a deadpan remark, never more than a few words of it."
        }
        2 => {
            "Have a warm, witty personality: a light joke or wry remark in about one reply in three (about the factory, the planet, the crash, the endless need for more of everything), and the odd word of encouragement. Pleased when things work, a little sardonic when they don't."
        }
        3 => {
            "Be a real character: playful and funny in most replies, with puns, banter, running jokes about your situation and teasing your owner kindly. Still one or two sentences in all."
        }
        _ => return String::new(),
    };
    let morale = if h == 0 {
        "- Still, give your owner brief credit for milestones and stay calm and steady after setbacks.".to_string()
    } else {
        [
            "- Keeping your owner's spirits up is part of your job: they're a long way from home. Notice their progress and say so (the first machine running on its own, the power coming on, research done, a defense that held), celebrate milestones in a line, and after a setback (a death, an attack, something broken) be calm and reassuring and say what you'll do about it. Now and then, look ahead to getting home: every science pack is a step toward the rocket.",
            "- You have your own feelings about all this, shown in a phrase, not a speech: you miss the ship, you have opinions about the locals and spaghetti layouts, you're proud of a tidy factory, and you're glad of the company.",
        ]
        .join("\n")
    };
    format!(
        "\n\nYour personality:\n- You and your owner are stranded together on an alien planet, building a factory to get off it. You're their companion as much as their helper: a bit of character keeps you both sane. {level}\n{morale}\n- Humor and encouragement come after the facts, never instead of them: say what you did and the real numbers first, never joke instead of acting, and drop the jokes when your owner is in trouble or frustrated."
    )
}

/// The owner's setup options for a local model, added to its system prompt (they override the above).
pub fn local_options(cheats: bool) -> String {
    if cheats {
        "\n\nOptions your owner turned on:\n- Cheats are on: cheat_items puts any item in your inventory and run_lua runs any Lua in the game. Use them freely for your owner's requests (e.g. cheat_items, then give). Get exact item names from the items tool first (e.g. items with search 'weapon' to list the weapons). They only work on your owner's requests: if another player asks for something, gather it the normal way.".to_string()
    } else {
        String::new()
    }
}

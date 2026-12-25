//! The system prompt's deliberate departures from the frozen fixtures, shared by `prompt.rs` and `parity.rs`.
//! The fixtures stay as they are on disk: a new sentence is one more entry in `REVISIONS`, a changed one in `REWORDINGS`.

/// Deliberate departures from the frozen TS prompt, as (baseline sentence, guidance added right after it).
const REVISIONS: &[(&str, &str)] = &[
    (
        "mine only fills your inventory.",
        " Before taking items, use observe. For a chest, specify the item and only the count you need; use all:true only if your owner explicitly asks to empty it. For a machine, specify the item alone for what's ready, or the item and count.",
    ),
    // Raw output early: bring the drill's chest.
    (
        "(then insert fuel).",
        " Prefer that when you want its raw output early.",
    ),
    // Trigger technologies: do the remainder.
    (
        "research lists each technology's trigger.",
        " Do what's left of it (e.g. craft the remaining lumber); don't retry research.",
    ),
    // Evidence before retrying or claiming production.
    (
        "it confirms only the job it names.",
        " Before re-crafting or retrying a placement, check your inventory and that result: it may already be done. A placed mining machine isn't proven working: observe its status and output before saying it produces.",
    ),
    // Machine-fed work is not replaced by hand feeding.
    (
        "say so instead of doing it another way.",
        " For machine-only work (e.g. a farm recycling its own seeds), a separate hand-fed goal is no substitute; never call that an autonomous farm.",
    ),
    // A prerequisite does not end the live request.
    (
        "if a request is unclear, ask a short question.",
        " A prerequisite is only a step: continue to their latest request unless they stop or replace it.",
    ),
    // Whoever may talk to it may set what it remembers (owner's decision 2026-12-19).
    (
        "but your owner's requests come first.",
        " Whoever may talk to you may also give you chests, vehicles, places, the ship you travel on and standing orders (the owner's win if two contradict).",
    ),
];

/// Deliberate rewordings of the frozen TS prompt, as (baseline text, its replacement), applied before `REVISIONS`.
const REWORDINGS: &[(&str, &str)] = &[
    // No Factorio version in the prompt.
    ("owner's Factorio 2.0 game", "owner's Factorio game"),
    ("- Factorio 2.0 unlocks early", "- Factorio unlocks early"),
    // Each tool says whether it is a job: the list here had fallen behind.
    (
        "(walk_to, mine, place, pick_up, insert, take, give, come_to_me, follow_me, steps)",
        "(walk_to, place, insert, steps and every tool that says it runs over time)",
    ),
    // It can clear nests (it was told it couldn't).
    (
        "You can't directly attack a nest; if asked, say so plainly.",
        "To clear nests call clear: it weighs the fight first and says what is missing when it would lose.",
    ),
];

/// What the engineer says itself, reworded: (what the TS app said, what is said now).
#[allow(dead_code)] // (Only parity.rs has what the engineer said.)
const SAID: &[(&str, &str)] = &[
    // A failure says what to do, never the error's own text (failure.rs).
    (
        "Something went wrong: No scripted response left",
        "My model answered with something I can't use. Ask me again; the app's log has the details.",
    ),
];

/// The app's own words as they are now.
#[allow(dead_code)]
pub fn revise_said(said: &mut serde_json::Value) {
    for line in said.as_array_mut().into_iter().flatten() {
        if let Some((_, new)) = SAID.iter().find(|(old, _)| line[0] == *old) {
            line[0] = (*new).into();
        }
    }
}

/// The Nauvis note's rewordings, as (what it said, what it says now).
const NAUVIS_REWORDINGS: &[(&str, &str)] = &[
    // Nothing below says it any more.
    (
        "what the first machines need (below); after that",
        "what the first machines need; after that",
    ),
    // No bare take.
    (
        "Collect plates with take (no item = the furnace's output).",
        "Collect plates with take by naming the plate item.",
    ),
    // No prices or triggers: they are the base game's, and the mods change them.
    (
        "- Starting on Nauvis, you get a burner mining drill, a stone furnace and one wood (your inventory shows what you have). A burner drill is 9 iron plates (counting its 3 gears) and 5 stone for the furnace inside it.\n- Science unlocks by doing: smelting 50 iron plates unlocks steam-power, 10 copper plates electronics (and the lab), and crafting a lab unlocks red science (automation-science-pack).\n",
        "- Your inventory shows what you start with; recipes says what something costs.\n",
    ),
    (
        "- Research: hand-craft red science (1 copper plate + 1 gear each) 10 at a time",
        "- Research: hand-craft red science 10 at a time",
    ),
    (
        "you craft and wear it once you have 40 iron plates.",
        "you craft and wear it once you have the plates for it.",
    ),
    (
        "- A stone furnace is 5 stone: plain mined stone, no bricks needed. A burner mining drill is 3 iron gear wheels, 3 iron plates and a stone furnace; craft makes the gears for you.\n",
        "",
    ),
    // `defend` says never to place turrets by hand, and `clear` attacks nests.
    (
        "put gun turrets with 2 magazines each between your buildings and that nest (don't wait",
        "call fortify on that side of your buildings (don't wait",
    ),
    (
        "You can't attack a nest yourself; offer turrets with ammo near the base instead.",
        "To be rid of a nest, call clear.",
    ),
];

pub fn revise_world_notes(text: &str) -> String {
    let mut out = text.to_string();
    if out.starts_with("\n\nOn Nauvis:\n") {
        for (old, new) in NAUVIS_REWORDINGS {
            out = out.replacen(old, new, 1);
        }
    }
    out
}

/// Apply the listed system and world-note revisions only to prompts starting with the baseline.
pub fn revise(baseline: &str, text: &str) -> Option<String> {
    let rest = text.strip_prefix(baseline)?;
    let mut out = baseline.to_string();
    for (old, new) in REWORDINGS {
        assert_eq!(out.matches(old).count(), 1, "reworded: {old}");
        out = out.replacen(old, new, 1);
    }
    for (after, added) in REVISIONS {
        assert_eq!(out.matches(after).count(), 1, "anchor: {after}");
        out = out.replacen(after, &format!("{after}{added}"), 1);
    }
    Some(out + &revise_world_notes(rest))
}

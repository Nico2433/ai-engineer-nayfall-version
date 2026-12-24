//! The tips, notes, placeholders and categories the model is told.
use super::*;

// The game's tips each start gets (mod/scripts/ui/tips.lua's rule), from docs/research/planet-starts.md section 2.
pub(super) fn expected_tips(name: &str) -> &'static [&'static str] {
    match name {
        "nauvis" => &[],
        "gleba" | "gleba-reborn" => &[
            "gleba-briefing",
            "agriculture",
            "spoilables",
            "spoilables-result",
            "spoilables-research",
        ],
        "lignumis" => &[
            "lignumis-briefing",
            "lignumis-burner-agriculture",
            "lignumis-noise",
            "lignumis-steam",
            "lignumis-escaping",
        ],
        // Obsidiax ships none: its compat pack's (mod/scripts/compat/obsidiax.lua).
        "obsidiax" => &[
            "ai-engineer-obsidiax-planting",
            "ai-engineer-obsidiax-seeds",
            "ai-engineer-obsidiax-bacteria",
            "ai-engineer-obsidiax-cubes",
            "ai-engineer-obsidiax-cold",
            "ai-engineer-obsidiax-ice",
        ],
        _ => &["fulgora-briefing", "lightning-mechanics"],
    }
}

pub(super) async fn check_tips(name: &str, w: &World<'_>) -> R<String> {
    let case = "planets/tips";
    let tips = w.game.tips(Some(&w.surface)).await?;
    let ids: Vec<String> = tips.iter().map(|t| t.id.clone()).collect();
    let all = format!("{:?}", tips);
    let r = async {
        let mut got = ids.clone();
        got.sort();
        let mut want: Vec<String> = expected_tips(name).iter().map(|s| s.to_string()).collect();
        want.sort();
        check_eq!(case, got, want, "{name}'s tips");
        let unknown = re("Unknown key")?;
        for t in &tips {
            check!(
                case,
                !t.title.is_empty() && !t.text.is_empty(),
                "{} has a title and a text",
                t.id
            );
            check!(
                case,
                !unknown.is_match(&format!("{}{}", t.title, t.text)),
                "{} translated",
                t.id
            );
        }
        let fit = fit_tips(&tips, TIP_MAX, TIPS_MAX);
        let rich = re(r"[\[\]]|__|Unknown control")?;
        for t in &fit {
            check!(
                case,
                !rich.is_match(&format!("{}{}", t.title, t.text)),
                "{} has no rich text or placeholders left: {}: {}",
                t.id,
                t.title,
                t.text
            );
            check!(
                case,
                wire::len(&t.title) + wire::len(&t.text) <= TIP_MAX,
                "{} within {TIP_MAX}",
                t.id
            );
        }
        check!(
            case,
            fit.iter()
                .map(|t| wire::len(&t.title) + wire::len(&t.text))
                .sum::<usize>()
                <= TIPS_MAX,
            "all within {TIPS_MAX}"
        );
        if name == "obsidiax" {
            check_eq!(
                case,
                fit.len(),
                ids.len(),
                "every Obsidiax compat tip fits the caps"
            );
            let all = fit
                .iter()
                .map(|t| format!("{}: {}", t.title, t.text))
                .collect::<Vec<_>>()
                .join(" ");
            for fact in [
                "rock plants",
                "1000 lava",
                "obsidiax-ice-foundry",
                "turn into stone 5 minutes",
                "fuel of the obsidiax-foundry, the obsidiax-ice-foundry",
                "obsidiax-lab",
                "within 4 tiles of lava",
                "on frozen ground also give 1 ice",
            ] {
                check!(case, all.contains(fact), "the Obsidiax tips say \"{fact}\"");
            }
        }
        // English: the server's language (a headless one has no other).
        if !fit.is_empty() {
            check_match!(
                case,
                fit.iter()
                    .map(|t| t.text.clone())
                    .collect::<Vec<_>>()
                    .join(" "),
                r"\b(the|and|to)\b",
                "English text"
            );
        }
        Ok::<String, String>(format!(
            "{} tips{}",
            ids.len(),
            if fit.len() < ids.len() {
                format!(", {} after caps", fit.len())
            } else {
                String::new()
            }
        ))
    }
    .await;
    if r.is_err() {
        eprintln!("{name}: tips found: {all}");
    }
    r
}

// The system prompt's world section the app makes from the world and tips ops (as the runner does): the brief always, tips exactly
// when the planet has some. Printed whole but on Nauvis (its pack).
pub(super) async fn print_notes(name: &str, w: &World<'_>) -> R<String> {
    let case = "planets/notes";
    let here = w.game.world(json!({})).await?;
    let tips = fit_tips(&w.game.tips(None).await?, TIP_MAX, TIPS_MAX);
    let facts = engineer_core::prompt::WorldFacts {
        planet: here["world"]["planet"]
            .as_str()
            .or(here["world"]["surface"].as_str())
            .map(String::from),
        brief: here["brief"].as_str().map(String::from),
        tips: Some(tips.clone()),
        patches: None,
        unavailable: None,
    };
    let notes = engineer_core::prompt::world_notes(Some(&facts))
        .trim()
        .to_string();
    let brief = here["brief"].as_str().unwrap_or("");
    check!(
        case,
        !brief.is_empty() && notes.contains(&format!("This world:\n- {brief}")),
        "{name}: the brief is in the notes"
    );
    check_eq!(
        case,
        notes.contains("Tips for this planet:"),
        !tips.is_empty(),
        "{name}: tips in the notes exactly when there are some"
    );
    let n = wire::len(&notes);
    let size = format!(
        "{n} chars, about {} tokens by the app's estimate ({} at 4 a token)",
        n.div_ceil(3),
        n.div_ceil(4)
    );
    Ok(if name == "nauvis" {
        format!("system prompt world section: {size}")
    } else {
        format!("system prompt world section ({size}):\n{notes}")
    })
}

// What a headless server prints for a tip's __CONTROL__ placeholders, and that cleaning removes them.
pub(super) async fn check_placeholders(w: &World<'_>) -> R<()> {
    let raw = w
        .lua(r#"rcon.print({"tips-and-tricks-item-description.clear-cursor"})"#)
        .await?;
    println!(
        "  headless clear-cursor tip: {}",
        json!(raw.chars().take(120).collect::<String>())
    );
    let clean = clean_text(&raw);
    check!(
        "planets/placeholders",
        !re(r"[\[\]]|__|Unknown control")?.is_match(&clean),
        "clear-cursor cleaned: {clean}"
    );
    Ok(())
}

// Recipes of several categories under Gleba Reborn, judged by every category, not the first: iron-bacteria (organic, crafting) is
// hand-craftable (the world op's count), and the ore recipe (hand-crafting, advanced-crafting, organic) gets an assembler through
// goals' graph and plan (hand-crafting has no machine).
pub(super) async fn check_categories(w: &World<'_>) -> R<String> {
    let case = "planets/categories";
    let (multi, hand) = ("gleba-reborn-iron-ore-precipitation", "iron-bacteria");
    let wh = json!({"surface": w.surface, "position": {"x": 0, "y": 0}});
    let cats = w
        .lua(&format!(r#"rcon.print(table.concat(prototypes.recipe["{multi}"].categories, ",") .. "|" .. table.concat(prototypes.recipe["{hand}"].categories, ","))"#))
        .await?;
    check_eq!(
        case,
        cats,
        "hand-crafting,advanced-crafting,organic|organic,crafting",
        "{multi}'s and {hand}'s categories"
    );
    let craftable = async || -> R<i64> {
        let v = w.game.world(wh.clone()).await?;
        v["world"]["dynamic"]["hand_craftable"]
            .as_i64()
            .ok_or_else(|| format!("[{case}] no hand_craftable count"))
    };
    let before = craftable().await?;
    // (Enabling a recipe isn't research: the cached dynamic facts are dropped by hand.)
    w.lua(&format!(
        r#"game.forces.player.recipes["{hand}"].enabled = true"#
    ))
    .await?;
    w.lua("__ai-engineer-nayfall__ storage.world_dynamic = {} rcon.print(1)")
        .await?;
    let after = craftable().await?;
    check_eq!(
        case,
        after,
        before + 1,
        "{hand} hand-craftable once enabled (world op: {before} -> {after})"
    );
    let got = w
        .lua(&tpl(
            r##"__ai-engineer-nayfall__ local m = {} m.goals = mod('goals') m.plan = mod('plan') local force, surface = game.forces.player, game.surfaces["@S@"] local g = m.goals.game_graph(force, surface) local r = g.recipe("@M@") local gm = g.machine(r.category) local pm, pc = m.plan.recipe_machine(m.plan.context(force), prototypes.recipe["@M@"]) rcon.print(table.concat({r.category, gm and gm.name or "none", pc or "none", pm and pm.proto.name or "none"}, "|"))"##,
            &[("S", &w.surface), ("M", &multi)],
        ))
        .await?;
    // (iron-ore itself is a mined source, so a goal never reaches this recipe: the graph and plan are asked directly.)
    check_eq!(
        case,
        got,
        "advanced-crafting|assembling-machine-1|advanced-crafting|assembling-machine-1",
        "{multi}: goals' graph category and machine, plan.recipe_machine's (got {got})"
    );
    Ok(format!(
        "{hand} hand-craftable; {multi} in {}",
        got.split('|').nth(1).unwrap_or("")
    ))
}

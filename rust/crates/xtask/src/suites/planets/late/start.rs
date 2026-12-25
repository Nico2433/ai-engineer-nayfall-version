//! The starting kit, compatibility, plant hints, tower planners and the brief.
use super::*;

pub(in super::super::super) async fn check_kit(name: &str, w: &World<'_>) -> R<String> {
    let inv = contents(&w.game).await?;
    if inv != kit_of(name) {
        eprintln!("{name}: inventory after spawn: {inv}");
    }
    check_eq!("planets/kit", inv, kit_of(name), "{name}'s kit");
    let shown = inv
        .as_object()
        .into_iter()
        .flatten()
        .map(|(i, n)| format!("{n} {i}"))
        .collect::<Vec<_>>()
        .join(", ");
    Ok(format!(
        "kit: {}",
        if shown.is_empty() {
            "nothing".to_string()
        } else {
            shown
        }
    ))
}

// A new body for the same engineer (death, travel) gets no second kit.
pub(in super::super::super) async fn check_no_second_kit(w: &World<'_>) -> R<String> {
    w.lua(r##"__ai-engineer-nayfall__ local E = mod('engineer') local rec = storage.engineers[0] local s, p = rec.entity.surface, rec.entity.position rec.entity.destroy() E.spawn_at(0, s, game.forces.player, p, {r = 1, g = 1, b = 1}, rec.name) rcon.print(1)"##).await?;
    let inv = contents(&w.game).await?;
    check_eq!(
        "planets/kit",
        inv,
        json!({}),
        "no second kit after a respawn (got {inv})"
    );
    Ok("no second kit after a respawn".into())
}

// The compat packs loaded (mod/scripts/compat/loader.lua): Obsidiax's only with Obsidiax, Lignumis's only with Lignumis, none
// elsewhere.
pub(in super::super::super) async fn check_compat(name: &str, w: &World<'_>) -> R<String> {
    let loaded = w.lua(r##"__ai-engineer-nayfall__ local C = mod('compat.loader') rcon.print(table.concat(C.loaded(), ","))"##).await?;
    check_eq!(
        "planets/compat",
        loaded.as_str(),
        if ["obsidiax", "lignumis"].contains(&name) {
            name
        } else {
            ""
        },
        "{name}: compat packs loaded"
    );
    Ok(format!(
        "compat packs: {}",
        if loaded.is_empty() { "none" } else { &loaded }
    ))
}

// The plant hint (reach.plant_hint, tools' plant_note) on this surface: Gleba's yumako names its own seed and a tower that takes it (the
// seed comes from processing, not the fruit); on Nauvis wood, iron ore and coal (all drillable or plain trees) never get a "can't mine
// living things" farming hint that would send the engineer away from drills.
pub(in super::super::super) async fn check_plant_hints(w: &World<'_>, name: &str) -> R<String> {
    let case = "planets/plant-hints";
    let hint = async |item: &str| -> R<Value> {
        parse(
            &w.lua(&tpl(
                r##"__ai-engineer-nayfall__ local rec = storage.engineers[0] local e = rec.entity local R, S = mod('reach'), mod('sources') local ctx = R.context(e.force, e.surface, e.position) local h = R.plant_hint(ctx, "@I@") rcon.print(helpers.table_to_json({text = h and S.plant_text("@I@", h) or false, seed = h and h.seed or false, tower = h and h.tower or false}))"##,
                &[("I", &item)],
            ))
            .await?,
        )
    };
    if name == "gleba" {
        let y = hint("yumako").await?;
        check!(
            case,
            !falsy(&y["text"])
                && y["seed"] == "yumako-seed"
                && y["tower"]
                    .as_str()
                    .unwrap_or("")
                    .contains("agricultural-tower"),
            "yumako: its seed and a tower ({y})"
        );
        let t = y["text"].as_str().unwrap_or("");
        check!(
            case,
            re(r"plant yumako-seed with a \S*agricultural-tower")?.is_match(t)
                && !t.to_lowercase().contains("never drills"),
            "yumako's text ({t})"
        );
        return Ok(format!(
            "plant hint: yumako -> {} with {}",
            y["seed"].as_str().unwrap_or(""),
            y["tower"].as_str().unwrap_or("")
        ));
    }
    for item in ["wood", "iron-ore", "coal", "stone"] {
        let h = hint(item).await?;
        let t = h["text"].as_str();
        check!(
            case,
            t.is_none()
                || !t.unwrap_or("").to_lowercase().contains("drill")
                || (t.unwrap_or("").contains("can't mine living things") && item == "wood"),
            "{item}'s hint ({h})"
        );
    }
    check_eq!(
        case,
        hint("iron-ore").await?["text"],
        json!(false),
        "a drillable deposit gets no plant hint"
    );
    Ok("plant hint: nothing for drillable ore on Nauvis".into())
}

// Gleba (Nauvis has no tower without Space Age): a vanilla agricultural tower by home (placed by script): the planners' spot checks
// keep production buildings and storage chests out of its planting area (stash's chest spot, the hand furnace's spot, util.can_build).
pub(in super::super::super) async fn check_tower_planners(w: &World<'_>) -> R<String> {
    let r = parse(
        &w.lua(r##"__ai-engineer-nayfall__ local rec = storage.engineers[0] local e = rec.entity local s = e.surface local A, ST, SI, U = mod('autopilot'), mod('stash'), mod('site'), mod('util') local st = A.H.state(rec) local home = st.home or e.position local p = s.find_non_colliding_position("agricultural-tower", {home.x + 4, home.y}, 20, 1, true) local t = s.create_entity{name = "agricultural-tower", position = p, force = e.force} local box = SI.tower_box(t.prototype, t.position) local function inside(q, h) return q and q.x + h > box.left_top.x and q.x - h < box.right_bottom.x and q.y + h > box.left_top.y and q.y - h < box.right_bottom.y end local chest = ST.spot(rec, st, A.H, {}) local furnace = A.hand_spot(rec, "stone-furnace") rcon.print(helpers.table_to_json({box = box, chest = chest or false, furnace = furnace or false, chest_in = inside(chest, 0.5), furnace_in = inside(furnace, 1), can = U.can_build(s, e.force, "stone-furnace", {x = t.position.x + 3, y = t.position.y + 3}, 0)})) t.destroy()"##)
            .await?,
    )?;
    check!(
        "planets/tower-planners",
        !falsy(&r["chest"])
            && !falsy(&r["furnace"])
            && falsy(&r["chest_in"])
            && falsy(&r["furnace_in"])
            && r["can"] == json!(false),
        "planners keep out of the tower's planting area ({r})"
    );
    Ok(format!(
        "tower planners: stash chest at ({},{}), hand furnace at ({},{}), both outside {}",
        r["chest"]["x"], r["chest"]["y"], r["furnace"]["x"], r["furnace"]["y"], r["box"]
    ))
}

// Run last (it removes plants and researches): the brief keeps the same bytes with every plant near home gone (Obsidiax's starter
// rock plants), after research, and with the static cache rebuilt.
pub(in super::super::super) async fn check_brief_stable(w: &World<'_>, brief: &str) -> R<String> {
    let case = "planets/brief-stable";
    let home = w.game.world(json!({})).await?["world"]["center"].clone();
    let plants = w
        .lua(&format!(
            r##"local n = 0 for _, e in pairs(game.surfaces["{}"].find_entities_filtered{{position = {{{}, {}}}, radius = 256, type = "plant"}}) do e.destroy() n = n + 1 end rcon.print(n)"##,
            w.surface, home["x"], home["y"]
        ))
        .await?;
    let no_plants = w.game.world(json!({})).await?["brief"].clone();
    let researched = w
        .lua(r##"local f = game.forces.player local names = {} for n, t in pairs(f.technologies) do if t.enabled and not t.researched then names[#names + 1] = n end end table.sort(names) if names[1] then f.technologies[names[1]].researched = true end rcon.print(names[1] or "none")"##)
        .await?;
    let after_research = w.game.world(json!({})).await?["brief"].clone();
    w.lua("__ai-engineer-nayfall__ storage.world_static = {} rcon.print(1)")
        .await?;
    let rebuilt = w.game.world(json!({})).await?["brief"].clone();
    check_eq!(
        case,
        no_plants,
        json!(brief),
        "the same brief with {plants} plants near home removed"
    );
    check_eq!(
        case,
        after_research,
        json!(brief),
        "the same brief after researching {researched}"
    );
    check_eq!(
        case,
        rebuilt,
        json!(brief),
        "the same brief with the static cache rebuilt"
    );
    Ok(format!(
        "brief unchanged with {plants} plants removed, after researching {researched} and with the static cache rebuilt"
    ))
}

// Come back after a death with no lightning rod, it doesn't set off across the open for its corpse while lightning strikes: it
// waits for dawn.
pub(in super::super::super) async fn check_night_corpse(w: &World<'_>) -> R<String> {
    let case = "planets/night-corpse";
    // (Due again before the look: the mod's own look, every 30 ticks, may have put it off between two of these commands.)
    let trip = r##"for _, c in ipairs(rec.corpses or {}) do c.next_check = 0 end mod('corpse').tick() rcon.print(rec.job and rec.job.kind or "none") "##;
    let night = w.lua(&format!(r##"__ai-engineer-nayfall__ local rec = storage.engineers[0] local e = rec.entity local s, home = e.surface, e.position
    s.freeze_daytime = true s.daytime = 0.5 e.insert{{name = "iron-plate", count = 50}}
    e.teleport(s.find_non_colliding_position("character", {{home.x + 60, home.y}}, 40, 1)) e.die()
    mod('engineer').respawn({{force = game.forces.player, color = {{r = 1, g = 1, b = 1}}, surface = s}}, rec) {trip}"##)).await?;
    check_eq!(case, night.as_str(), "none", "at night it waits");
    let day = w.lua(&format!(r##"__ai-engineer-nayfall__ local rec = storage.engineers[0] rec.entity.surface.daytime = 0 {trip}"##)).await?;
    check_eq!(
        case,
        day.as_str(),
        "recover",
        "by day it goes for its things"
    );
    Ok("night corpse: fetched by day, not through the night's lightning".to_string())
}

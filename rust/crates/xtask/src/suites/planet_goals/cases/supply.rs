//! Goals fed by patches, belts and fluids.
use super::*;

/// A scripted iron patch for the fitting fixtures: every iron tile within 230 of home removed, then `body` (Lua, with `put(x, y)`
/// making an iron tile of 20,000 on free land and `s` the surface) run.
pub(super) fn patch_fixture(what: &str, body: &str) -> String {
    tpl(
        concat!(
            r#"local s = game.surfaces.nauvis for _, r in pairs(s.find_entities_filtered{name = "iron-ore", position = {0, 0}, radius = 230}) do r.destroy() end "#,
            r#"local n = 0 local function put(x, y) if s.count_entities_filtered{area = {{x, y}, {x + 1, y + 1}}, type = "resource"} == 0 "#,
            r#"and s.count_tiles_filtered{area = {{x, y}, {x + 1, y + 1}}, collision_mask = "water_tile"} == 0 then s.create_entity{name = "iron-ore", position = {x + 0.5, y + 0.5}, amount = 20000} n = n + 1 end end "#,
            r#"@body@ storage.sources_seen = nil rcon.print("iron within 230 removed; @what@ of " .. n .. " iron tiles made")"#,
        ),
        &[("body", &body), ("what", &what)],
    )
}

pub(super) fn patch_made(what: &str, out: &str) -> R<()> {
    if is_match(r"of [1-9]\d+ iron tiles", out) {
        Ok(())
    } else {
        Err(format!("The {what} fixture couldn't be set up: {out}"))
    }
}

pub(super) fn belt_watch(state: &mut State, p: &mut Value, _min: f64) {
    state.belt_hand += p["hand"].as_f64().unwrap_or(0.0);
}

pub(super) fn belt_run(
    planet: &'static str,
    item: &'static str,
    per_minute: i64,
    opts: BeltOpts,
) -> Run {
    Run {
        minutes: Some(45.0),
        probe: Some(BELT_PROBE.into()),
        after: Some(After::Belt(opts)),
        watch: Some(belt_watch),
        ..run(
            planet,
            item,
            per_minute,
            &format!(
                "COMPLETE, a belt line: {per_minute}/min measured into its chests over a game minute, lanes apart, fuel chest refilled"
            ),
            complete,
        )
    }
}

pub(super) fn far_coal_expect(g: &Got) -> Option<String> {
    let c = g.created;
    if !or(&c["fed"], "").contains("fuel from its own coal drills") {
        return Some(format!(
            "wanted fuel drills planned, got {} | {}",
            s(&c["fed"]),
            s(&c["why_by_hand"])
        ));
    }
    if g.status != "BLOCKED" {
        return Some(format!("wanted BLOCKED, got {} {}", g.status, g.reason));
    }
    if !g.reason.contains("NO_FUEL_SITE")
        || !is_match(
            r"more than the [\d.]+/s the engineer can keep in by hand: ask for at most [\d.]+/s",
            g.reason,
        )
        || !g
            .reason
            .contains("no coal patch within 20 tiles of a belt line's head")
    {
        return Some(format!(
            "wanted NO_FUEL_SITE naming the limit and the reach, got {}",
            g.reason
        ));
    }
    None
}

pub(super) fn wood_probe() -> String {
    concat!(
        r#"local s = storage.engineers[0].entity.surface local f = game.forces.player local labs, fueled = 0, 0 "#,
        r#"for _, l in pairs(s.find_entities_filtered{type = "lab", force = f}) do labs = labs + 1 local fi = l.get_fuel_inventory() if fi and not fi.is_empty() then fueled = fueled + 1 end end "#,
        r#"local made = 0 for _, m in pairs(s.find_entities_filtered{type = "assembling-machine", force = f}) do local r = m.get_recipe() if r and r.name == "wood-science-pack" then made = made + m.products_finished end end "#,
        r#"local rec = storage.engineers[0] "#,
        r#"rcon.print(helpers.table_to_json({researched = f.technologies["burner-automation"].researched, labs = labs, fueled = fueled, made = made, "#,
        r#"peat = rec.entity.get_item_count("peat"), job = rec.job and rec.job.describe or "-"}))"#,
    )
    .into()
}

pub(super) fn wood_watch(state: &mut State, p: &mut Value, min: f64) {
    let peat = num(&p["peat"]);
    if state.wood_last_peat >= 0.0
        && peat > state.wood_last_peat
        && or(&p["job"], "").contains("wood")
    {
        state.wood_peat += peat - state.wood_last_peat;
    }
    state.wood_last_peat = peat;
    if num(&p["made"]) > 0.0 && state.first_pack.is_none() {
        state.first_pack = Some(min);
        println!(
            "  first machine-made wood pack at {min:.1} game min (peat while gathering wood so far: {})",
            state.wood_peat
        );
    }
    p["peat_while_wood"] = json!(state.wood_peat as i64);
    p["first_pack_min"] = json!(state.first_pack);
}

pub(super) fn wood_expect(g: &Got) -> Option<String> {
    let p = g.probe;
    if g.wood_peat >= WOOD_PEAT_MAX {
        return Some(format!(
            "{} peat came in while gathering wood (wanted under {WOOD_PEAT_MAX}: wood from trees)",
            g.wood_peat
        ));
    }
    if !truthy(&p["researched"]) {
        return Some(format!(
            "burner-automation not researched (labs {}, fueled {}; {} {})",
            s(&p["labs"]),
            s(&p["fueled"]),
            g.status,
            g.reason
        ));
    }
    if !positive(&p["labs"]) {
        return Some("no lab built".into());
    }
    if !positive(&p["made"]) {
        return Some(format!(
            "no wood packs made by assemblers yet ({} {})",
            g.status, g.reason
        ));
    }
    if let Some(at) = g.first_pack.filter(|at| *at > WOOD_FIRST_PACK) {
        return Some(format!(
            "the first machine-made pack came at {at:.1} game min (wanted under {WOOD_FIRST_PACK})"
        ));
    }
    produces(g)
}

pub(super) fn obsidiax_auto(g: &Got) -> Option<String> {
    if g.plants_lost > 0 {
        return Some(format!(
            "{} rock plants destroyed while still growing",
            g.plants_lost
        ));
    }
    if !is_match(HARVESTS, &or(&g.created["fed"], "")) {
        return Some(format!(
            "wanted fed to say it harvests existing plants, got {}",
            s(&g.created["fed"])
        ));
    }
    produces(g)
}

pub(super) fn obsidiax_fluid(g: &Got) -> Option<String> {
    let c = g.created;
    if c["status"] != "ACTIVE" {
        return Some(format!(
            "wanted an ACTIVE goal, got {} {}",
            s(&c["status"]),
            s(&c["reason"])
        ));
    }
    if !or(&c["fed"], "").starts_with("by its own pump (an obsidiax-offshore-pump on lava") {
        return Some(format!("wanted fed by its own pump, got {}", s(&c["fed"])));
    }
    let p = g.probe;
    if num(&p["farms"]) > 0.0 {
        return Some(format!("a farm goal was made ({})", s(&p["farms"])));
    }
    if !truthy(&p["pump"]) {
        return Some(format!("no pump yet ({} {})", g.status, g.reason));
    }
    if p["source"] != "lava" {
        return Some(format!("the pump pumps {}, not lava", s(&p["source"])));
    }
    if !positive(&p["pipes"]) {
        return Some("no pipes".into());
    }
    if !truthy(&p["foundry"]) {
        return Some("no ice foundry yet".into());
    }
    if truthy(&p["frozen"]) {
        return Some("the ice foundry is frozen".into());
    }
    if num(&p["cold_parts"]) > 0.0 {
        return Some(format!(
            "{} parts of the line freeze here and aren't kept warm",
            s(&p["cold_parts"])
        ));
    }
    if p["built"] != "COMPLETE" {
        return Some(format!(
            "BUILD isn't complete: {} {} ({} {})",
            s(&p["built"]),
            or(&p["build_reason"], ""),
            g.status,
            g.reason
        ));
    }
    if g.status != "COMPLETE" {
        return Some(format!(
            "wanted COMPLETE (VERIFY counts this foundry's output), got {} {}",
            g.status, g.reason
        ));
    }
    produces(g)
}

pub(super) fn fulgora_fluid(g: &Got) -> Option<String> {
    let c = g.created;
    if c["status"] != "ACTIVE" {
        return Some(format!(
            "wanted an ACTIVE goal, got {} {}",
            s(&c["status"]),
            s(&c["reason"])
        ));
    }
    if !or(&c["fed"], "")
        .starts_with("by its own pump (an offshore-pump on heavy-oil, piped to the chemical-plant)")
    {
        return Some(format!(
            "wanted fed by its own pump on heavy-oil, got {}",
            s(&c["fed"])
        ));
    }
    let p = g.probe;
    if !truthy(&p["pump"]) {
        return Some(format!("no pump yet ({} {})", g.status, g.reason));
    }
    if p["source"] != "heavy-oil" {
        return Some(format!("the pump pumps {}, not heavy-oil", s(&p["source"])));
    }
    if !truthy(&p["foundry"]) {
        return Some("no chemical plant yet".into());
    }
    produces(g)
}

pub(super) fn fulgora_import(g: &Got) -> Option<String> {
    let c = g.created;
    let ask = &c["ask_owner"];
    let fuel = &ask["item"];
    if c["status"] != "BLOCKED" || !or(&c["reason"], "").contains("NEEDS_IMPORT") {
        return Some(format!(
            "wanted BLOCKED NEEDS_IMPORT, got {} {}",
            s(&c["status"]),
            s(&c["reason"])
        ));
    }
    if !truthy(fuel)
        || ask["count"].as_f64().is_none_or(|n| n < 1.0)
        || list(&ask["planets"]).is_empty()
    {
        return Some(format!(
            "wanted ask_owner with a fuel, a count and planets, got {}",
            wire::stringify(ask)
        ));
    }
    let reason = or(&c["reason"], "");
    if !is_match(
        &format!("stone-furnace needs chemical fuel.*needs {}", s(fuel)),
        &reason,
    ) {
        return Some(format!(
            "the reason names the furnace and the fuel {}: {reason}",
            s(fuel)
        ));
    }
    if !reason.contains("mine fulgoran-ruin-vault to unlock recycling") {
        return Some(format!("wanted the vault hint: {reason}"));
    }
    if c["research_needed"].as_f64().unwrap_or(0.0) > 0.0 {
        return Some(format!(
            "wanted no research plan, got {}",
            s(&c["research_needed"])
        ));
    }
    None
}

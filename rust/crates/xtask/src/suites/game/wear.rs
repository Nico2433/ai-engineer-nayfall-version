//! A craft that takes what it wears: it comes off, the new one goes on, and whatever interrupts puts the old one back with
//! everything in it (scripts/crew/gear_swap.lua).
use super::*;
use crate::suites::util::{modj, wait_ticks};

/// What it has on and in the pack, in the grid and on the ground.
pub(crate) const LOOK: &str = "local rec = storage.engineers[0] local e = rec.entity local main = e.get_main_inventory() \
    local a = e.get_inventory(defines.inventory.character_armor)[1] local grid = {} \
    for _, q in ipairs(a.valid_for_read and a.grid and a.grid.equipment or {}) do grid[q.name] = (grid[q.name] or 0) + 1 end \
    local function n(name) return main.get_item_count(name) end \
    rcon.print(helpers.table_to_json({armor = a.valid_for_read and a.name or '', grid = grid, holmium = n('holmium-plate'), \
    old = n('power-armor-mk2'), new = n('mech-armor'), exo = n('exoskeleton-equipment'), port = n('personal-roboport-equipment'), \
    ground = e.surface.count_entities_filtered{type = 'item-entity', position = e.position, radius = 40}, \
    crafting = e.crafting_queue_size}))";

/// A power armor mk2 worn with equipment in it, and everything else a `recipe` takes in the pack.
pub(crate) fn dress(recipe: &str, armor: &str) -> String {
    format!(
        "local rec = storage.engineers[0] local e = rec.entity mod('crafts').cancel(rec, 'all') mod('crafts').resume(rec) e.clear_items_inside() \
         for _, x in pairs(e.surface.find_entities_filtered{{force = 'enemy', position = e.position, radius = 100}}) do x.destroy() end \
         for _, x in pairs(e.surface.find_entities_filtered{{type = 'item-entity', position = e.position, radius = 40}}) do x.destroy() end \
         local f = e.force for _, r in pairs({{'mech-armor', 'personal-roboport-mk2-equipment'}}) do f.recipes[r].enabled = true end \
         local a = e.get_inventory(defines.inventory.character_armor)[1] {armor} \
         for _, i in pairs(f.recipes['{recipe}'].ingredients) do if i.name ~= 'power-armor-mk2' then e.insert{{name = i.name, count = i.amount}} end end \
         rcon.print('{{}}')"
    )
}

pub(crate) const WORN: &str = "a.set_stack{name = 'power-armor-mk2'} for _, q in ipairs({'exoskeleton-equipment', 'exoskeleton-equipment', \
    'personal-roboport-equipment', 'solar-panel-equipment', 'energy-shield-equipment'}) do a.grid.put{name = q} end";

/// Until nothing is left in the crafting queue. (Not by `crafting_done`: the one of a craft that was ended is still unread.)
async fn made(c: &Ctx<'_>) -> R<()> {
    for _ in 0..200 {
        wait_ticks(c.server, 60).await?;
        if modj(c.server, LOOK).await?["crafting"] == json!(0) {
            return Ok(());
        }
    }
    Err("the craft never ended".into())
}

pub(super) async fn a_craft_takes_what_it_wears(c: &Ctx<'_>) -> R<()> {
    // (The recipes that take a worn thing here are Space Age's: mech armor takes the power armor mk2.)
    if !crate::suites::util::space_age() {
        println!("game/wear: needs TEST_SPACE_AGE=1");
        return Ok(());
    }
    let look = || modj(c.server, LOOK);
    let craft = || c.game.tool("craft", json!({"recipe": "mech-armor"}));
    let kept = |got: &Value| {
        got["armor"] == json!("power-armor-mk2")
            && got["grid"]["exoskeleton-equipment"] == json!(2)
            && got["grid"]["personal-roboport-equipment"] == json!(1)
            && got["ground"] == json!(0)
    };

    // Held materials, the old one worn: taken off for the craft, and the new one on at its end with what the grid had.
    modj(c.server, &dress("mech-armor", WORN)).await?;
    let out = c.tool("craft", json!({"recipe": "mech-armor"})).await?;
    check!("game/wear-craft", out["crafting"] == json!(1), "{out}");
    let got = look().await?;
    check!(
        "game/wear-off",
        got["armor"] == json!("") && got["ground"] == json!(0),
        "{got}"
    );
    made(c).await?;
    let got = look().await?;
    check!(
        "game/wear-on",
        got["armor"] == json!("mech-armor")
            && got["grid"]["exoskeleton-equipment"] == json!(2)
            && got["grid"]["personal-roboport-equipment"] == json!(1)
            && got["old"] == json!(0)
            && got["ground"] == json!(0),
        "{got}"
    );

    // Stop: the old one goes back on, with everything.
    modj(c.server, &dress("mech-armor", WORN)).await?;
    c.tool("craft", json!({"recipe": "mech-armor"})).await?;
    c.tool("stop", json!({"crafting": true})).await?;
    let got = look().await?;
    check!(
        "game/wear-stop",
        kept(&got) && got["holmium"] == json!(200),
        "{got}"
    );

    // Enemies come while it is without it: the craft ends and the old one goes back on.
    modj(c.server, &dress("mech-armor", WORN)).await?;
    c.tool("craft", json!({"recipe": "mech-armor"})).await?;
    let spawn = "local e = storage.engineers[0].entity e.surface.create_entity{name = 'biter-spawner', \
        position = {e.position.x + 30, e.position.y}, force = 'enemy'} rcon.print('{}')";
    modj(c.server, spawn).await?;
    wait_ticks(c.server, 90).await?;
    let got = look().await?;
    check!(
        "game/wear-attack",
        kept(&got) && got["holmium"] == json!(200),
        "{got}"
    );
    // And it isn't begun with them there.
    let no = craft().await?;
    check!(
        "game/wear-enemies",
        !no.ok && no.error.contains("enemies are about"),
        "{}",
        no.error
    );

    // Kept on when the craft is for someone else; no room; a quality hand-crafting can't take.
    modj(c.server, &dress("mech-armor", WORN)).await?;
    let no = c
        .game
        .tool("craft", json!({"recipe": "mech-armor", "worn": false}))
        .await?;
    check!(
        "game/wear-keep",
        !no.ok && no.error.contains("you wear"),
        "{}",
        no.error
    );
    modj(c.server, "local e = storage.engineers[0].entity while e.get_main_inventory().insert{name = 'wooden-chest', count = 50} > 0 do end rcon.print('{}')").await?;
    let no = craft().await?;
    check!(
        "game/wear-room",
        !no.ok && no.error.contains("no room"),
        "{}",
        no.error
    );
    let rare = WORN.replace(
        "{name = 'power-armor-mk2'}",
        "{name = 'power-armor-mk2', quality = 'rare'}",
    );
    modj(c.server, &dress("mech-armor", &rare)).await?;
    let no = craft().await?;
    check!(
        "game/wear-quality",
        !no.ok && no.error.contains("rare quality"),
        "{}",
        no.error
    );
    let got = look().await?;
    check!("game/wear-untouched", kept(&got), "{got}");

    // A piece of the grid: a later mark takes it, and goes where it was.
    modj(c.server, &dress("personal-roboport-mk2-equipment", WORN)).await?;
    modj(c.server, "local e = storage.engineers[0].entity e.get_main_inventory().remove{name = 'personal-roboport-equipment', count = 1} rcon.print('{}')").await?;
    c.tool(
        "craft",
        json!({"recipe": "personal-roboport-mk2-equipment"}),
    )
    .await?;
    made(c).await?;
    let got = look().await?;
    check!(
        "game/wear-piece",
        got["grid"]["personal-roboport-mk2-equipment"] == json!(1)
            && got["grid"]["personal-roboport-equipment"].is_null()
            && got["grid"]["exoskeleton-equipment"] == json!(2)
            && got["armor"] == json!("power-armor-mk2"),
        "{got}"
    );

    // `arm` says it can be had and has it: the same answer as `craft`.
    modj(c.server, &dress("mech-armor", WORN)).await?;
    let said = c.tool("defense", json!({"action": "arm"})).await?;
    check!(
        "game/wear-arm",
        said["crafting"].to_string().contains("mech-armor"),
        "{said}"
    );
    made(c).await?;
    let got = look().await?;
    check!(
        "game/wear-arm-on",
        got["armor"] == json!("mech-armor") && got["ground"] == json!(0),
        "{got}"
    );
    // The slots its armor gives, full, with room for what comes off only before them: nothing is dropped or lost as they go.
    modj(c.server, &dress("mech-armor", WORN)).await?;
    let fill = "local main = storage.engineers[0].entity.get_main_inventory() local filled = {} \
        for i = 1, #main do if not main[i].valid_for_read then main[i].set_stack{name = 'iron-ore'} filled[#filled + 1] = i end end \
        for k = 1, 38 do main[filled[k]].clear() end \
        rcon.print(helpers.table_to_json({ore = main.get_item_count('iron-ore'), size = #main}))";
    let full = modj(c.server, fill).await?;
    let ore = "local e = storage.engineers[0].entity local main = e.get_main_inventory() \
        rcon.print(helpers.table_to_json({ore = main.get_item_count('iron-ore'), size = #main, \
        ground = e.surface.count_entities_filtered{type = 'item-entity', position = e.position, radius = 40}}))";
    c.tool("craft", json!({"recipe": "mech-armor"})).await?;
    let got = modj(c.server, ore).await?;
    check!(
        "game/wear-full-off",
        got["ore"] == full["ore"]
            && got["ground"] == json!(0)
            && got["size"].as_u64() < full["size"].as_u64(),
        "{full} {got}"
    );
    c.tool("stop", json!({"crafting": true})).await?;
    let got = modj(c.server, ore).await?;
    check!(
        "game/wear-full-back",
        got["ore"] == full["ore"] && got["ground"] == json!(0) && got["size"] == full["size"],
        "{full} {got}"
    );
    let got = look().await?;
    check!("game/wear-full-kept", kept(&got), "{got}");
    modj(
        c.server,
        "mod('crafts').resume(storage.engineers[0]) rcon.print('{}')",
    )
    .await?;

    // A gun in its slot is worn too: not taken for something that is no better; with worn=true it is, and Stop puts it back.
    // (The recipe that takes a gun here, the rocket turret, can only be made on Gleba.)
    let to_gleba = "local e = storage.engineers[0].entity local s = game.planets.gleba.create_surface() \
        s.request_to_generate_chunks({0, 0}, 2) s.force_generate_chunk_requests() \
        e.teleport(s.find_non_colliding_position('character', {0, 0}, 64, 1), s) rcon.print('{}')";
    let back = modj(c.server, "local e = storage.engineers[0].entity \
        rcon.print(helpers.table_to_json({surface = e.surface.name, x = e.position.x, y = e.position.y}))")
    .await?;
    modj(c.server, to_gleba).await?;
    modj(
        c.server,
        &dress("rocket-turret", "f.recipes['rocket-turret'].enabled = true"),
    )
    .await?;
    // (The game puts one of them in the slot by itself as they are handed over.)
    let held = "local e = storage.engineers[0].entity local g = e.get_inventory(defines.inventory.character_guns)[1] \
        if not g.valid_for_read then e.get_main_inventory().remove{name = 'rocket-launcher', count = 1} \
        g.set_stack{name = 'rocket-launcher'} end rcon.print('{}')";
    modj(c.server, held).await?;
    let slot = "local g = storage.engineers[0].entity.get_inventory(defines.inventory.character_guns)[1] \
        rcon.print(helpers.table_to_json({gun = g.valid_for_read and (g.name .. ' ' .. g.count) or ''}))";
    let no = c
        .game
        .tool("craft", json!({"recipe": "rocket-turret"}))
        .await?;
    check!(
        "game/wear-gun-kept",
        !no.ok && no.error.contains("rocket-launcher you wear"),
        "{}",
        no.error
    );
    let got = modj(c.server, slot).await?;
    check!(
        "game/wear-gun-in",
        got["gun"] == json!("rocket-launcher 1"),
        "{got}"
    );
    c.tool("craft", json!({"recipe": "rocket-turret", "worn": true}))
        .await?;
    let got = modj(c.server, slot).await?;
    check!("game/wear-gun-off", got["gun"] == json!(""), "{got}");
    c.tool("stop", json!({"crafting": true})).await?;
    let got = modj(c.server, slot).await?;
    check!(
        "game/wear-gun-back",
        got["gun"] == json!("rocket-launcher 1"),
        "{got}"
    );
    modj(
        c.server,
        "local rec = storage.engineers[0] mod('crafts').resume(rec) rec.entity.clear_items_inside() rcon.print('{}')",
    )
    .await?;
    let home = format!(
        "storage.engineers[0].entity.teleport({{{}, {}}}, {}) rcon.print('{{}}')",
        back["x"], back["y"], back["surface"]
    );
    modj(c.server, &home).await?;
    Ok(())
}

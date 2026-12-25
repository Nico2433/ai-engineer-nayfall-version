//! The audit's cases of one owner for rates and for "research this first": the callers that worked them out their own way.
use super::{HEAD, case, wanted};
use crate::server::Server;
use crate::suites::util::modl;
use crate::{R, check};

/// A block's step, its watch and the bus budget count productivity the rates' way: research on top of a machine's own and its
/// modules', and nothing of it on a catalyst.
pub(super) async fn block_bonus(server: &Server) -> R<()> {
    // Kovarex gives 41 of U-235 with 40 of them catalyst: half as much again adds half of one.
    case(
        server,
        "catalyst",
        r#"local r = f.recipes["kovarex-enrichment-process"] local was = r.productivity_bonus r.productivity_bonus = 0.5
        local step = mod('block_facts').step("uranium-235", r.name, "centrifuge", f)
        r.productivity_bonus = was
        assert(math.abs(step.yield - 41.5) < 0.001, "yield " .. step.yield)"#,
    )
    .await?;
    case(
        server,
        "module_yield",
        r#"local m = put("assembling-machine-3", 30.5, 30.5) m.set_recipe("iron-gear-wheel")
        m.get_module_inventory().insert{name = "productivity-module-3", count = 4}
        local out = mod('block_facts').entity(m, {x = 0, y = 0})
        m.destroy()
        assert(math.abs(out.step.yield - 1.4) < 0.001, "yield " .. out.step.yield)"#,
    )
    .await?;
    case(
        server,
        "watch_bonus",
        r#"local r = f.recipes["iron-gear-wheel"] local was = r.productivity_bonus r.productivity_bonus = 0.5
        local m = put("assembling-machine-1", 30.5, 30.5) m.set_recipe(r.name) m.products_finished = 30
        local b = {todo = {{name = m.name, position = m.position, recipe = r.name}}, product_recipe = r.name, goal = r.name,
          takes = {["iron-plate"] = true}, site = {taps = {branches = {}}}}
        local _, used = mod('block_watch').look(b, rec)
        r.productivity_bonus = was m.destroy()
        assert(math.abs(used["iron-plate"] - 40) < 0.001, "used " .. tostring(used["iron-plate"]))"#,
    )
    .await?;
    case(
        server,
        "budget_bonus",
        r#"local r = f.recipes["iron-gear-wheel"] local was = r.productivity_bonus r.productivity_bonus = 0.5
        local m = put("assembling-machine-1", 30.5, 30.5) m.set_recipe(r.name) m.products_finished = 30
        local search = {pass = 2, at = 1, started = game.tick - 3600, metered = true, meter = {t0 = game.tick - 3600, lines = {}},
          on = {["iron-plate"] = {lines = {}, capacity = 100}}, taken = {}, made = {}, could = {}, asked = {}, smelted = {}, promised = {},
          watched = {{e = m, recipe = r.name, at = 0, tick = game.tick - 3600}}}
        mod('bus_budget').step(search)
        r.productivity_bonus = was m.destroy()
        -- 30 crafts in a minute, half a craft a second, one and a half plates each with the bonus: two plates of iron each.
        assert(math.abs(search.total["iron-plate"].taken - 2 / 3) < 0.001, serpent.line(search.total))"#,
    )
    .await
}

/// `take` waits for what the machine can make of what is in it, productivity counted: ten ore in an electric furnace with two
/// productivity modules is twelve plates (it left with ten). The kit is off: it makes magazines of spare plates as soon as they are
/// in the pack, before or after the pack is looked at.
pub(super) async fn take_bonus(server: &Server) -> R<()> {
    if !wanted("take_bonus") {
        return Ok(());
    }
    let said = modl(
        server,
        &format!(
            "{HEAD} for _, x in pairs(s.find_entities_filtered{{area = {{{{-40, -40}}, {{40, 40}}}}}}) do if x ~= e then x.destroy() end end \
             mod('jobs').stop(rec) e.clear_items_inside() e.teleport({{0, 0}}) rec.defense = rec.defense or {{}} rec.defense.kit_on = false put('electric-energy-interface', 8, 0) put('substation', 6, 0) \
             local m = put('electric-furnace', 2.5, 0.5) rec.built = rec.built or {{}} rec.built[m.unit_number] = m m.get_module_inventory().insert{{name = 'productivity-module-3', count = 2}} \
             m.insert{{name = 'iron-ore', count = 10}} mod('jobs').start(rec, 'take', {{item = 'iron-plate', count = 50, x = 2.5, y = 0.5}}, {{}}) rcon.print('ok')"
        ),
    )
    .await?;
    check!("audit", said.trim() == "ok", "take_bonus: {said}");
    let got = server
        .until("the take to end", 120.0, async || {
            let t = modl(server, &format!("{HEAD} if rec.job then rcon.print('') return end rcon.print(e.get_item_count('iron-plate') .. ' ' .. serpent.line(rec.last_end))")).await?;
            Ok((!t.trim().is_empty()).then_some(t))
        })
        .await?;
    modl(
        server,
        &format!("{HEAD} rec.defense.kit_on = nil rcon.print(1)"),
    )
    .await?;
    check!("audit", got.starts_with("12 "), "take_bonus: {got}");
    println!("ok take_bonus");
    Ok(())
}

/// "Research X first" names a technology that can be researched (`knowledge/tech`): a disabled one was named too.
pub(super) async fn research_first(server: &Server) -> R<()> {
    case(
        server,
        "locked_hint",
        r#"local t, r = f.technologies["landfill"], f.recipes["landfill"]
        local before = f.technologies["logistic-science-pack"]
        for x = 8, 11 do for y = 8, 11 do s.create_entity{name = "stone", position = {x + 0.5, y + 0.5}, amount = 500} end end
        r.enabled = false t.researched = false before.researched = false r.enabled = false
        local open = mod('goals').how_to_get(rec, "landfill")
        before.enabled = false
        local shut = mod('goals').how_to_get(rec, "landfill")
        before.enabled, before.researched, t.researched, r.enabled = true, true, true, true
        for _, x in pairs(s.find_entities_filtered{name = "stone"}) do x.destroy() end
        assert(open:find("research landfill", 1, true), open)
        assert(not shut:find("research landfill", 1, true), "a technology behind a disabled one is named: " .. shut)"#,
    )
    .await?;
    case(
        server,
        "ammo_hint",
        r#"local t, r = f.technologies["rocketry"], f.recipes["rocket"]
        t.researched = false r.enabled = false
        local open = mod('defense_ammo').why_not(e, "rocket")
        t.enabled = false r.enabled = false
        local shut = mod('defense_ammo').why_not(e, "rocket")
        t.enabled, t.researched, r.enabled = true, true, true
        assert(open:find("research rocketry", 1, true), open)
        assert(shut:find("isn't researched", 1, true) and not shut:find("rocketry", 1, true), "a disabled technology is named: " .. shut)"#,
    )
    .await
}

/// A recipe's products are told by what one craft gives on average (`core/proto.average`): a 0.7% product read as 1.
pub(super) async fn chance_told(server: &Server) -> R<()> {
    case(
        server,
        "chance_told",
        r#"local out = mod('tools').run(0, "recipes", {item = "uranium-235"})
        for _, r in ipairs(out.recipes) do
          if r.recipe == "uranium-processing" then assert(math.abs(r.makes - 0.007) < 0.0001, serpent.line(r)) return end
        end
        error(serpent.line(out))"#,
    )
    .await
}

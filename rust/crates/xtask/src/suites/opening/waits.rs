//! The fixed opening where a mod makes it wait: a technology before steam power's that unlocks by doing, and a burner drill
//! with a part made from wood.

use crate::harness::Session;
use crate::server::{Server, StartOptions};
use crate::suites::ports;
use crate::suites::util::{modl, space_age};
use crate::{R, check};
use serde_json::json;

fn fixture(name: &str, data: &str) -> (String, Vec<(String, String)>) {
    let info = json!({"name": name, "version": "0.0.1", "title": name, "author": "test", "factorio_version": "2.1"});
    (
        name.into(),
        vec![
            ("info.json".into(), info.to_string()),
            ("data.lua".into(), data.into()),
        ],
    )
}

pub async fn run(s: &Session) -> R<()> {
    // Krastorio 2's shape: steam power waits for a technology that unlocks by crafting ten gears.
    let core = "data:extend{{type = 'technology', name = 't112-core', icon = '__base__/graphics/icons/iron-gear-wheel.png', icon_size = 64, \
          research_trigger = {type = 'craft-item', item = 'iron-gear-wheel', count = 10}}} \
        local t = data.raw.technology['steam-power'] t.prerequisites = t.prerequisites or {} table.insert(t.prerequisites, 't112-core')";
    // Lignumis's shape: the burner drill takes lumber (two wood each), and gears and boards that use lumber up too.
    let lumber = "local function part(name, ingredients, results) local x = table.deepcopy(data.raw.item['iron-plate']) x.name = name \
          data:extend{x, {type = 'recipe', name = name, categories = {'crafting'}, allow_as_intermediate = true, ingredients = ingredients, \
          results = {{type = 'item', name = name, amount = results}}}} end \
        local function i(name, n) return {type = 'item', name = name, amount = n} end \
        part('t113-lumber', {i('wood', 2)}, 1) part('t113-gear', {i('t113-lumber', 1)}, 1) \
        part('t113-board', {i('t113-lumber', 1), i('iron-stick', 2)}, 2) data.raw.recipe['iron-stick'].enabled = true \
        local d = data.raw.recipe['burner-mining-drill'].ingredients \
        for _, x in ipairs{i('t113-lumber', 2), i('t113-gear', 2), i('t113-board', 2)} do d[#d + 1] = x end";
    for (name, data, trigger) in [("t113", lumber, false), ("t112", core, true)] {
        let mut o = StartOptions::port(ports::TRAVEL);
        o.fixture_mods.push(fixture(name, data));
        o.space_age = space_age();
        s.server(o, async |server: &Server| {
            start(server).await?;
            if trigger {
                prerequisite(server).await
            } else {
                drill_by_hand(server).await
            }
        })
        .await?;
    }
    Ok(())
}

async fn start(server: &Server) -> R<()> {
    server.mod_lua("rcon.print(1)").await?;
    server
        .mod_lua("game.surfaces.nauvis.peaceful_mode = true for _, x in pairs(game.surfaces.nauvis.find_entities_filtered{force = 'enemy'}) do x.destroy() end game.speed = 20 rcon.print(1)")
        .await?;
    server
        .game("opening")
        .test_spawn(Some((0.0, 0.0)), None, None)
        .await?;
    Ok(())
}

/// Every place of the fixed opening that waits for a locked part says the technology that comes first and works on it: the
/// trigger done by doing it.
async fn prerequisite(server: &Server) -> R<()> {
    let said = modl(server, "local rec = storage.engineers[0] local e = rec.entity e.clear_items_inside() e.insert{name = 'iron-plate', count = 40} \
        e.insert{name = 'burner-mining-drill', count = 1} mod('autopilot').survey(rec) rec.auto.home = rec.auto.home or {x = 0, y = 0} \
        local techs = mod('tech') local out = {} \
        for _, p in ipairs({{'steam', 'autopilot_steam', 'steam', 'offshore-pump'}, {'coal belt', 'autopilot_coal', 'coal_belt', 'electric-mining-drill'}, \
            {'lab', 'autopilot_science', 'lab_on_power', 'lab', 'lab'}, {'science', 'autopilot_science', 'science', 'assembling-machine-1'}}) do \
          local first = techs.first(techs.opening(e.force, p[4])).name \
          local a, why = mod(p[2])[p[3]](rec, mod('autopilot').survey(rec), p[5]) \
          if a then mod('jobs').start(rec, a.kind, a.args) elseif not (why and mod('words.init').say(why):find(first, 1, true)) then out[#out + 1] = p[1] .. ': ' .. tostring(why and mod('words.init').say(why)) .. ' (first is ' .. first .. ')' end \
        end rcon.print(table.concat(out, '; '))").await?;
    check!(
        "opening",
        said.trim().is_empty(),
        "waits that don't name what comes first: {said}"
    );
    server
        .until("the trigger technology before steam power", 120.0, async || {
            let t = modl(server, "local rec = storage.engineers[0] local f = rec.entity.force \
                if f.technologies['t112-core'].researched then rcon.print('true') return end \
                if not rec.job then local a = mod('autopilot_steam').steam(rec, mod('autopilot').survey(rec)) if a then mod('jobs').start(rec, a.kind, a.args) end end \
                rcon.print('false')").await?;
            Ok((t.trim() == "true").then_some(()))
        })
        .await?;
    println!("the technology before steam power done by hand");
    Ok(())
}

/// A burner drill that has to be made, its part crafted from wood that has to be felled first: built, not given up.
async fn drill_by_hand(server: &Server) -> R<()> {
    modl(server, "storage.engineers[0].entity.clear_items_inside() mod('bridge_chat').set_busy(0, true) rcon.print(1)").await?;
    let got = server
        .until("the first drills, or a step given up", 240.0, async || {
            let t = modl(server, "local rec = storage.engineers[0] local a = rec.auto or {} \
                local n = #rec.entity.surface.find_entities_filtered{name = 'burner-mining-drill'} \
                local skipped = {} for k in pairs(a.skipped or {}) do skipped[#skipped + 1] = tostring(k) end \
                if n >= 6 or #skipped > 0 then local log = {} for _, l in ipairs(a.log or {}) do log[#log + 1] = l.text end \
                  rcon.print(n .. ' drills; skipped [' .. table.concat(skipped, ', ') .. '] ' .. tostring(a.route) .. ' | ' .. table.concat(log, ' / ')) else rcon.print('') end").await?;
            Ok((!t.trim().is_empty()).then(|| t.trim().to_string()))
        })
        .await?;
    check!(
        "opening",
        got.contains("skipped []") && got.contains("vanilla"),
        "the drill that could be made by hand: {got}"
    );
    println!("drills made by hand: {got}");
    Ok(())
}

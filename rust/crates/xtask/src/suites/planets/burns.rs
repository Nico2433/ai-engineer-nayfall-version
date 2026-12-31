//! What a burner is given where coal is not the fuel (Gleba has none, a pack may take coal's fuel value away), and a trigger's
//! crafts made of what is held before anything more is gathered.
use crate::planets::World;
use crate::server::StartOptions;
use crate::suites::util::wait_ticks;
use crate::{R, check, check_eq};

const PRE: &str = r#"__ai-engineer-nayfall__ local rec = storage.engineers[0] local e = rec.entity local s, f = e.surface, e.force rec.auto = rec.auto or {fails = {}, skip = {}, skipped = {}} rec.auto.home = e.position local function seen() return mod('autopilot').survey(rec) end "#;

/// Gleba: wood is held and there's no coal: the plant and the furnace pairs take wood; and gears are crafted from the plates held
/// at once, the next batch being all that is asked for.
pub(super) async fn check_gleba(w: &World<'_>) -> R<String> {
    let case = "planets/gleba-burns";
    let got = w
        .lua(&format!(
            r#"{PRE}e.clear_items_inside() for n, c in pairs({{wood = 40, ["electric-mining-drill"] = 1, ["stone-furnace"] = 1, ["small-electric-pole"] = 1}}) do e.insert{{name = n, count = c}} end
            local p = e.position local plan = {{line = {{}}, pole = {{x = p.x + 4.5, y = p.y + 4.5}}, drill = {{x = p.x + 6.5, y = p.y + 4.5}}, furnace = {{x = p.x + 6, y = p.y + 7}}}}
            local a, why, steps = mod('autopilot_electric').epair_build(rec, seen(), plan, "probe") local last = steps and steps[#steps]
            rcon.print(tostring(last and last.item or why) .. " " .. tostring(mod('goals').carried_fuel and mod('goals').carried_fuel(prototypes.entity["boiler"], rec, p, 20)))"#
        ))
        .await?;
    check_eq!(
        case,
        got,
        "wood wood",
        "the furnace and the boiler get the wood held"
    );
    // Coal somebody brought is burnt before wood is chopped; with the wood held, the wood.
    let got = w
        .lua(&format!(
            r#"{PRE}e.clear_items_inside() e.insert{{name = "coal", count = 40}} local brought = mod('goals').work_fuel(e, 5) e.insert{{name = "wood", count = 40}} rcon.print(brought .. " " .. mod('goals').work_fuel(e, 5))"#
        ))
        .await?;
    check_eq!(case, got, "coal wood", "the coal held, when it has no wood");
    let stub = r#"{name = "probe", prototype = {research_trigger = {type = "craft-item", item = "iron-gear-wheel", count = 1000}}}"#;
    let got = w
        .lua(&format!(
            r#"{PRE}e.clear_items_inside() e.insert{{name = "iron-plate", count = 10}} local U, A = mod('unlock'), mod('autopilot') local a, why = U.advance(rec, seen(), {stub}, A.H)
            local q = e.crafting_queue_size > 0 and e.crafting_queue[1] rcon.print(tostring(q and q.count))"#
        ))
        .await?;
    check_eq!(case, got, "5", "the plates held are crafted at once");
    let said = w
        .lua(&format!(
            r#"{PRE}while e.crafting_queue_size > 0 do e.cancel_crafting{{index = 1, count = 1000}} end rec.crafts, rec.queued = nil, nil e.clear_items_inside() local U, A = mod('unlock'), mod('autopilot') local asked
            local h = setmetatable({{get_items = function(_, _, list) asked = list[1][2] .. " " .. list[1][1] return nil, "asked" end}}, {{__index = A.H}}) U.advance(rec, seen(), {stub}, h)
            rcon.print(tostring(asked))"#
        ))
        .await?;
    check_eq!(
        case,
        said,
        "100 iron-plate",
        "with nothing held, one batch is asked for"
    );
    Ok("gleba: wood in the furnace and the boiler; held plates crafted first, then a batch".into())
}

/// A pack in which coal is no fuel: it is not the engineer's fuel, and drills are not fed round on it.
pub(super) async fn check_coal_no_fuel(w: &World<'_>) -> R<String> {
    let case = "planets/coal-no-fuel";
    let got = w
        .lua(&format!(
            r#"{PRE}local fuel = mod('goals').fuel_item(s, f) local a, why = mod('autopilot_build').build(rec, seen(), {{kind = "loop", ore = "coal", target = 1, label = "coal loop"}})
            rcon.print(tostring(fuel) .. "|" .. tostring(mod('words.init').made(why)))"#
        ))
        .await?;
    check!(
        case,
        !got.starts_with("coal|") && got.contains("coal doesn't burn"),
        "coal is not taken for fuel: {got}"
    );
    // The coal belt to the boiler, the coal mine for it and the ore lines (their furnaces fed coal) aren't built either.
    let rest = w
        .lua(&format!(
            r#"{PRE}rec.auto.home = e.position local w = mod('autopilot').survey(rec) local _, belt = mod('autopilot_coal').coal_belt(rec, w) belt = belt and mod('words.init').say(belt)
            f.recipes['electric-mining-drill'].enabled = true e.insert{{name = 'electric-mining-drill', count = 4}} e.insert{{name = 'wooden-chest', count = 4}} e.insert{{name = 'small-electric-pole', count = 4}}
            local b = s.create_entity{{name = 'boiler', position = s.find_non_colliding_position('boiler', e.position, 30, 1), force = f}} rec.built = rec.built or {{}} rec.built[b.unit_number] = b w.engine = b
            local a, why = mod('autopilot_steam').coal_mine(rec, w) local lines = mod('autopilot').lines_plan(rec, mod('autopilot').survey(rec))
            rcon.print(tostring(belt) .. "|" .. tostring(a and a.kind or mod('words.init').made(why)) .. "|" .. tostring(mod('words.init').made(lines.why)))"#
        ))
        .await?;
    check_eq!(
        case,
        rest,
        "coal doesn't burn in a boiler|nil|coal doesn't burn in a stone-furnace, and the lines' furnaces are fed coal",
        "no coal belt, coal mine or ore lines"
    );
    Ok(format!("coal no fuel: {got}"))
}

/// Nauvis with no coal anywhere (no ore, no rock that gives it), the trees standing: keep-busy still gets a steam plant up
/// and a lab on it.
pub(super) async fn check_no_coal_ore(w: &World<'_>) -> R<String> {
    let case = "planets/no-coal-ore";
    w.lua(&format!(
        r#"{PRE}s.request_to_generate_chunks({{0, 0}}, 20) s.force_generate_chunk_requests() for _, x in pairs(s.find_entities_filtered{{name = "coal"}}) do x.destroy() end for _, x in pairs(s.find_entities_filtered{{type = "simple-entity"}}) do for _, p in pairs(x.prototype.mineable_properties.products or {{}}) do if p.name == "coal" then x.destroy() break end end end
        storage.fuel_items, storage.sources_seen, storage.fuel_for, storage.had_here = nil, nil, nil, {{}} -- (no event says what a script took away)
        s.peaceful_mode = true for _, x in pairs(s.find_entities_filtered{{force = "enemy"}}) do x.destroy() end mod('net.bridge_chat').set_busy(0, true) game.speed = 60 rcon.print(1)"#
    ))
    .await?;
    let look = format!(
        r#"{PRE}local lab = s.find_entities_filtered{{name = "lab", force = f}}[1] local on = lab and lab.is_connected_to_electric_network() and lab.energy > 0
        rcon.print((on and "up " or "no ") .. string.format("%.0f min, boilers %d, labs %d: %s", game.tick / 3600, s.count_entities_filtered{{name = "boiler", force = f}}, s.count_entities_filtered{{name = "lab", force = f}}, tostring(rec.auto.status)))"#
    );
    let mut said = String::new();
    for _ in 0..600 {
        said = w.lua(&look).await?;
        let minutes: u32 = said
            .split(' ')
            .nth(1)
            .and_then(|m| m.parse().ok())
            .unwrap_or(0);
        if said.starts_with("up") || minutes >= 40 {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(500)).await;
    }
    w.lua("game.speed = 1 rcon.print(1)").await?;
    check!(
        case,
        said.starts_with("up"),
        "a powered lab with no coal on the map: {said}"
    );
    Ok(format!("no coal ore: {said}"))
}

/// A base living on wood: a coal patch far off, never charted, leaves it on wood; one on its map within reach is taken, and
/// asked about again. A slot still holding wood with coal in the pack is left to burn out, no more wood gathered for it.
pub(super) async fn check_wood_base(w: &World<'_>) -> R<String> {
    let case = "planets/wood-base";
    w
        .lua(&format!(
            r#"{PRE}s.request_to_generate_chunks({{0, 0}}, 6) s.force_generate_chunk_requests() for _, x in pairs(s.find_entities_filtered{{name = "coal"}}) do x.destroy() end for _, x in pairs(s.find_entities_filtered{{type = "simple-entity"}}) do x.destroy() end
            local function forget() storage.fuel_items, storage.sources_seen, storage.fuel_for, storage.had_here = nil, nil, nil, {{}} end forget() -- (no event says what a script took away)
            local G = mod('goals') local function again() local c = storage.fuel_items[s.name .. '|' .. f.index] if type(c) == "table" then c.till = 0 end storage.sources_seen = nil return G.fuel_item(s, f) end
            -- (A patch within reach on ground not on the map.)
            f.clear_chart(s) rcon.print(1)"#
        ))
        .await?;
    wait_ticks(w.server, 60).await?;
    // (The same names as above: each command is a chunk of its own.)
    let got = w
        .lua(&format!(
            r#"{PRE}local function forget() storage.fuel_items, storage.sources_seen, storage.fuel_for, storage.had_here = nil, nil, nil, {{}} end forget()
            local G = mod('goals') local function again() local c = storage.fuel_items[s.name .. '|' .. f.index] if type(c) == "table" then c.till = 0 end storage.sources_seen = nil return G.fuel_item(s, f) end
            s.create_entity{{name = "coal", position = {{170.5, 0.5}}, amount = 1000}} local far = G.fuel_item(s, f)
            s.create_entity{{name = "coal", position = {{40.5, 40.5}}, amount = 1000}} f.chart(s, {{{{32, 32}}, {{63, 63}}}}) local near = again()
            -- (Coal of the first look, its patch run out.)
            forget() local first = G.fuel_item(s, f) for _, x in pairs(s.find_entities_filtered{{name = "coal"}}) do x.destroy() end local out = again()
            rcon.print(tostring(mod("core.where").seen_ground(f, s, 170, 0)) .. " " .. far .. " " .. near .. " " .. first .. " " .. out)"#
        ))
        .await?;
    check_eq!(
        case,
        got,
        "false wood coal coal wood",
        "the fuel: a patch off the map, one on it, coal at the first look, its patch gone"
    );
    // Coal is the fuel and there's none in hand: the wood carried goes in before a trip for coal.
    let got = w
        .lua(&format!(
            r#"{PRE}storage.fuel_items[s.name .. '|' .. f.index] = {{fuel = "coal", till = game.tick + 100000}} e.clear_items_inside() e.insert{{name = "wood", count = 40}}
            local p = s.find_non_colliding_position("stone-furnace", e.position, 20, 1, true) local m = s.create_entity{{name = "stone-furnace", position = p, force = f}}
            rec.built = {{[m.unit_number] = m}} local a = mod('autopilot_upkeep').maintenance(rec, seen())
            local o = {{}} for _, st in ipairs(a and a.args and a.args.steps or {{}}) do o[#o + 1] = st.action .. " " .. tostring(st.item) end rcon.print(a and (table.concat(o, ",") .. " | " .. tostring(a.describe)) or "nothing")"#
        ))
        .await?;
    check!(
        case,
        got.contains("insert wood"),
        "the wood held is burnt where coal is the fuel: {got}"
    );
    // What no hand gets from the ground stays in the pack: rocket fuel held for the silo.
    let got = w
        .lua(&format!(
            r#"{PRE}for _, x in pairs(rec.built) do x.destroy() end e.clear_items_inside() e.insert{{name = "rocket-fuel", count = 10}}
            local p = s.find_non_colliding_position("stone-furnace", e.position, 20, 1, true) local m = s.create_entity{{name = "stone-furnace", position = p, force = f}}
            rec.built = {{[m.unit_number] = m}} local a = mod('autopilot_upkeep').maintenance(rec, seen())
            local o = {{}} for _, st in ipairs(a and a.args and a.args.steps or {{}}) do o[#o + 1] = st.action .. " " .. tostring(st.item) end rcon.print(a and (table.concat(o, ",") .. " | " .. tostring(a.describe)) or "nothing")"#
        ))
        .await?;
    check!(
        case,
        !got.contains("rocket-fuel"),
        "made fuel isn't burnt for want of coal: {got}"
    );
    w.lua(&format!(
        r#"{PRE}e.clear_items_inside() e.insert{{name = "wood", count = 40}}"#
    ))
    .await?;
    // (A drill refuses wood: the order to put it in would only fail.)
    let got = w
        .lua(&format!(
            r#"{PRE}for _, x in pairs(rec.built) do x.destroy() end local p = s.find_non_colliding_position("burner-mining-drill", e.position, 20, 1, true) local m = s.create_entity{{name = "burner-mining-drill", position = p, force = f}}
            for dx = -1, 0 do for dy = -1, 0 do s.create_entity{{name = "iron-ore", position = {{m.position.x + dx + 0.5, m.position.y + dy + 0.5}}, amount = 1000}} end end
            rec.built = {{[m.unit_number] = m}} local a = mod('autopilot_upkeep').maintenance(rec, seen())
            local o = {{}} for _, st in ipairs(a and a.args and a.args.steps or {{}}) do o[#o + 1] = st.action .. " " .. tostring(st.item) end rcon.print(a and (table.concat(o, ",") .. " | " .. tostring(a.describe)) or "nothing")"#
        ))
        .await?;
    check!(
        case,
        !got.contains("insert wood"),
        "no wood goes into a drill: {got}"
    );
    let got = w
        .lua(&format!(
            r#"{PRE}storage.fuel_items[s.name .. '|' .. f.index] = {{fuel = "wood", till = game.tick + 100000}} e.clear_items_inside() e.insert{{name = "coal", count = 40}}
            local p = s.find_non_colliding_position("stone-furnace", e.position, 20, 1, true) local m = s.create_entity{{name = "stone-furnace", position = p, force = f}} m.get_fuel_inventory().insert{{name = "wood", count = 2}}
            rec.built = {{[m.unit_number] = m}} local a, why = mod('autopilot_upkeep').maintenance(rec, seen())
            rcon.print(tostring(a and (a.describe or a.kind)) .. " | " .. tostring(why))"#
        ))
        .await?;
    check!(
        case,
        !got.contains("wood"),
        "no wood is gathered while coal is held: {got}"
    );
    Ok(format!("wood base: {got}"))
}

/// Obsidiax: the only coal was in rocks, and they are gone. What older versions kept for good ("coal", as it was found) and what is
/// kept now are both asked again, and with nothing to burn on the world the wood held is what goes into a furnace.
pub(super) async fn check_coal_gone(w: &World<'_>) -> R<String> {
    let case = "planets/coal-gone";
    super::begin(w, case).await?;
    let got = w
        .lua(&format!(
            r#"{PRE}local G = mod('goals')
            for _, x in pairs(s.find_entities_filtered{{name = {{"coal", "huge-rock", "wood-rock-tree"}}}}) do x.destroy() end
            local function forget() storage.sources_seen, storage.fuel_for, storage.had_here = nil, nil, {{}} end -- (no event says what a script took away)
            e.clear_items_inside() e.insert{{name = "wood", count = 40}} storage.fuel_items = nil forget()
            local rock = s.create_entity{{name = "huge-rock", position = s.find_non_colliding_position("huge-rock", e.position, 30, 1)}}
            local found = G.fuel_item(s, f)
            rock.destroy() forget() local c = storage.fuel_items[s.name .. '|' .. f.index] if type(c) == "table" then c.till = 0 end
            local after = G.work_fuel(e, 5)
            storage.fuel_items[s.name .. '|' .. f.index] = "coal" forget() local old = G.work_fuel(e, 5)
            local p = s.find_non_colliding_position("stone-furnace", e.position, 20, 1, true) local m = s.create_entity{{name = "stone-furnace", position = p, force = f}}
            rec.built = {{[m.unit_number] = m}} local a, why = mod('autopilot_upkeep').maintenance(rec, seen())
            local o = {{}} for _, st in ipairs(a and a.args and a.args.steps or {{}}) do o[#o + 1] = st.action .. " " .. tostring(st.item) end
            m.destroy() rec.built = {{}}
            rcon.print(found .. " " .. after .. " " .. old .. " | " .. table.concat(o, ",") .. " | " .. tostring(a and a.describe or why))"#
        ))
        .await?;
    check!(
        case,
        got.starts_with("coal wood wood | insert wood"),
        "coal from a rock, the rock gone: the wood held goes into the furnace: {got}"
    );
    // How long each way's answer is kept: what's found by the map 30 s, what only the search among all that can be made found 5
    // minutes, the stand-in 30 s. (The searches are stood in for.)
    let kept = w
        .lua(&format!(
            r#"{PRE}local S, R = mod('knowledge.sources'), mod('knowledge.reach') local there, start, dear = S.there, S.start_fuel, R.fuel_for
            local function kept(a, b) S.there = function() return false end S.start_fuel = function() return a end R.fuel_for = function() return b end
              storage.fuel_items = nil mod('goals').fuel_item(s, f) return storage.fuel_items[s.name .. '|' .. f.index].till - game.tick end
            local ok, out = pcall(function() return kept("wood") .. " " .. kept(nil, "wood") .. " " .. kept() end)
            S.there, S.start_fuel, R.fuel_for = there, start, dear storage.fuel_items = nil rcon.print(ok and out or out)"#
        ))
        .await?;
    check_eq!(
        case,
        kept,
        "1800 18000 1800",
        "how long a fuel found is kept"
    );
    Ok(format!("coal gone: {got}"))
}

/// The pack: coal without a fuel value.
pub(super) fn coal_no_fuel(o: &mut StartOptions) {
    let name = "aie-test-coal-no-fuel";
    o.fixture_mods = vec![(
        name.into(),
        vec![
            (
                "info.json".into(),
                serde_json::json!({"name": name, "version": "1.0.0", "title": name, "author": "test",
                    "factorio_version": "2.1", "dependencies": ["base"]})
                .to_string(),
            ),
            (
                "data-updates.lua".into(),
                "local c = data.raw.item.coal c.fuel_value, c.fuel_category, c.fuel_emissions_multiplier = nil, nil, nil\n"
                    .into(),
            ),
        ],
    )];
}

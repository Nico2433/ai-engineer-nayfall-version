//! What a loss leaves behind: bodies, the records of a dead engineer, places and parts; and a mod pack without names the base
//! game has.
use crate::R;
use crate::server::Server;
use crate::suites::util::{flat, modj, modl, wait_ticks};
use crate::{check, check_eq};
use serde_json::json;

/// A player no headless server has: the owner 7 of engineers 711 and 712, standing at the spawn.
const PLAYER: &str = "local p = {index = 7, name = 'P7', valid = true, connected = true, admin = true, color = {1, 1, 1}, \
    force = game.forces.player, surface = game.surfaces[1], position = {x = 0, y = 0}, gui = {screen = {}}, print = function() end} ";

async fn two(server: &Server) -> R<()> {
    modl(
        server,
        "local B, s = mod('engineer_body'), game.surfaces[1] \
        B.create(7, s, game.forces.player, {x = 0, y = 20}, {1, 1, 1}, 'One', 711) \
        B.create(7, s, game.forces.player, {x = 10, y = 20}, {1, 1, 1}, 'Two', 712) rcon.print(1)",
    )
    .await?;
    Ok(())
}

/// Pairing while the selected engineer is dead gives no other a second body; a dead one's chat, autopilot and name are its
/// record's; a body a script took comes back where it was.
async fn records(server: &Server) -> R<()> {
    let got = modj(server, &format!("{PLAYER} local one, two = storage.engineers[711], storage.engineers[712] \
        local first = one.entity storage.selected = storage.selected or {{}} storage.selected[7] = 712 two.entity.die() \
        storage.pairing['123456'] = {{app = 'losses', tick = game.tick}} \
        local function bodies() return game.surfaces[1].count_entities_filtered{{name = 'character'}} end local n = bodies() \
        local gui = mod('gui') local open = gui.open gui.open = function() end local err = mod('bridge_app').pair(p, '123456') gui.open = open \
        storage.apps.losses = nil \
        rcon.print(helpers.table_to_json({{err = err ~= nil, more = bodies() - n, same = one.entity == first}}))")).await?;
    check_eq!(
        "losses/pair",
        got,
        json!({"err": false, "more": 0, "same": true}),
        "pairing with the selected one dead"
    );
    // (712 is dead: what its owner's window does acts on its record.)
    let got = modj(server, &format!("{PLAYER} local r, chat = storage.engineers[712], mod('bridge_chat') \
        r.remind = {{tick = game.tick + 300, note = 'old chat'}} r.starter = {{order = {{kind = 'give', args = {{item = 'iron-plate'}}}}, tick = game.tick}} \
        chat.clear(p, 712) local cleared = r.remind == nil and r.starter == nil \
        mod('crafts').stop(r) r.keep_held = true chat.switch_busy(712, true) \
        local resumed = r.keep_held == nil and not (r.crafts and r.crafts.held) chat.switch_busy(712, false) \
        local why = chat.rename(p, 'Deuce') \
        rcon.print(helpers.table_to_json({{dead = not (r.entity and r.entity.valid), cleared = cleared, resumed = resumed, renamed = why == nil and r.name == 'Deuce'}}))")).await?;
    check_eq!(
        "losses/dead",
        got,
        json!({"dead": true, "cleared": true, "resumed": true, "renamed": true}),
        "new chat, autopilot and a name while dead"
    );
    // A death on nauvis, then its body taken by a script on another surface.
    modl(server, &format!("{PLAYER} local o = game.create_surface('losses') o.request_to_generate_chunks({{0, 0}}, 2) o.force_generate_chunk_requests() \
        local r = storage.engineers[712] local B = mod('engineer_body') B.respawn(p, r) \
        r.entity.teleport(o.find_non_colliding_position('character', {{0, 0}}, 50, 1), o) mod('ship').sweep() rcon.print(1)")).await?;
    let got = modj(server, &format!("{PLAYER} local r = storage.engineers[712] r.entity.destroy() mod('engineer_body').respawn(p, r) \
        rcon.print(helpers.table_to_json({{on = r.entity.surface.name}}))")).await?;
    check_eq!(
        "losses/vanished",
        got,
        json!({"on": "losses"}),
        "a body a script took comes back where it was, not where an older death was"
    );
    Ok(())
}

/// A place on a surface that is deleted is forgotten, not listed as being on another planet.
async fn places(server: &Server) -> R<()> {
    modl(server, "local r = storage.engineers[711] mod('memory').set_place(r, 'spot', {x = 3, y = 3}, 'losses') \
        storage.engineers[712].entity.teleport({5, 25}, game.surfaces[1]) \
        game.delete_surface('losses') rcon.print(1)").await?;
    wait_ticks(server, 30).await?;
    let got = modj(server, "local r = storage.engineers[711] local text = mod('memory').text(r) or '' \
        rcon.print(helpers.table_to_json({places = #r.memory.places, said = text:find('place spot', 1, true) ~= nil}))").await?;
    check_eq!(
        "losses/place",
        got,
        json!({"places": 0, "said": false}),
        "a place on a deleted surface"
    );
    Ok(())
}

/// The parts of goals: a script's removal and rebuild are heard of, a tank's death too, and a removed engineer leaves none.
async fn parts(server: &Server) -> R<()> {
    let got = modj(server, "local s, P = game.surfaces[1], mod('parts') local out = {} \
        local function goal(id) return {id = id, surface = 'nauvis', status = 'COMPLETE', item = 'pipe', hung = {block = 0}, parts = {}} end \
        local function put(name, x, extra) local t = {name = name, position = {x, 30.5}, force = 'player'} for k, v in pairs(extra or {}) do t[k] = v end return s.create_entity(t) end \
        local function lost(g, e, how) P.bind(711, g, e) how(e) local _, part = next(g.parts) return part.unit == nil and g.lost == true end \
        out.raised = lost(goal('raised'), put('inserter', 20.5), function(e) e.destroy{raise_destroy = true} end) \
        out.tank = lost(goal('tank'), put('storage-tank', 24.5), function(e) e.die() end) \
        local g = goal('back') local e = put('inserter', 28.5) P.bind(711, g, e) P.taken(e.unit_number) e.destroy() \
        local n = put('inserter', 28.5, {raise_built = true}) local _, part = next(g.parts) out.back = part.unit == n.unit_number and not part.removed \
        local r = storage.engineers[712] local mine = mod('goals').add(r, 'iron-gear-wheel', 5, 'PLAYER') \
        local chest = put('wooden-chest', 32.5) P.bind(712, mine, chest) local unit = chest.unit_number \
        assert(mod('roster').remove_engineer(712)) out.left = storage.parts.units[unit] ~= nil \
        rcon.print(helpers.table_to_json(out))").await?;
    check_eq!(
        "losses/parts",
        got,
        json!({"raised": true, "tank": true, "back": true, "left": false}),
        "what the parts hear of, and what a removed engineer leaves"
    );
    Ok(())
}

/// In a game with the fish, one within reach is still caught: asked for as what heals.
async fn catches(server: &Server) -> R<()> {
    modl(server, "local e = storage.engineers[711].entity e.clear_items_inside() \
        game.surfaces[1].create_entity{name = 'fish', position = {x = e.position.x + 2, y = e.position.y}} rcon.print(1)").await?;
    wait_ticks(server, 60).await?;
    let got = modj(server, "rcon.print(helpers.table_to_json({fish = storage.engineers[711].entity.get_item_count('raw-fish') > 0}))").await?;
    check_eq!(
        "losses/fish",
        got,
        json!({"fish": true}),
        "a fish within reach is caught"
    );
    Ok(())
}

/// A fault of ours in one engineer's turn costs that engineer the turn and a line in the log, not the game.
async fn fault(server: &Server) -> R<()> {
    server.expect_fault("the tick of engineer #711");
    modl(
        server,
        "storage.engineers[711].job = {kind = 'no such kind', describe = 'broken'} rcon.print(1)",
    )
    .await?;
    wait_ticks(server, 5).await?;
    let got = modj(
        server,
        "storage.engineers[711].job = nil rcon.print(helpers.table_to_json({on = true}))",
    )
    .await?;
    check!(
        "losses/fault",
        got["on"] == json!(true),
        "the game goes on: {got}"
    );
    check!(
        "losses/fault",
        server
            .log()
            .contains("the tick of engineer #711 raised an unexpected error"),
        "and the log says it"
    );
    Ok(())
}

/// Six that die at once come back with room to walk between them; one that others do stand round is told that, not of water.
async fn comeback(server: &Server) -> R<()> {
    let got = modj(server, "local B, s = mod('engineer_body'), game.surfaces[1] local players = {} \
        for i = 1, 6 do local r = B.create(20 + i, s, game.forces.player, {x = -60 + 8 * i, y = 60}, {1, 1, 1}, 'C' .. i, 730 + i) players[20 + i] = {index = 20 + i, name = 'P', connected = true, valid = true, surface = s, force = game.forces.player, color = {1, 1, 1}} r.entity.die() end \
        B.respawn_dead(function(i) return players[i] end) local least = 1e9 \
        for i = 1, 6 do for j = i + 1, 6 do least = math.min(least, mod('util').distance(storage.engineers[730 + i].entity.position, storage.engineers[730 + j].entity.position)) end end \
        rcon.print(helpers.table_to_json({apart = least >= 1.5, least = least}))").await?;
    check!(
        "losses/apart",
        got["apart"] == json!(true),
        "they come back with room between them: {got}"
    );
    // (Eight bodies close round the first: no way out on foot, and nothing built to take down.)
    modl(server, "local s = game.surfaces[1] local r = storage.engineers[731] r.entity.teleport({40, -40}) \
        for k = 0, 7 do local a = k * math.pi / 4 s.create_entity{name = 'character', position = {40 + 0.8 * math.cos(a), -40 + 0.8 * math.sin(a)}, force = 'player'} end \
        mod('tools').run(731, 'walk_to', {x = 60, y = -40}) rcon.print(1)").await?;
    let said = server
        .until("the walk to fail", 120.0, async || {
            let v = modj(server, "local why for _, ev in ipairs(storage.events) do if ev.engineer == 731 and ev.kind == 'job_failed' then why = ev.data.reason end end rcon.print(helpers.table_to_json({why = why}))").await?;
            Ok(v["why"].as_str().map(String::from))
        })
        .await?;
    check!(
        "losses/crowd",
        said.contains("standing round me") && !said.contains("water"),
        "no path for the others round it: {said}"
    );
    // (Water closes this one in: somebody standing on the islet with it isn't the reason.)
    modl(server, "local s = game.surfaces[1] local r = storage.engineers[732] local t = {} \
        for x = -46, -34 do for y = 34, 46 do if math.max(math.abs(x + 40), math.abs(y - 40)) > 2 then t[#t + 1] = {name = 'water', position = {x, y}} end end end s.set_tiles(t) \
        r.entity.teleport({-39.5, 40.5}) s.create_entity{name = 'character', position = {-38.5, 40.5}, force = 'player'} \
        mod('tools').run(732, 'walk_to', {x = 60, y = 40}) rcon.print(1)").await?;
    let said = server
        .until("the walk off the islet to fail", 120.0, async || {
            let v = modj(server, "local why for _, ev in ipairs(storage.events) do if ev.engineer == 732 and ev.kind == 'job_failed' then why = ev.data.reason end end rcon.print(helpers.table_to_json({why = why}))").await?;
            Ok(v["why"].as_str().map(String::from))
        })
        .await?;
    check!(
        "losses/islet",
        said.contains("water") && !said.contains("standing round me"),
        "no path over water, with someone beside it: {said}"
    );
    Ok(())
}

/// Armour alone is something got back; dying with nothing is said to leave nothing to fetch.
async fn things(server: &Server) -> R<()> {
    modl(server, "local r = mod('engineer_body').create(9, game.surfaces[1], game.forces.player, {x = 0, y = -60}, {1, 1, 1}, 'Nine', 709) \
        r.entity.clear_items_inside() r.entity.get_inventory(defines.inventory.character_armor).insert{name = 'heavy-armor'} r.entity.die() rcon.print(1)").await?;
    let got = modj(server, "local r = storage.engineers[709] mod('engineer_body').respawn({surface = game.surfaces[1], force = game.forces.player, color = {1, 1, 1}}, r) \
        r.entity.clear_items_inside() local c = mod('deaths').corpses(r)[1] r.entity.teleport(c.entity.position) \
        local done = mod('jobs').grab_corpse(r) rcon.print(helpers.table_to_json({recovered = done and done.recovered}))").await?;
    check_eq!(
        "losses/armour",
        got,
        json!({"recovered": 1}),
        "the armour that came back is counted"
    );
    modl(server, "local r = storage.engineers[709] r.deaths = nil r.entity.clear_items_inside() r.entity.die() rcon.print(1)").await?;
    let got = modj(server, "local note for _, ev in ipairs(storage.events) do if ev.engineer == 709 and ev.kind == 'engineer_died' then note = ev.data.note end end rcon.print(helpers.table_to_json({note = note}))").await?;
    check!(
        "losses/nothing",
        got["note"]
            .as_str()
            .is_some_and(|n| n.contains("carried nothing worth") && !n.contains("goes back")),
        "{got}"
    );
    Ok(())
}

pub(super) async fn losses(server: &Server) -> R<()> {
    server.lua("rcon.print(1)").await?;
    server.lua(&flat(100, true)).await?;
    two(server).await?;
    records(server).await?;
    places(server).await?;
    parts(server).await?;
    catches(server).await?;
    comeback(server).await?;
    things(server).await?;
    fault(server).await
}

/// A pack without the fish and the long-handed inserter.
pub(super) fn pack_mod() -> (String, Vec<(String, String)>) {
    const DATA: &str = r#"
data.raw.capsule["raw-fish"] = nil
for _, f in pairs(data.raw.fish) do f.minable = nil end
local ARM = "long-handed-inserter"
data.raw.item[ARM], data.raw.inserter[ARM], data.raw.recipe[ARM] = nil, nil, nil
local gone = {["raw-fish"] = true, [ARM] = true}
for _, e in pairs(data.raw.inserter) do if e.next_upgrade == ARM then e.next_upgrade = nil end end
data.raw["tips-and-tricks-item"]["long-handed-inserters"].skip_trigger = nil
data.raw["tips-and-tricks-item"]["long-handed-inserters"].trigger = nil
for _, r in pairs(data.raw.recipe) do
  for _, l in ipairs({"ingredients", "results"}) do
    for i = #(r[l] or {}), 1, -1 do if gone[r[l][i].name] then table.remove(r[l], i) end end
  end
  if gone[r.main_product] then r.main_product = nil end
end
for _, t in pairs(data.raw.technology) do
  for i = #(t.effects or {}), 1, -1 do if t.effects[i].recipe == ARM then table.remove(t.effects, i) end end
end
"#;
    let info = json!({"name": "no-fish-pack", "version": "1.0.0", "title": "no fish", "author": "test", "factorio_version": "2.1", "dependencies": ["base"]});
    (
        "no-fish-pack".into(),
        vec![
            ("info.json".into(), info.to_string()),
            ("data.lua".into(), DATA.into()),
        ],
    )
}

/// An engineer stands and keeps busy there: no name the pack lacks is asked for, and the fixed opening isn't taken.
pub(super) async fn pack(server: &Server) -> R<()> {
    server.lua("rcon.print(1)").await?;
    server.lua(&flat(60, true)).await?;
    modl(server, "mod('engineer_body').create(7, game.surfaces[1], game.forces.player, {x = 0, y = 0}, {1, 1, 1}, 'One', 711) rcon.print(1)").await?;
    wait_ticks(server, 60).await?;
    let got = modj(server, "local rec = storage.engineers[711] mod('bridge_chat').switch_busy(711, true) \
        rcon.print(helpers.table_to_json({lacking = mod('autopilot_steps').lacking_prototype(), route = mod('autopilot').route(rec)}))").await?;
    check_eq!(
        "losses/pack",
        got,
        json!({"lacking": "long-handed-inserter", "route": "general"}),
        "a pack without the long-handed inserter gets no fixed opening"
    );
    server.lua("game.speed = 8").await?;
    wait_ticks(server, 1800).await?;
    let got = modj(server, "local e = storage.engineers[711].entity rcon.print(helpers.table_to_json({there = e.valid}))").await?;
    check!(
        "losses/pack",
        got["there"] == json!(true),
        "it goes on: {got}"
    );
    Ok(())
}

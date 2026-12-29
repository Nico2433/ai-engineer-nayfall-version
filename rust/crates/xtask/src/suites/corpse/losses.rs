//! What a loss leaves behind: bodies, the records of a dead engineer, places and parts; and a mod pack without names the base
//! game has.
use crate::R;
use crate::server::Server;
use crate::suites::util::{flat, modj, modl, wait_ticks};
use crate::{check, check_eq, timing};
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

/// Crafts waiting on record `r`'s body: `queue` orders two, `waiting` says whether anything of them is still kept.
const CRAFTS: &str = "local CR = mod('crew.crafts') \
    local function waiting(r) local c = r.crafts return c ~= nil and (c.now ~= nil or #(c.list or {}) > 0) end \
    local function queue(r) r.entity.insert{name = 'iron-plate', count = 40} \
        assert(CR.order(r, {recipe = 'iron-gear-wheel', count = 5, by = 'request', quiet = true}), 'no craft') \
        assert(CR.order(r, {recipe = 'iron-chest', count = 2, by = 'request', quiet = true}), 'no second craft') assert(waiting(r), 'nothing waits') end ";

/// Pairing while the selected engineer is dead gives no other a second body; a dead one's chat, autopilot and name are its
/// record's; a body a script took comes back where it was.
async fn records(server: &Server) -> R<()> {
    let got = modj(server, &format!("{PLAYER}{CRAFTS} local one, two = storage.engineers[711], storage.engineers[712] queue(two) \
        local first = one.entity storage.selected = storage.selected or {{}} storage.selected[7] = 712 two.entity.die() local left = waiting(two) \
        storage.pairing['123456'] = {{app = 'losses', tick = game.tick}} \
        local function bodies() return game.surfaces[1].count_entities_filtered{{name = 'character'}} end local n = bodies() \
        local gui = mod('gui') local open = gui.open gui.open = function() end local err = mod('bridge_app').pair(p, '123456') gui.open = open \
        storage.apps.losses = nil \
        rcon.print(helpers.table_to_json({{err = err ~= nil, more = bodies() - n, same = one.entity == first, crafts = left}}))")).await?;
    check_eq!(
        "losses/pair",
        got,
        json!({"err": false, "more": 0, "same": true, "crafts": false}),
        "pairing with the selected one dead"
    );
    // (712 is dead: what its owner's window does acts on its record.)
    let got = modj(server, &format!("{PLAYER} local r, chat = storage.engineers[712], mod('bridge_chat') \
        r.remind = {{tick = game.tick + 300, note = 'old chat'}} r.starter = {{order = {{kind = 'give', args = {{item = 'iron-plate'}}}}, tick = game.tick}} \
        chat.clear(p, 712) local cleared = r.remind == nil and r.starter == nil \
        mod('crafts').stop(r) mod('stopped').hold(r, 'player') chat.switch_busy(712, true) \
        local resumed = r.still == nil and not (r.crafts and r.crafts.held) chat.switch_busy(712, false) \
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
    let got = modj(server, &format!("{PLAYER}{CRAFTS} local r = storage.engineers[712] queue(r) r.entity.destroy() mod('engineer_body').respawn(p, r) \
        rcon.print(helpers.table_to_json({{on = r.entity.surface.name, crafts = waiting(r)}}))")).await?;
    check_eq!(
        "losses/vanished",
        got,
        json!({"on": "losses", "crafts": false}),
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
    server.expect_fault("attempt to index field '?'");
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

/// A fault in any pass over the engineers costs that engineer the look, not the game: not only in its job's tick.
async fn passes(server: &Server) -> R<()> {
    // (The throwaway engineer's records are spoilt one by one below: each pass that reads one raises, and says which.)
    const PASSES: [&str; 9] = [
        "the corpse look",
        "the task queue",
        "the kit's pack fetch",
        "the pins",
        "the fight summary",
        "the flight look",
        "the vehicle replacement",
        "the memory check",
        "the chest keeping",
    ];
    for pass in PASSES {
        server.expect_fault(&format!(
            "{pass} of engineer #741 raised an unexpected error"
        ));
    }
    modl(server, "mod('engineer_body').create(41, game.surfaces[1], game.forces.player, {x = -40, y = -60}, {1, 1, 1}, 'Spoilt', 741) \
        local r = storage.engineers[741] r.corpses, r.memory, r.pack_left, r.ride = 5, 5, 5, 5 r.pins, r.deaths = {unit = 0}, {fold = {}} \
        storage.tasks = storage.tasks or {} storage.tasks[741] = {list = 5} rcon.print(1)").await?;
    // (The longest of the periods twice over.)
    wait_ticks(server, 300).await?;
    modl(server, "storage.engineers[741].entity.destroy() storage.engineers[741], storage.tasks[741], storage.engineer_order = nil, nil, nil rcon.print(1)").await?;
    let log = server.log();
    for pass in PASSES {
        check!(
            "losses/passes",
            log.contains(&format!("{pass} of engineer #741 raised")),
            "the game goes on and says it of {pass}"
        );
    }
    Ok(())
}

/// Room is wished for, the way there is not to be given up: a new body is on the same ground as where it was asked for, never
/// outside its walls or across water.
async fn rooms(server: &Server) -> R<()> {
    // (A room of 3x3 inside walls with somebody in it, and a patch of 4x3 in water with an islet off it.)
    modl(server, "local s = game.surfaces[1] \
        for x = -3, 3 do for y = -3, 3 do if math.max(math.abs(x), math.abs(y)) == 2 then s.create_entity{name = 'stone-wall', position = {60.5 + x, -59.5 + y}, force = 'player'} end end end \
        s.create_entity{name = 'character', position = {60.5, -59.5}, force = 'player'} \
        local t = {} for x = 56, 86 do for y = 66, 76 do \
          if not (x >= 60 and x < 64 and y >= 70 and y < 73) and not (x >= 75 and x < 80 and y >= 69 and y < 74) then t[#t + 1] = {name = 'water', position = {x, y}} end end end \
        s.set_tiles(t) rcon.print(1)").await?;
    let got = modj(server, "local B, s = mod('engineer_body'), game.surfaces[1] local out = {} \
        local function born(id, near, l, t, r, b) local rec = B.create(id, s, game.forces.player, near, {1, 1, 1}, 'R' .. id, id) local p = rec.entity.position \
          if not (p.x > l and p.x < r and p.y > t and p.y < b) then out[#out + 1] = {id = id, x = p.x, y = p.y} end end \
        for id = 751, 753 do born(id, {x = 60.5, y = -59.5}, 59, -61, 62, -58) end \
        for id = 754, 759 do born(id, {x = 62, y = 71.5}, 60, 70, 64, 73) end \
        for id = 751, 759 do storage.engineers[id].entity.destroy() storage.engineers[id] = nil end storage.engineer_order = nil \
        rcon.print(helpers.table_to_json({outside = #out, at = out}))").await?;
    check!(
        "losses/rooms",
        got["outside"] == json!(0),
        "every new body is inside the walls, or this side of the water: {got}"
    );
    Ok(())
}

/// Asked for over water (a player in a spidertron over a lake), a new body stands on dry ground and walks from there; where
/// none is in reach there is no body, and that is said.
async fn lake(server: &Server) -> R<()> {
    let got = modj(server, "local s, t = game.surfaces[1], {} for x = -84, -66 do for y = 1, 19 do t[#t + 1] = {name = 'deepwater', position = {x, y}} end end s.set_tiles(t) \
        local r = mod('engineer_body').create(63, s, game.forces.player, {x = -74.5, y = 10.5}, {1, 1, 1}, 'Wet', 763) local p = r.entity.position \
        mod('tools').run(763, 'walk_to', {x = -55, y = 10}) \
        rcon.print(helpers.table_to_json({dry = not s.get_tile(p).collides_with('player'), x = p.x, y = p.y}))").await?;
    check!(
        "losses/lake",
        got["dry"] == json!(true),
        "asked for over a lake, it stands on dry ground: {got}"
    );
    let ended = server
        .until("the walk away from the lake to end", 120.0, async || {
            let v = modj(server, "local how, why for _, ev in ipairs(storage.events) do if ev.engineer == 763 and (ev.kind == 'job_done' or ev.kind == 'job_failed') then how, why = ev.kind, ev.data.reason end end rcon.print(helpers.table_to_json({how = how, why = why}))").await?;
            Ok(v["how"].is_string().then_some(v))
        })
        .await?;
    check!(
        "losses/lake-walk",
        ended["how"] == json!("job_done"),
        "and walks from there: {ended}"
    );
    let got = modj(server, "local s, t = game.surfaces[1], {} for x = -99, -51 do for y = -14, 34 do t[#t + 1] = {name = 'water', position = {x, y}} end end s.set_tiles(t) \
        local ok, why = pcall(mod('engineer_body').create, 64, s, game.forces.player, {x = -74.5, y = 10.5}, {1, 1, 1}, 'Far', 764) \
        rcon.print(helpers.table_to_json({made = ok, record = storage.engineers[764] ~= nil, why = not ok and mod('util').words(why) or nil}))").await?;
    check!(
        "losses/no-ground",
        got["made"] == json!(false)
            && got["record"] == json!(false)
            && got["why"].as_str().is_some_and(|w| w.contains("ground")),
        "no ground in reach: no body, and it says why: {got}"
    );
    Ok(())
}

/// What the game hasn't made yet is no ground: asked about it, the search finds nothing and raises nothing, asks for none to be
/// made, and finds no way round through it. For a body asked for there (a dead engineer due back) the ground is made: nobody else would.
async fn unmade(server: &Server) -> R<()> {
    let got = modj(server, "local s = game.create_surface('unmade') \
        local ok, out = pcall(mod('walkable').spot, s, game.forces.player, {x = 0.5, y = 0.5}, {x = 2.5, y = 0.5}, 16, 1.5) \
        rcon.print(helpers.table_to_json({ok = ok, error = not ok and tostring(out) or nil, spot = ok and out or nil, made = s.is_chunk_generated({0, 0})}))").await?;
    check!(
        "losses/unmade",
        got == json!({"ok": true, "made": false}),
        "no spot, no error and no ground made where there is none yet: {got}"
    );
    let due = "local B, p = mod('engineer_body'), {index = 65, name = 'P', connected = true, valid = true, force = game.forces.player, surface = game.surfaces[1], color = {1, 1, 1}} ";
    let got = modj(server, &format!("{due} local r = B.create(65, game.surfaces[1], game.forces.player, {{x = 20, y = 40}}, {{1, 1, 1}}, 'Due', 765) r.entity.die() r.died_on = 'unmade' \
        local ok, out, why = pcall(B.respawn, p, r) \
        rcon.print(helpers.table_to_json({{ok = ok, error = not ok and tostring(out) or nil, why = why, on = r.entity and r.entity.valid and r.entity.surface.name or false}})) \
        if r.entity then r.entity.destroy() end storage.engineers[765], storage.engineer_order = nil, nil")).await?;
    check_eq!(
        "losses/unmade-due",
        got,
        json!({"ok": true, "on": "unmade"}),
        "due back where nobody has been yet, it stands there at once"
    );
    // (One chunk made, a line of water right across it: the only way past is through what isn't made.)
    let got = modj(server, "local s = game.create_surface('gap') s.request_to_generate_chunks({0, 0}, 0) s.force_generate_chunk_requests() \
        for _, e in pairs(s.find_entities_filtered{area = {{0, 0}, {32, 32}}}) do e.destroy() end \
        local t = {} for x = 0, 31 do for y = 0, 31 do t[#t + 1] = {name = x == 24 and 'water' or 'grass-1', position = {x, y}} end end s.set_tiles(t) \
        local p = mod('walkable').spot(s, game.forces.player, {x = 20.5, y = 5.5}, {x = 28.5, y = 5.5}, 16) \
        rcon.print(helpers.table_to_json({beside = s.is_chunk_generated({0, -1}), x = p and p.x})) \
        game.delete_surface(s) game.delete_surface('unmade')").await?;
    check!(
        "losses/unmade-round",
        got["beside"] == json!(false) && got["x"].as_f64().is_some_and(|x| x < 24.0),
        "no way round the water through what isn't made: {got}"
    );
    Ok(())
}

/// Finding the spot is cheap: twenty bodies asked for in one place take no time anybody notices.
async fn cost(server: &Server) -> R<()> {
    // (The host's time, not the game's: over the limit it is measured again, then recorded `slow` (timing.rs).)
    timing::retrying(async || {
        let took = modl(server, "local B, s = mod('engineer_body'), game.surfaces[1] local p = helpers.create_profiler() \
            for id = 771, 790 do B.create(id - 700, s, game.forces.player, {x = 20.5, y = -30.5}, {1, 1, 1}, 'Q' .. id, id) end p.stop() \
            for id = 771, 790 do storage.engineers[id].entity.destroy() storage.engineers[id] = nil end storage.engineer_order = nil \
            rcon.print({'', p})").await?;
        let ms: f64 = took
            .rsplit(' ')
            .next()
            .and_then(|w| w.trim().strip_suffix("ms"))
            .and_then(|w| w.parse().ok())
            .ok_or_else(|| format!("no time in {took:?}"))?;
        println!("  losses/cost: {ms} ms (limit 150)");
        timing::check(
            "losses/cost",
            "losses/cost",
            ms < 150.0,
            format!("twenty bodies cost {ms} ms to place (a flood for each took over 300)"),
        )
    })
    .await
}

/// What the pack really gained is what is said to be got back: not what fell to the ground from a full one, and armour that
/// went straight on counts, out of another engineer's corpse too.
async fn gains(server: &Server) -> R<()> {
    modl(server, "local B, s = mod('engineer_body'), game.surfaces[1] \
        local r = B.create(60, s, game.forces.player, {x = -60, y = -80}, {1, 1, 1}, 'Full', 760) \
        r.entity.clear_items_inside() r.entity.insert{name = 'iron-plate', count = 500} r.entity.die() \
        local a = B.create(61, s, game.forces.player, {x = -40, y = -80}, {1, 1, 1}, 'Worn', 761) \
        a.entity.clear_items_inside() a.entity.get_inventory(defines.inventory.character_armor).insert{name = 'heavy-armor'} a.entity.die() rcon.print(1)").await?;
    let got = modj(server, "local r = storage.engineers[760] mod('engineer_body').respawn({surface = game.surfaces[1], force = game.forces.player, color = {1, 1, 1}}, r) \
        r.entity.clear_items_inside() r.entity.insert{name = 'iron-ore', count = 100000} r.entity.teleport(mod('deaths').corpses(r)[1].entity.position) \
        local done = mod('jobs').grab_corpse(r) rcon.print(helpers.table_to_json({recovered = done and done.recovered, has = r.entity.get_item_count('iron-plate')}))").await?;
    check!(
        "losses/full-pack",
        got["recovered"] == got["has"],
        "what is said to be got back is what the pack gained: {got}"
    );
    modl(server, "local b = mod('engineer_body').create(62, game.surfaces[1], game.forces.player, {x = -36, y = -80}, {1, 1, 1}, 'Taker', 762) \
        b.entity.clear_items_inside() local c = mod('deaths').corpses(storage.engineers[761])[1].entity.position b.entity.teleport({c.x + 1, c.y}) \
        mod('tools').run(762, 'pick_up', {x = c.x, y = c.y}) rcon.print(1)").await?;
    let taken = server
        .until("the other's corpse to be picked up", 60.0, async || {
            let v = modj(server, "local got for _, ev in ipairs(storage.events) do if ev.engineer == 762 and ev.kind == 'job_done' then got = ev.data.result end end rcon.print(helpers.table_to_json({got = got}))").await?;
            Ok(v["got"]["recovered"].as_i64())
        })
        .await?;
    check_eq!("losses/others-armour", taken, 1, "out of another's corpse");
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

/// With twelve better corpses to go back for, a thirteenth worth less is not said to hold nothing: what it says of it is true,
/// in the news of one death and in a fight's summary, and `pick_up` there does get its things.
async fn thirteenth(server: &Server) -> R<()> {
    modl(server, "local s, D = game.surfaces[1], mod('deaths') D.QUIET = 120 \
        local r = mod('engineer_body').create(10, s, game.forces.player, {x = 30, y = -60}, {1, 1, 1}, 'Ten', 710) storage.thirteenth = {} \
        for i = 1, 12 do local c = s.create_entity{name = 'character-corpse', position = {20 + 2 * i, -45}, inventory_size = 5} \
          c.get_inventory(defines.inventory.character_corpse).insert{name = 'stone-brick', count = 30} D.add_corpse(r, c) storage.thirteenth[i] = c end \
        r.entity.clear_items_inside() r.entity.insert{name = 'iron-plate', count = 20} r.entity.die() rcon.print(1)").await?;
    let got = modj(server, "local d for _, ev in ipairs(storage.events) do if ev.engineer == 710 and ev.kind == 'engineer_died' then d = ev.data end end \
        rcon.print(helpers.table_to_json({note = d.note, at = d.position, listed = #storage.engineers[710].corpses}))").await?;
    let note = got["note"].as_str().unwrap_or_default();
    check!(
        "losses/thirteenth",
        got["listed"] == json!(12)
            && !note.contains("nothing worth")
            && note.contains("twelve better")
            && note.contains("pick_up")
            && !note.contains("goes back for the corpse"),
        "{got}"
    );
    modl(server, &format!("local r = storage.engineers[710] mod('engineer_body').respawn({{surface = game.surfaces[1], force = game.forces.player, color = {{1, 1, 1}}}}, r) \
        r.entity.clear_items_inside() r.corpse_forgotten = true mod('tools').run(710, 'pick_up', {{x = {}, y = {}}}) rcon.print(1)", got["at"]["x"], got["at"]["y"])).await?;
    // (No trip of its own from here: one that fetched any of the twelve would make room, and what is said below would be another.)
    let taken = server
        .until("the thirteenth corpse to be picked up", 60.0, async || {
            let v = modj(server, "local got for _, ev in ipairs(storage.events) do if ev.engineer == 710 and ev.kind == 'job_done' then got = ev.data.result end end rcon.print(helpers.table_to_json({got = got}))").await?;
            Ok(v["got"]["recovered"].as_i64())
        })
        .await?;
    check_eq!(
        "losses/thirteenth",
        taken,
        20,
        "what the note says can be done"
    );
    // (The same fight goes on: it dies again with little, and the summary of that says the same. A look for corpses comes first:
    // it stands within reach of one of the twelve.)
    wait_ticks(server, 180).await?;
    modl(server, "local e = storage.engineers[710].entity e.clear_items_inside() e.insert{name = 'iron-plate', count = 20} e.die() rcon.print(1)").await?;
    let summary = server
        .until("the fight's summary", 30.0, async || {
            let v = modj(server, "local note for _, ev in ipairs(storage.events) do if ev.engineer == 710 and ev.kind == 'engineer_died' and ev.data.count then note = ev.data.note end end rcon.print(helpers.table_to_json({note = note}))").await?;
            Ok(v["note"].as_str().map(String::from))
        })
        .await?;
    check!(
        "losses/thirteenth",
        !summary.contains("nothing worth") && summary.contains("twelve better"),
        "in the summary of a fight: {summary}"
    );
    modl(server, "mod('deaths').QUIET = 90 * 60 for _, c in ipairs(storage.thirteenth) do if c.valid then c.destroy() end end storage.thirteenth = nil \
        assert(mod('roster').remove_engineer(710)) rcon.print(1)").await?;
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
    passes(server).await?;
    old_marks(server).await?;
    ending(server).await?;
    comeback(server).await?;
    rooms(server).await?;
    lake(server).await?;
    cost(server).await?;
    unmade(server).await?;
    gains(server).await?;
    things(server).await?;
    thirteenth(server).await?;
    fault(server).await
}

/// What a save from before still carries is dropped when it is taken in: the place of an old death on a living engineer, and a
/// place on a surface that went before places were forgotten.
async fn old_marks(server: &Server) -> R<()> {
    let got = modj(server, "local r = mod('engineer_body').create(42, game.surfaces[1], game.forces.player, {x = -20, y = -80}, {1, 1, 1}, 'Old', 742) \
        r.died_on = 'nauvis' mod('memory').set_place(r, 'spot', {x = 3, y = 3}, 'nauvis').surface = 'gone-before' \
        mod('engineer_migrate').migrate() mod('memory').migrate() \
        rcon.print(helpers.table_to_json({died_on = r.died_on == nil, places = #r.memory.places}))").await?;
    check_eq!(
        "losses/old-marks",
        got,
        json!({"died_on": true, "places": 0}),
        "after the migration"
    );
    Ok(())
}

/// A fault in the ending of a queued task: the task ends as failed and says so, it is not left "running".
async fn ending(server: &Server) -> R<()> {
    server.expect_fault("ending broke on purpose");
    modl(server, "mod('engineer_body').create(43, game.surfaces[1], game.forces.player, {x = -20, y = -90}, {1, 1, 1}, 'End', 743) local J = mod('jobs') local real = J.on_task_finished J.on_task_finished = function() J.on_task_finished = real error('ending broke on purpose') end \
        mod('tools').run(743, 'queue', {tool = 'walk_to', args = {x = -10, y = -80}, title = 'broken'}) rcon.print(1)").await?;
    wait_ticks(server, 600).await?;
    let got = modj(server, "local t = storage.tasks[743].list[1] local told for _, ev in ipairs(storage.events) do if ev.engineer == 743 and ev.kind == 'task_failed' then told = ev.data.reason end end \
        rcon.print(helpers.table_to_json({status = t and t.status, told = told or false}))").await?;
    check!(
        "losses/ending",
        got["status"] == json!("failed")
            && got["told"]
                .as_str()
                .is_some_and(|t| t.contains("ending broke on purpose")),
        "the task ends as failed and says so: {got}"
    );
    Ok(())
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

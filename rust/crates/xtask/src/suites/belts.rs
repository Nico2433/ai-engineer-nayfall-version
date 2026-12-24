//! What the belt walkers see on belts laid by script: a standing group read along them (production/group_read.lua: an
//! underground pair, a side-loading branch, a splitter it never passes, a producer past its reach, a ring) and the line an
//! ore field's drill feeds (autopilot_ore_growth's line_belts: underground, turns, the splitter it stops at, a ring, a line
//! longer than it follows). Compared whole, order included, so that a change of the walker shows.
use crate::harness::with_server;
use crate::server::{Server, StartOptions};
use crate::suites::ports;
use crate::{R, check_eq};

pub async fn run() -> R<()> {
    with_server("belts", StartOptions::port(ports::BELTS), body).await
}

/// The ground, the belts and what stands at them, on a surface of their own.
const BUILD: &str = concat!(
    r#"local s = game.create_surface("aie-belts") s.request_to_generate_chunks({0, 0}, 6) s.force_generate_chunk_requests() "#,
    r#"for _, e in pairs(s.find_entities_filtered{}) do e.destroy() end local tiles = {} "#,
    r#"for x = -40, 260 do for y = -20, 80 do tiles[#tiles + 1] = {name = "lab-dark-1", position = {x, y}} end end s.set_tiles(tiles) "#,
    r#"local N, E, S, W = defines.direction.north, defines.direction.east, defines.direction.south, defines.direction.west "#,
    r#"local function put(name, x, y, dir, more) local t = {name = name, position = {x, y}, direction = dir, force = "player"} for k, v in pairs(more or {}) do t[k] = v end return assert(s.create_entity(t), name .. " at " .. x .. "," .. y) end "#,
    r#"local function belt(x, y, dir) return put("transport-belt", x + 0.5, y + 0.5, dir) end "#,
    r#"local function ground(x, y, dir, type) return put("underground-belt", x + 0.5, y + 0.5, dir, {type = type}) end "#,
    r#"local function machine(x, y, recipe) local m = put("assembling-machine-1", x + 0.5, y + 0.5, N) m.set_recipe(recipe) return m end "#,
    r#"local function arm(x, y, from) return put("inserter", x + 0.5, y + 0.5, from) end "#,
    // The main line along y = 0: under tiles 7..9, a splitter at 24.
    r#"for x = -14, 30 do if x == 6 then ground(x, 0, E, "input") elseif x == 10 then ground(x, 0, E, "output") elseif (x < 7 or x > 9) and x ~= 24 then belt(x, 0, E) end end "#,
    r#"put("splitter", 24.5, 1, E) "#,
    r#"for _, x in ipairs({-12, 2, 12, 21}) do machine(x, -3, "iron-gear-wheel") arm(x, -1, N) end "#,
    r#"for _, x in ipairs({18, 28}) do machine(x, -3, "transport-belt") arm(x, -1, S) end "#,
    // A branch side-loading behind the seed, at tile 0, its producer west of its far end.
    r#"for y = 1, 4 do belt(0, y, N) end machine(-3, 4, "iron-gear-wheel") arm(-1, 4, W) "#,
    r#"assert(s.find_entity("transport-belt", {-1.5, 0.5})).get_transport_line(1).insert_at_back({name = "iron-plate", count = 1}) "#,
    // A ring with a producer and a taker.
    r#"for x = 0, 2 do belt(x, 20, E) end belt(3, 20, S) for x = 1, 3 do belt(x, 21, W) end belt(0, 21, N) "#,
    r#"machine(1, 17, "iron-gear-wheel") arm(1, 19, N) machine(2, 24, "transport-belt") arm(2, 22, N) "#,
    // The drills' lines: one through an underground and two turns to a splitter, one into a ring, one very long.
    r#"for x = 0, 8 do if x == 4 then ground(x, 39, E, "input") elseif x == 7 then ground(x, 39, E, "output") elseif x < 4 or x > 7 then belt(x, 39, E) end end "#,
    r#"belt(9, 39, S) belt(9, 40, S) belt(9, 41, E) put("splitter", 10.5, 42, E) belt(11, 41, E) "#,
    r#"for x = 0, 2 do belt(x, 49, E) end belt(3, 49, S) for x = 1, 3 do belt(x, 50, W) end belt(0, 50, N) "#,
    r#"for x = 0, 230 do belt(x, 59, E) end "#,
    r#"for _, y in ipairs({39, 49, 59}) do for dx = 0, 2 do for dy = 1, 3 do s.create_entity{name = "iron-ore", position = {dx + 0.5, y + dy + 0.5}, amount = 1000} end end put("electric-mining-drill", 1.5, y + 2.5, N) end "#,
    r#"rcon.print("built")"#,
);

const GROUP: &str = concat!(
    r#"local G = mod("group_read") local s = game.surfaces["aie-belts"] local out = {} "#,
    r#"local function at(e) return e.position.x .. "," .. e.position.y end "#,
    r#"for _, from in ipairs({{2.5, -2.5}, {1.5, 17.5}}) do local r = G.start(s, game.forces.player, {x = from[1], y = from[2]}) local steps = 0 "#,
    r#"repeat steps = steps + 1 until G.step(r) or steps > 1000 local members, belts, sources = {}, {}, {} "#,
    r#"for _, m in ipairs(r.members or {}) do members[#members + 1] = at(m) end "#,
    r#"for _, b in pairs(r.belts or {}) do belts[#belts + 1] = at(b) end table.sort(belts) "#,
    r#"for _, x in ipairs(r.block and r.block.sources or {}) do sources[#sources + 1] = (x.x + r.o.x) .. "," .. (x.y + r.o.y) .. "/" .. x.lane .. " " .. x.item end "#,
    r#"out[#out + 1] = "steps " .. steps .. "; members " .. table.concat(members, " ") .. "; belts " .. table.concat(belts, " ") .. "; sources " .. table.concat(sources, " ") .. (r.why and ("; why " .. r.why) or "") end "#,
    r#"rcon.print(table.concat(out, "\n"))"#,
);

const LINE: &str = concat!(
    r#"local G, B, key = mod("autopilot_ore_growth"), mod("built"), mod("autopilot_survey").key_of local rec = storage.engineers[0] local s = game.surfaces["aie-belts"] local out = {} assert(rec.entity.teleport({0, 75}, s)) "#,
    r#"for _, y in ipairs({41.5, 51.5, 61.5}) do local d = assert(s.find_entity("electric-mining-drill", {1.5, y})) B.add(rec, d) "#,
    r#"local line = G.line_belts(rec, {parts = {[key(d.position)] = d.name}}, "iron-ore") B.remove(rec, d.unit_number) "#,
    r#"local t = {} for _, b in ipairs(line) do t[#t + 1] = b.position.x .. "," .. b.position.y .. ">" .. b.direction end "#,
    r#"out[#out + 1] = #t .. ": " .. (#t > 20 and (table.concat(t, " ", 1, 3) .. " .. " .. t[#t]) or table.concat(t, " ")) end "#,
    r#"rcon.print(table.concat(out, "\n"))"#,
);

const GROUP_SEEN: &str = concat!(
    "steps 27; members 2.5,-2.5 12.5,-2.5 18.5,-2.5 21.5,-2.5 -2.5,4.5; belts -0.5,0.5 -1.5,0.5 -2.5,0.5 -3.5,0.5 -4.5,0.5 -5.5,0.5 0.5,0.5 0.5,1.5 0.5,2.5 0.5,3.5 0.5,4.5 1.5,0.5 10.5,0.5 11.5,0.5 12.5,0.5 13.5,0.5 14.5,0.5 15.5,0.5 16.5,0.5 17.5,0.5 18.5,0.5 19.5,0.5 2.5,0.5 20.5,0.5 21.5,0.5 22.5,0.5 23.5,0.5 3.5,0.5 4.5,0.5 5.5,0.5 6.5,0.5; sources -6,0/1 iron-plate 0,4/1 iron-plate 0,4/2 iron-plate\n",
    "steps 24; members 1.5,17.5 2.5,24.5; belts 0.5,20.5 0.5,21.5 1.5,20.5 1.5,21.5 2.5,20.5 2.5,21.5 3.5,20.5 3.5,21.5; sources",
);

const LINE_SEEN: &str = concat!(
    "7: 1.5,39.5>1 2.5,39.5>1 3.5,39.5>1 8.5,39.5>1 9.5,39.5>2 9.5,40.5>2 9.5,41.5>1\n",
    "8: 1.5,49.5>1 2.5,49.5>1 3.5,49.5>2 3.5,50.5>3 2.5,50.5>3 1.5,50.5>3 0.5,50.5>0 0.5,49.5>1\n",
    "200: 1.5,59.5>1 2.5,59.5>1 3.5,59.5>1 .. 200.5,59.5>1",
);

async fn body(server: &Server) -> R<()> {
    let game = server.game("belts-test");
    server.lua("rcon.print(1)").await?;
    game.test_spawn(Some((0.0, 0.0)), None, None).await?;
    let built = server.mod_lua(BUILD).await?;
    check_eq!("belts/built", built.trim(), "built", "the fixture stands");
    let group = server.mod_lua(GROUP).await?;
    println!("group:\n{group}");
    let line = server.mod_lua(LINE).await?;
    println!("line:\n{line}");
    check_eq!(
        "belts/group",
        group.trim(),
        GROUP_SEEN,
        "what the group read sees"
    );
    check_eq!("belts/line", line.trim(), LINE_SEEN, "the drill's line");
    println!("Belts test passed.");
    Ok(())
}

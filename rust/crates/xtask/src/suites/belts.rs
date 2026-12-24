//! What the belt walkers see on belts laid by script: a standing group read along them (production/group_read.lua: an
//! underground pair, a side-loading branch, a splitter it never passes, a producer past its reach, a ring) and the line an
//! ore field's drill feeds, and what a block's branch walks back along (autopilot_ore_growth's line_belts: underground, turns, the splitter it stops at, a ring, a line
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
    r#"for x = -40, 260 do for y = -20, 130 do tiles[#tiles + 1] = {name = "lab-dark-1", position = {x, y}} end end s.set_tiles(tiles) "#,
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
    // What a block's branch walks back along: through an underground, side-loaded at both its exit and a plain belt, to a line's row;
    // through a splitter; and a way longer than it follows.
    r#"for x = 0, 10 do if x == 2 then ground(x, 96, E, "input") elseif x == 4 then ground(x, 96, E, "output") elseif x ~= 3 and x > 0 then belt(x, 96, E) end end belt(0, 96, E) "#,
    r#"for y = 90, 95 do belt(0, y, S) end belt(4, 97, N) belt(4, 98, N) belt(7, 94, S) belt(7, 95, S) "#,
    r#"belt(10, 105, E) belt(9, 105, E) put("splitter", 8.5, 105, E) belt(7, 104, E) "#,
    r#"for x = 0, 230 do belt(x, 115, E) end belt(0, 113, S) belt(0, 114, S) "#,
    r#"assert(s.find_entity("transport-belt", {10.5, 96.5})).get_transport_line(1).insert_at_back({name = "iron-plate", count = 1}) "#,
    // A maker on the line past an underground pair, and one whose belt side-loads the pair's exit.
    r#"ground(1, 70, E, "input") ground(3, 70, E, "output") belt(0, 70, E) for x = 4, 8 do belt(x, 70, E) end machine(6, 67, "iron-gear-wheel") arm(6, 69, N) "#,
    r#"for y = 71, 73 do belt(3, y, N) end machine(0, 73, "iron-gear-wheel") arm(2, 73, W) "#,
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

const SIDE: &str = concat!(
    r#"local G = mod("group_read") local s = game.surfaces["aie-belts"] local r = G.start(s, game.forces.player, {x = 6.5, y = 67.5}) local steps = 0 "#,
    r#"repeat steps = steps + 1 until G.step(r) or steps > 1000 local members = {} "#,
    r#"for _, m in ipairs(r.members or {}) do members[#members + 1] = m.position.x .. "," .. m.position.y end table.sort(members) rcon.print(table.concat(members, " "))"#,
);

/// A burner drill of the engineer's dropping onto each kind of belt: fed by a belt it is, none of them feeds nothing.
const DRILLS: &str = concat!(
    r#"local V, B = mod("autopilot_survey"), mod("built") local rec = storage.engineers[0] local s = game.surfaces["aie-belts"] local out = {} assert(rec.entity.teleport({0, 75}, s)) "#,
    r#"for i, on in ipairs({"transport-belt", "underground-belt", "splitter"}) do local x = 20 + 6 * i "#,
    r#"for dx = -1, 1 do for dy = -1, 1 do s.create_entity{name = "iron-ore", position = {x + dx + 0.5, 80 + dy + 0.5}, amount = 1000} end end "#,
    r#"local d = s.create_entity{name = "burner-mining-drill", position = {x, 80}, direction = defines.direction.north, force = "player"} local p = d.drop_position "#,
    r#"local spot = {math.floor(p.x) + (on == "splitter" and 0 or 0.5), math.floor(p.y) + 0.5} "#,
    r#"local b = assert(s.create_entity{name = on, position = spot, direction = defines.direction[on == "splitter" and "north" or "east"], force = "player"}) B.add(rec, d) "#,
    r#"local w = V.survey(rec) local unfed, fuelled = false, false for _, u in ipairs(w.unfed) do unfed = unfed or u.drill == d end for _, e in ipairs(w.burners) do fuelled = fuelled or e == d end "#,
    r#"out[#out + 1] = on .. (unfed and " unfed" or "") .. (fuelled and " fuelled" or "") B.remove(rec, d.unit_number) d.destroy() b.destroy() end "#,
    r#"rcon.print(table.concat(out, "; "))"#,
);

const LINE: &str = concat!(
    r#"local G, B, key = mod("autopilot_ore_growth"), mod("built"), mod("autopilot_survey").key_of local rec = storage.engineers[0] local s = game.surfaces["aie-belts"] local out = {} assert(rec.entity.teleport({0, 75}, s)) "#,
    r#"for _, y in ipairs({41.5, 51.5, 61.5}) do local d = assert(s.find_entity("electric-mining-drill", {1.5, y})) B.add(rec, d) "#,
    r#"local line = G.line_belts(rec, {parts = {[key(d.position)] = d.name}}, "iron-ore") B.remove(rec, d.unit_number) "#,
    r#"local t = {} for _, b in ipairs(line) do t[#t + 1] = b.position.x .. "," .. b.position.y .. ">" .. b.direction end "#,
    r#"out[#out + 1] = #t .. ": " .. (#t > 20 and (table.concat(t, " ", 1, 3) .. " .. " .. t[#t]) or table.concat(t, " ")) end "#,
    r#"rcon.print(table.concat(out, "\n"))"#,
);

const BRANCH: &str = concat!(
    r#"local T = mod("block_taps") local s = game.surfaces["aie-belts"] local out = {} "#,
    r#"local function ask(row, x, y, dir, item) local bus = {m = {1, 0, 0, 1}, o = {x = 0, y = 0}, lines = {{y = row, lanes = {left = "iron-plate"}}}} "#,
    r#"local got = T.fed(s, bus, {x = x + 0.5, y = y + 0.5}, dir, item) "#,
    r#"out[#out + 1] = not got and "nil" or (got.at.x .. "," .. got.at.y .. (got.x and (" line " .. got.x .. "," .. got.y) or "")) end "#,
    r#"ask(90, 10, 96, 1, "iron-plate") ask(98, 10, 96, 1, "iron-plate") ask(200, 10, 96, 1, "iron-plate") ask(200, 10, 96, 1, "copper-plate") "#,
    r#"ask(90, 10, 96, 2, "iron-plate") ask(104, 10, 105, 1, "iron-plate") ask(113, 230, 115, 1, "iron-plate") ask(115, 230, 115, 1, "iron-plate") "#,
    r#"rcon.print(table.concat(out, "; "))"#,
);

const BRANCH_SEEN: &str = "9.5,96.5 line 0,90; 9.5,96.5 line 4,98; 9.5,96.5; nil; nil; 9.5,105.5 line 8,104; nil; 230.5,115.5 line 230,115";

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
    let side = server.mod_lua(SIDE).await?;
    check_eq!(
        "belts/side",
        side.trim(),
        "0.5,73.5 6.5,67.5",
        "what side-loads an underground exit feeds the belt"
    );
    let drills = server.mod_lua(DRILLS).await?;
    check_eq!(
        "belts/drills",
        drills.trim(),
        "transport-belt fuelled; underground-belt fuelled; splitter fuelled",
        "a drill on any belt is fuelled and isn't taken for one that feeds nothing"
    );
    let line = server.mod_lua(LINE).await?;
    println!("line:\n{line}");
    let branch = server.mod_lua(BRANCH).await?;
    println!("branch: {branch}");
    check_eq!(
        "belts/group",
        group.trim(),
        GROUP_SEEN,
        "what the group read sees"
    );
    check_eq!("belts/line", line.trim(), LINE_SEEN, "the drill's line");
    check_eq!(
        "belts/branch",
        branch.trim(),
        BRANCH_SEEN,
        "where a branch is fed from"
    );
    println!("Belts test passed.");
    Ok(())
}

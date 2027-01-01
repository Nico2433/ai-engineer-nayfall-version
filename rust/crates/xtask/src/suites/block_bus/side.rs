//! A side named by the compass (`goal` add's `side`): a bus of each heading, both sides it has, one it hasn't, a side with
//! no room, and the side kept by a resume. The mark is always right of the flow, so half of these are asked against it.
//! And a mark on the ground beside the bus, as a player says "on that side of it". Where the block stands is judged from map coordinates, not by the mod's own words for them.
use super::super::block_build::{ITEMS, remember, wait};
use super::super::util::modj;
use super::reading::{CUT, FOUR_FURNACES};
use super::{APP, CASES, Case, PLATES, RED, T, later, mark, spot, world};
use crate::server::Server;
use crate::{R, check};
use serde_json::{Value, json};

const fn heading(dir: u8) -> Case {
    Case {
        name: "a side named",
        goal: RED,
        dir,
        side: 1,
        lines: PLATES,
    }
}

/// Where the newest goal's block is: whether a site was taken, a point in its middle, and why it stands still.
const SITED: &str = r#"local goal for _, g in ipairs(mod('goals').list(storage.who)) do if g.hung then goal = g end end
    local b = goal and mod('block_build').get(goal.hung.block)
    local out = {status = goal and goal.status, phase = b and b.phase, why = b and b.why}
    if b and b.site and b.block then local p = mod('frame').at(b.site.m, b.site.o, b.block.w / 2, b.block.h / 2) out.x, out.y = p.x, p.y end
    rcon.print(helpers.table_to_json(out))"#;

pub(super) async fn fresh(server: &Server, case: &Case) -> R<()> {
    modj(server, "for _, g in ipairs(mod('goals').list(storage.who)) do if g.status ~= 'CANCELLED' then mod('tools').run(storage.who, 'goal', {action = 'cancel', id = g.id}) end end rcon.print('{}')").await?;
    later(server, 120).await?;
    modj(server, &world(case)).await?;
    modj(server, ITEMS).await?;
    later(server, 3600).await
}

/// `goal` with `args`: its result, or the error's words.
pub(super) async fn ask(server: &Server, args: Value) -> R<Result<Value, String>> {
    let r = server.game(APP).tool("goal", args).await?;
    Ok(if r.ok {
        Ok(r.result)
    } else {
        Err(r.error.to_string())
    })
}

/// Once the block has its site, or the goal is blocked.
async fn sited(server: &Server) -> R<Value> {
    server
        .until("a site or a refusal", 400.0, async || {
            let v = modj(server, SITED).await?;
            Ok((v["x"].is_number() || v["status"] == json!("BLOCKED")).then_some(v))
        })
        .await
}

/// Whether the block's middle lies on `side` of both lines: they run through the map's middle, two tiles wide.
fn stands(at: &Value, side: &str) -> bool {
    let (Some(x), Some(y)) = (at["x"].as_f64(), at["y"].as_f64()) else {
        return false;
    };
    match side {
        "north" => y < -2.0,
        "south" => y > 2.0,
        "east" => x > 2.0,
        _ => x < -2.0,
    }
}

pub(super) async fn side_named(server: &Server) -> R<()> {
    server.lua("rcon.print(1)").await?;
    modj(server, &world(&heading(1))).await?;
    server
        .game(APP)
        .test_spawn(Some((-4.0, 24.0)), None, None)
        .await?;
    modj(
        server,
        "storage.who = mod('util').engineer_order()[1] game.speed = 30 rcon.print('{}')",
    )
    .await?;
    let names = ["north", "east", "south", "west"];
    for dir in 0..4u8 {
        let case = heading(dir);
        let (x, y) = mark(&case);
        let across = [names[(dir as usize + 1) % 4], names[(dir as usize + 3) % 4]];
        for side in across {
            fresh(server, &case).await?;
            let added = ask(server, json!({"item": RED, "x": x, "y": y, "side": side})).await?;
            check!(T, added.is_ok(), "{side} of a bus heading {dir}: {added:?}");
            let at = sited(server).await?;
            println!("  bus heading {}, side {side}: {at}", names[dir as usize]);
            check!(
                T,
                stands(&at, side),
                "asked {side} of a bus heading {}: {at}",
                names[dir as usize]
            );
        }
        // A side the bus doesn't have is refused by the tool, saying which it has, and no goal is left.
        fresh(server, &case).await?;
        let wrong = names[dir as usize];
        let said = ask(server, json!({"item": RED, "x": x, "y": y, "side": wrong})).await?;
        let words = said.as_ref().err().map_or("", String::as_str);
        println!("  {words}");
        check!(
            T,
            words.contains(&format!("heads {wrong}")) && across.iter().all(|s| words.contains(s)),
            "{wrong} of a bus heading {wrong}: {said:?}"
        );
    }

    // No room on the side asked for (walls along it): said, with the other side; nothing built there. Room again and a
    // resume: still the asked side, though the mark is on the other one.
    let case = heading(1);
    let (x, y) = (0.5, -2.5);
    fresh(server, &case).await?;
    modj(server, "for i = -39, 59 do game.surfaces[1].create_entity{name = 'stone-wall', position = {i + 0.5, 5.5}, force = game.forces.player} end rcon.print('{}')").await?;
    let added = ask(
        server,
        json!({"item": RED, "x": x, "y": y, "side": "south"}),
    )
    .await?;
    let id = added.map_err(|e| format!("[{T}] no room: {e}"))?["id"].clone();
    remember(server, &id).await?;
    let at = sited(server).await?;
    let why = at["why"].as_str().unwrap_or("");
    println!("  {why}");
    check!(
        T,
        at["x"].is_null()
            && why.contains("south of the bus (the side you asked for)")
            && why.contains("stone-wall")
            && why.contains("ask again with side north"),
        "no room south: {at}"
    );
    modj(server, "for _, w in ipairs(game.surfaces[1].find_entities_filtered{name = 'stone-wall'}) do w.destroy() end rcon.print('{}')").await?;
    let back = ask(server, json!({"action": "resume", "id": id})).await?;
    check!(T, back.is_ok(), "resume: {back:?}");
    let at = sited(server).await?;
    check!(T, stands(&at, "south"), "resumed, still south: {at}");

    // Asked again on the other side while it stands for this one: refused, not answered with the old one.
    let other = ask(server, json!({"item": RED, "side": "north"})).await?;
    let words = other.as_ref().err().map_or("", String::as_str);
    check!(
        T,
        words.contains("cancel it, then add again with side north"),
        "another side is another request: {other:?}"
    );

    // No place named: the bus is found, and the side still holds.
    fresh(server, &case).await?;
    modj(server, "storage.pings = {} rcon.print('{}')").await?;
    let found = ask(server, json!({"item": RED, "side": "north"})).await?;
    check!(T, found.is_ok(), "no place: {found:?}");
    let at = sited(server).await?;
    check!(T, stands(&at, "north"), "a bus found, north: {at}");

    // No bus where it was asked: built the usual way, and the side said to mean nothing there.
    fresh(server, &case).await?;
    let none = ask(
        server,
        json!({"item": RED, "x": 0.5, "y": 60.5, "side": "north"}),
    )
    .await?;
    let none = none.map_err(|e| format!("[{T}] no bus: {e}"))?;
    check!(
        T,
        none["side_ignored"].is_string(),
        "no bus, side said to be unused: {none}"
    );
    Ok(())
}

/// A mark 20 tiles beside the bus means that bus and that side (the owner's was 13 off, and was told there was no bus,
/// 2027-01-01); 40 off it means the ground. What the bus lacks is made the usual way there, and where that can't be done
/// either the answer is what the bus lacks.
pub(super) async fn beside(server: &Server) -> R<()> {
    let case = heading(1);
    server.lua("rcon.print(1)").await?;
    modj(server, &world(&case)).await?;
    server
        .game(APP)
        .test_spawn(Some((-4.0, 24.0)), None, None)
        .await?;
    modj(
        server,
        "storage.who = mod('util').engineer_order()[1] game.speed = 30 rcon.print('{}')",
    )
    .await?;
    // 28 lines two tiles apart, 82 across: the same bus from either edge and from beside it (the owner's is 80, and read from its
    // east its last lines weren't there).
    let read = modj(
        server,
        r#"local s, f, R, F = game.surfaces[1], game.forces.player, mod('bus_read'), mod('bus_find') local put = {}
        for k = 0, 27 do for x = -20, 20 do put[#put + 1] = s.create_entity{name = 'transport-belt', position = {x + 0.5, k * 3 - 89.5}, direction = defines.direction.east, force = f} end end
        for k = 0, 27 do for i = 1, 41 do local b = put[k * 41 + i] b.get_transport_line(1).insert_at(0.5, {name = k == 0 and 'iron-stick' or 'stone'}) end end
        local out = {} for n, y in ipairs({-89.5, -47.5, -8.5}) do local b, why = R.read(s, f, {x = 0.5, y = y}) out[n] = b and {#b.lines, b.lines[1].lanes.left} or mod('words.init').say(why) end
        local b, on = F.beside(s, f, {x = 0.5, y = -99.5}, 32) out[4] = b and {#b.lines, b.lines[1].lanes.left, on.y}
        for _, e in ipairs(put) do e.destroy() end rcon.print(helpers.table_to_json(out))"#,
    )
    .await?;
    println!("  a bus 82 tiles across: {read}");
    check!(
        T,
        (0..4).all(|n| read[n][0] == json!(28) && read[n][1] == json!("iron-stick")),
        "read whole from both its edges, its middle and beside it: {read}"
    );
    for (row, side) in [(21.5, "south"), (-19.5, "north")] {
        fresh(server, &case).await?;
        let (x, y) = spot(&case, 0.5, row);
        let added = ask(server, json!({"item": RED, "x": x, "y": y})).await?;
        let at = sited(server).await?;
        println!("  marked {side} of it: {at}");
        check!(
            T,
            stands(&at, side),
            "marked {side} of the bus, 20 tiles off: {at} {added:?}"
        );
    }
    fresh(server, &case).await?;
    let (x, y) = spot(&case, 0.5, 41.5);
    let far = ask(server, json!({"item": RED, "x": x, "y": y})).await??;
    println!("  40 tiles off: {}", far["not_from_the_bus"]);
    check!(
        T,
        far["not_from_the_bus"]
            .as_str()
            .is_some_and(|w| w.contains("no bus within 32 tiles")),
        "40 tiles off is no mark of the bus's: {far}"
    );
    // The iron line ends at the mark: it hangs up the bus from it, where the line runs.
    fresh(server, &case).await?;
    modj(server, "for _, e in ipairs(game.surfaces[1].find_entities_filtered{type = 'transport-belt', area = {{1, 0.1}, {70, 0.9}}}) do e.destroy() end rcon.print('{}')").await?;
    later(server, 600).await?;
    let (x, y) = spot(&case, 0.5, 21.5);
    ask(server, json!({"item": RED, "x": x, "y": y})).await??;
    let at = sited(server).await?;
    println!("  a line ending past the mark: {at}");
    check!(
        T,
        stands(&at, "south") && at["x"].as_f64().is_some_and(|x| x < 4.0),
        "it hangs where the line still runs: {at}"
    );
    // Made by no block (a furnace's), and the usual way blocked, by a goal that stands so already too: what the bus can't is the
    // answer, never "that goal makes it already".
    fresh(server, &case).await?;
    modj(server, "local G, rec = mod('goals'), storage.engineers[storage.who] local g = G.add(rec, 'steel-plate', 10, 'PLAYER') \
        G.blocked(g, {{code = 'NO_PATCH', text = 'the test'}}) local add = G.add G.add = function(...) G.add = add return g, true end rcon.print('{}')").await?;
    let (x, y) = spot(&case, 0.5, 21.5);
    let added = ask(server, json!({"item": "steel-plate", "x": x, "y": y})).await??;
    let id = added["id"].clone();
    let v = server
        .until("a refusal", 400.0, async || {
            let v = modj(server, &format!("local g = mod('goals').get(storage.who, {id}) rcon.print(helpers.table_to_json({{status = g.status, reason = g.reason}}))")).await?;
            Ok((v["status"] != json!("ACTIVE")).then_some(v))
        })
        .await?;
    println!("  made by no block: {v}");
    let why = v["reason"].as_str().unwrap_or("");
    check!(
        T,
        v["status"] == json!("BLOCKED")
            && why.contains("isn't made by an assembling machine")
            && why.contains("blocked too (NO_PATCH)"),
        "the bus's reason, and the other way's code: {v}"
    );
    // The copper line stands empty: the base's own furnaces give it, so the usual way is open.
    for open in [true, false] {
        fresh(server, &case).await?;
        modj(server, CUT).await?;
        later(server, 3600).await?;
        if !open {
            modj(server, "local G = mod('goals') local add = G.add G.add = function(rec, ...) G.add = add local g, stood = add(rec, ...) \
                G.block(rec, g, 'NO_PLACEMENT', 'the test') return g, stood end rcon.print('{}')").await?;
        }
        let (x, y) = spot(&case, 0.5, 21.5);
        let added = ask(server, json!({"item": RED, "x": x, "y": y})).await??;
        let id = added["id"].clone();
        let v = server
            .until("the usual way, or a refusal", 400.0, async || {
                let v = modj(server, &format!("local g = mod('goals').get(storage.who, {id}) local n = 0 for _, x in ipairs(mod('goals').list(storage.who)) do if x.status ~= 'CANCELLED' then n = n + 1 end end \
                    rcon.print(helpers.table_to_json({{hung = g.hung ~= nil, status = g.status, reason = g.reason, goals = n}}))")).await?;
                Ok((v["hung"] != json!(true) || v["status"] == json!("BLOCKED")).then_some(v))
            })
            .await?;
        println!("  a line empty, the usual way open {open}: {v}");
        let why = v["reason"].as_str().unwrap_or("");
        check!(
            T,
            if open {
                v["hung"] == json!(false) && v["status"] == json!("ACTIVE")
            } else {
                v["hung"] == json!(true)
                    && why.contains("takes copper-plate")
                    && !why.contains("the test")
                    && v["goals"] == json!(1)
            },
            "the usual way open {open}: {v}"
        );
    }
    Ok(())
}

/// One furnace's iron, less than a single green science machine takes: the smallest block goes up all the same, sized to what the
/// line brings, and says so. (The owner's uranium-238, scarce for now.)
pub(super) async fn thin(server: &Server) -> R<()> {
    let case = &CASES[4];
    server.lua("rcon.print(1)").await?;
    modj(server, &world(case)).await?;
    server
        .game(APP)
        .test_spawn(Some((-4.0, 24.0)), None, None)
        .await?;
    modj(
        server,
        "storage.who = mod('util').engineer_order()[1] game.speed = 30 rcon.print('{}')",
    )
    .await?;
    modj(server, ITEMS).await?;
    later(server, 3600).await?;
    modj(
        server,
        &FOUR_FURNACES.replace("for k = 1, 4 do", "for k = 1, 1 do"),
    )
    .await?;
    let (x, y) = mark(case);
    let added = ask(
        server,
        json!({"item": "logistic-science-pack", "x": x, "y": y}),
    )
    .await??;
    remember(server, &added["id"]).await?;
    wait(server, "the block built", |s| {
        s["phase"] == json!("measure")
    })
    .await?;
    let got = modj(server, "local b = mod('block_build').get(storage.block) local per = 0 for _, e in ipairs(b.block.entities) do \
        if e.kind == 'machine' and e.step and e.step.recipe == b.goal then per = per + 1 end end \
        rcon.print(helpers.table_to_json({rate = b.block.rate, finals = per, part = b.block.part, even = math.abs(b.takes['iron-plate'] - b.left['iron-plate']) < 0.001, said = b.warning}))").await?;
    println!("  {got}");
    let d = |v: &Value| v.as_f64().unwrap_or(0.0);
    check!(
        T,
        got["finals"] == json!(1)
            && d(&got["part"]["part"]) > 0.1
            && d(&got["part"]["part"]) < 1.0
            && got["even"] == json!(true),
        "one machine, and what it takes is what the line brings: {got}"
    );
    check!(
        T,
        got["said"]
            .as_str()
            .is_some_and(|w| w
                .contains("enough to keep the smallest block of logistic-science-pack busy about")),
        "and it says so: {got}"
    );
    Ok(())
}

/// Lua: what the refusal of a military science block says to put on a bus of `%LINES%`, before and after each part is tried there, and how
/// many ticks that took.
const ADVISED: &str = r#"local rec = storage.engineers[storage.who] local e, A, P, S, say = rec.entity, mod('block_advice'), mod('block_plan'), mod('block_shape'), mod('words.init').say
    for _, n in ipairs({'military-science-pack', 'piercing-rounds-magazine', 'grenade', 'stone-wall'}) do e.force.recipes[n].enabled = true end
    local bus, left = {lines = {}}, {}
    for k, n in ipairs({%LINES%}) do bus.lines[k] = {y = k, lanes = {left = n, right = n}} left[n] = true end
    local b = {goal = 'military-science-pack', bus = bus, names = {belt = 'transport-belt', pole = 'small-electric-pole'}, mark = {x = 0, y = 0}}
    local spec, why = P.spec{item = b.goal, bus = left, force = e.force, surface = e.surface, center = b.mark, belt = b.names.belt,
      pole = mod('knowledge.poles').facts(prototypes.entity[b.names.pole], 'normal')}
    if spec then local s = S.start(spec) repeat until S.step(s) why = s.why end
    local first, a, n, got = say(why), A.start(why.made), 0, nil
    repeat got, n = A.step(a, b, rec), n + 1 until got or n > 5000
    why.tried, why.none, why.made = true, not got[1] or nil, got[1] and got or why.made
    rcon.print(helpers.table_to_json({first = first, got = say(why), ticks = n, again = A.wanted(b, why)}))"#;

/// A block refused for the parts it would have to make: only those that do, on the bus, are named. (The owner's production science named
/// three, and with two of them there it was refused again.)
pub(super) async fn advised(server: &Server) -> R<()> {
    server.lua("rcon.print(1)").await?;
    modj(server, &world(&CASES[0])).await?;
    server
        .game(APP)
        .test_spawn(Some((-4.0, 24.0)), None, None)
        .await?;
    modj(
        server,
        "storage.who = mod('util').engineer_order()[1] rcon.print('{}')",
    )
    .await?;
    for (last, first, put) in [
        (
            "stone-wall",
            "put piercing-rounds-magazine or grenade on the bus",
            "put piercing-rounds-magazine on the bus",
        ),
        (
            "stone-brick",
            "put piercing-rounds-magazine, grenade or stone-wall on the bus",
            "put more than one of piercing-rounds-magazine, grenade or stone-wall on the bus",
        ),
    ] {
        let lines = format!("'iron-plate', 'copper-plate', 'steel-plate', 'coal', '{last}'");
        let v = modj(server, &ADVISED.replace("%LINES%", &lines)).await?;
        println!("  with {last}: {v}");
        check!(
            T,
            v["first"].as_str().is_some_and(|w| w.contains(first))
                && v["got"].as_str().is_some_and(|w| w.contains(put))
                && v["again"] == json!(false),
            "only what is enough is named: {v}"
        );
    }
    Ok(())
}

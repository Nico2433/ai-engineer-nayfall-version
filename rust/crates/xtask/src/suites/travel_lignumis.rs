//! `travel` by Lignumis's one-way wooden rocket, with the real mod from the owner's mods folder (read-only; skipped with its reason
//! when it isn't there). Two real provisional silos are made ready by the game, so Lignumis itself puts the holds on them. What stays
//! unproven: a player's own launch (no player in a headless game), and with it the refusal for players left behind.
use super::util::modj;
use crate::harness::Session;
use crate::server::{Server, StartOptions};
use crate::suites::ports;
use crate::{R, check, check_eq};
use serde_json::{Value, json};

const T: &str = "travel/lignumis";

/// (The plate count adds back any magazines the engineer crafted of them on the way.) Engineers 0 (`a`) and 880 (`b`), the silos' surface, and what each job said.
const HEAD: &str = r##"local a, b = storage.engineers[0], storage.engineers[880] local s = game.surfaces.lignumis local f = game.forces.player
local function go(rec, args) local ok, err = pcall(mod("jobs").start, rec, "travel", args) return ok and "" or (type(err) == "table" and err.message or tostring(err)) end
local function ended(rec) local out = {} for _, ev in ipairs(storage.events) do if ev.engineer == rec.id and (ev.kind == "job_done" or ev.kind == "job_failed") then out[#out + 1] = helpers.table_to_json({kind = ev.kind, data = ev.data}) end end return table.concat(out, " ") end
local function holds() return s.find_entities_filtered{name = "provisional-rocket-silo-ready"} end
local function count(e, n) return e.get_item_count(n) end "##;

async fn lua(server: &Server, code: &str) -> R<Value> {
    modj(server, &format!("{HEAD}{code}").replace('\n', " ")).await
}

async fn say(server: &Server, expr: &str) -> R<String> {
    let v = lua(
        server,
        &format!("rcon.print(helpers.table_to_json({{v = {expr}}}))"),
    )
    .await?;
    Ok(v["v"]
        .as_str()
        .map_or_else(|| v["v"].to_string(), str::to_string))
}

async fn refusal(server: &Server, why: &str) -> R<()> {
    let got = say(server, r#"go(a, {to = "nauvis"})"#).await?;
    check!(T, got.contains(why), "refused with '{why}': {got}");
    Ok(())
}

/// Its parts and fuel to the provisional silo at (x, 0): the game readies the rocket and Lignumis puts the hold on it.
async fn ready_silo(server: &Server, x: i32) -> R<()> {
    let n = say(server, "#holds()").await?;
    lua(server, &format!(r#"local silo = s.find_entities_filtered{{name = "provisional-rocket-silo", position = {{{x}, 0}}, radius = 3}}[1] silo.get_fuel_inventory().insert{{name = "coal", count = 40}} silo.rocket_parts = silo.prototype.rocket_parts_required rcon.print("{{}}")"#)).await?;
    server
        .until("Lignumis's ready rocket (its hold)", 180.0, async || {
            Ok((say(server, "#holds()").await? != n).then_some(()))
        })
        .await
}

/// The end of `who`'s travel job (its `n`th job end).
async fn arrives(server: &Server, who: &str) -> R<String> {
    server
        .until("the one-way trip to end", 240.0, async || {
            let e = say(server, &format!("ended({who})")).await?;
            Ok((!e.is_empty()).then_some(e))
        })
        .await
}

pub async fn run(s: &Session) -> R<()> {
    let mods = engineer_core::modinstall::mods_dir()?;
    let has = std::fs::read_dir(&mods)
        .map(|d| {
            d.flatten()
                .any(|f| f.file_name().to_string_lossy().starts_with("lignumis_"))
        })
        .unwrap_or(false);
    if !has {
        println!(
            "travel/lignumis: skipped, no lignumis zip in {}",
            mods.display()
        );
        return Ok(());
    }
    let mut o = StartOptions::port(ports::TRAVEL);
    o.space_age = true;
    o.mods = vec!["lignumis".into()];
    // A chest that only refuses to be filled (an output, as Rubia's grabber): taken from as any chest.
    let out = "aie-test-output-chest";
    o.fixture_mods.push((
        out.into(),
        vec![
            (
                "info.json".into(),
                json!({"name": out, "version": "1.0.0", "title": out, "author": "test", "factorio_version": "2.1", "dependencies": ["base"]}).to_string(),
            ),
            (
                "data.lua".into(),
                format!(r#"local c = table.deepcopy(data.raw.container["wooden-chest"]) c.name = "{out}" c.minable = nil c.flags = {{"placeable-neutral", "player-creation", "no-automated-item-insertion"}} data:extend({{c}})"#),
            ),
        ],
    ));
    s.server(o, async |server: &Server| case(server).await)
        .await
}

async fn case(server: &Server) -> R<()> {
    server.lua("rcon.print(1)").await?;
    server
        .lua(concat!(
            "local f=game.forces.player game.speed=10 local s=game.planets.lignumis.surface or game.planets.lignumis.create_surface() ",
            "s.peaceful_mode=true s.request_to_generate_chunks({0,0},4) s.force_generate_chunk_requests() ",
            "for _,e in pairs(s.find_entities_filtered{area={{-60,-60},{80,60}}}) do e.destroy() end ",
            "local t={} for x=-60,80 do for y=-40,40 do t[#t+1]={name='grass-1',position={x,y}} end end s.set_tiles(t) ",
            "local n=game.surfaces.nauvis n.peaceful_mode=true n.request_to_generate_chunks({0,0},4) n.force_generate_chunk_requests() ",
            "for _,e in pairs(n.find_entities_filtered{force='enemy'}) do e.destroy() end ",
            "local t2={} for x=-30,30 do for y=-30,30 do t2[#t2+1]={name='grass-1',position={x,y}} end end n.set_tiles(t2) rcon.print(1)",
        ))
        .await?;
    server
        .game("travel")
        .test_spawn(Some((0.0, 0.0)), Some("lignumis"), None)
        .await?;
    lua(server, r##"local E = mod("engineer") local rec = E.create(88, s, f, {x = 0, y = 8}, {1, 1, 1}, "Second", 880) rec.kit_given = true rcon.print("{}")"##).await?;
    // 40 stacks of wood and one of plates: one stack more than the hold takes.
    lua(server, r##"for _, rec in ipairs({a, b}) do local e = rec.entity e.clear_items_inside() e.get_inventory(defines.inventory.character_armor).insert{name = "heavy-armor"} e.get_inventory(defines.inventory.character_guns).insert{name = "pistol"} e.get_inventory(defines.inventory.character_ammo).insert{name = "firearm-magazine", count = 10} end
a.entity.insert{name = "iron-plate", count = 100} a.entity.insert{name = "wood", count = 4000} b.entity.insert{name = "copper-plate", count = 30}
rcon.print("{}")"##).await?;

    lua(server, r#"for _, x in ipairs({20, 36}) do s.create_entity{name = "provisional-rocket-silo", position = {x, 0}, force = f, raise_built = true} end rcon.print("{}")"#).await?;
    refusal(server, "planet-discovery-nauvis isn't researched").await?;
    lua(server, r#"f.research_all_technologies() rcon.print("{}")"#).await?;
    refusal(server, "nobody has arrived on nauvis yet").await?;
    server
        .lua("__lignumis__ storage.nauvis_visited = true rcon.print(1)")
        .await?;
    refusal(server, "no rocket of yours here is ready").await?;
    ready_silo(server, 20).await?;
    ready_silo(server, 36).await?;

    // The guard: our launcher passes them over.
    let guard = say(server, r#"(function() local silo, states = mod("ship").silo(a) return tostring(silo) .. " " .. table.concat(states, "; ") end)()"#).await?;
    check!(
        T,
        guard.starts_with("nil ") && guard.matches("doesn't fly to ships").count() == 2,
        "the silos are never launched by us: {guard}"
    );

    // The hold is its owner's: not filled, taken from, mined, marked or counted; and a loaded one isn't flown with.
    let hands = say(server, r#"(function() for _, h in ipairs(holds()) do h.insert{name = "coal", count = 5} end
local C, out = mod("containers"), {} local h = holds()[1] local at = {x = h.position.x, y = h.position.y, item = "coal", count = 1}
for _, kind in ipairs({"take", "insert"}) do local ok, err = pcall(mod("jobs").start, a, kind, at) out[#out + 1] = ok and (kind .. " started") or (type(err) == "table" and err.message or tostring(err)) end
local ok, err = pcall(mod("jobs").start, a, "pickup", {x = at.x, y = at.y, external = true, force = true}) out[#out + 1] = ok and ("pickup " .. tostring(a.job and a.job.name)) or (type(err) == "table" and err.message or tostring(err))
local silo = s.find_entities_filtered{name = "provisional-rocket-silo", position = h.position, radius = 0.5}[1]
out[#out + 1] = "stays " .. tostring(C.stays(h)) .. tostring(C.stays(silo)) .. " hands_off " .. tostring(C.hands_off(h)) .. " coal " .. h.get_item_count("coal") return table.concat(out, " | ") end)()"#).await?;
    // (A take or insert at that spot reaches the silo underneath, its fuel: never the hold. Mining the silo would orphan the hold.)
    check!(
        T,
        !hands.contains("pickup pickup")
            && hands.contains("I don't mine it")
            && hands.contains("stays truetrue hands_off true"),
        "the hold is left alone and the silo under it not mined: {hands}"
    );
    lua(server, r#"mod("jobs").cancel(a) rcon.print("{}")"#).await?;
    let at = say(
        server,
        r#"holds()[1].position.x .. "," .. holds()[1].position.y"#,
    )
    .await?;
    let (x, y) = at.split_once(',').ok_or("no hold position")?;
    let r = server
        .game("travel")
        .tool(
            "deconstruct",
            json!({"x": x.parse::<f64>().unwrap_or(0.0), "y": y.parse::<f64>().unwrap_or(0.0), "radius": 2}),
        )
        .await?;
    check!(T, r.ok, "deconstruct answers: {}", r.error);
    let marked = say(server, r#"(function() local at = holds()[1].position
local out = "" for _, e in ipairs(s.find_entities_filtered{position = at, radius = 0.5}) do if e.to_be_deconstructed() then out = out .. e.name .. " " end end
return out .. holds()[1].get_item_count("coal") end)()"#).await?;
    check_eq!(
        T,
        marked.as_str(),
        "5",
        "neither is marked, and the hold keeps what was in it"
    );
    refusal(server, "somebody else put in").await?;
    lua(server, r#"for _, h in ipairs(holds()) do h.get_inventory(defines.inventory.chest).clear() end rcon.print("{}")"#).await?;
    let free = say(server, r#"(function() local c = s.create_entity{name = "aie-test-output-chest", position = {-4.5, -6.5}, force = f} c.insert{name = "coal", count = 3}
local had = count(a.entity, "coal") local ok, err = pcall(mod("jobs").start, a, "take", {x = c.position.x, y = c.position.y, item = "coal", count = 3}) storage.t_had = had
return tostring(mod("containers").hands_off(c)) .. " " .. tostring(ok) end)()"#).await?;
    check_eq!(
        T,
        free.as_str(),
        "false true",
        "a chest that only refuses filling is taken from as any chest"
    );
    server
        .until("the coal to be taken", 60.0, async || {
            Ok(
                (say(server, r#"count(a.entity, "coal") - storage.t_had"#).await? == "3")
                    .then_some(()),
            )
        })
        .await?;
    lua(
        server,
        r#"a.entity.remove_item{name = "coal", count = 100} rcon.print("{}")"#,
    )
    .await?;

    refusal(server, "nowhere to leave the rest").await?;
    lua(server, r##"local c = s.create_entity{name = "steel-chest", position = {-8.5, 0.5}, force = f} mod("memory").designate(a, c, "storage") rcon.print("{}")"##).await?;

    // The trips, one engineer after the other.
    let started = game_tick(server).await?;
    let why = say(server, r#"(storage.events and (function() storage.events = {} return go(a, {to = "nauvis"}) end)())"#).await?;
    check_eq!(T, why.as_str(), "", "the trip starts");
    let done = arrives(server, "a").await?;
    check!(
        T,
        done.contains("job_done") && done.contains("one way") && done.contains("by_script"),
        "the first arrives: {done}"
    );
    let took = game_tick(server).await? - started;
    check!(
        T,
        took >= 23 * 60,
        "it takes as long as a player's flight ({took} ticks)"
    );
    let first = say(server, r#"(function() local e = a.entity local ar = e.get_inventory(defines.inventory.character_armor)[1] local c = s.find_entities_filtered{name = "steel-chest"}[1]
return table.concat({e.surface.name, ar.valid_for_read and ar.name or "", e.get_inventory(defines.inventory.character_guns).get_item_count(), count(e, "iron-plate") + 4 * (count(e, "firearm-magazine") - 10), count(e, "wood"), c.get_item_count("wood"), #holds(), s.count_entities_filtered{name = "provisional-rocket-silo"}, a.auto_at}, " ") end)()"#).await?;
    check_eq!(
        T,
        first.as_str(),
        "nauvis heavy-armor 1 100 0 4000 1 1 nauvis",
        "with what it wore and the hold carried; the wood in its chest; its silo gone, the other left"
    );
    lua(server, r#"storage.events = {} rcon.print("{}")"#).await?;
    let why = say(server, r#"go(b, {to = "nauvis"})"#).await?;
    check_eq!(T, why.as_str(), "", "the second starts");
    let done = arrives(server, "b").await?;
    check!(T, done.contains("job_done"), "the second arrives: {done}");
    let both = say(server, r#"(function() return table.concat({b.entity.surface.name, count(b.entity, "copper-plate"), #holds(), s.count_entities_filtered{name = "provisional-rocket-silo"}, s.count_entities_filtered{type = {"cargo-pod", "rocket-silo-rocket"}}}, " ") end)()"#).await?;
    check_eq!(
        T,
        both.as_str(),
        "nauvis 30 0 0 0",
        "both rockets used up, nothing of them left"
    );

    // A minute on: alive, working on the other side.
    let after = game_tick(server).await? + 3600;
    server
        .until("a game minute on nauvis", 120.0, async || {
            Ok((game_tick(server).await? >= after).then_some(()))
        })
        .await?;
    lua(server, r#"storage.events = {} local e = a.entity mod("jobs").start(a, "walk", {x = e.position.x + 6, y = e.position.y}) rcon.print("{}")"#).await?;
    let walked = arrives(server, "a").await?;
    check!(
        T,
        walked.contains("job_done"),
        "it walks on nauvis: {walked}"
    );
    println!("  travel/lignumis: guard, hold left alone, refusals, two one-way trips");
    Ok(())
}

async fn game_tick(server: &Server) -> R<i64> {
    Ok(say(server, "game.tick").await?.parse().unwrap_or(0))
}

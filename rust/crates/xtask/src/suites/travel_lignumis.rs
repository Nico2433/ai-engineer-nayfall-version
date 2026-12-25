//! `travel` by Lignumis's one-way wooden rocket, with the real mod from the owner's mods folder (read-only; skipped with its reason
//! when it isn't there). Real provisional silos are made ready by the game, so Lignumis itself puts the holds on them; three engineers
//! launch at once, the world is saved in mid-flight and loaded. What stays unproven: a player's own launch (no player in a headless
//! game), and with it the refusal for players left behind.
use super::util::modj;
use crate::harness::Session;
use crate::server::{Server, StartOptions, root};
use crate::suites::ports;
use crate::{R, check, check_eq};
use serde_json::{Value, json};

const T: &str = "travel/lignumis";

/// (The plate count adds back any magazines the engineer crafted of them on the way.) Engineers 0 (`a`) and 880 (`b`), the silos' surface, and what each job said.
const HEAD: &str = r##"local a, b = storage.engineers[0], storage.engineers[880] local s = game.surfaces.lignumis local f = game.forces.player
local function go(rec, args) local ok, err = pcall(mod("jobs").start, rec, "travel", args) return ok and "" or (type(err) == "table" and err.message or tostring(err)) end
local function ended(rec) local out = {} for _, ev in ipairs(storage.events) do if ev.engineer == rec.id and (ev.kind == "job_done" or ev.kind == "job_failed") then out[#out + 1] = helpers.table_to_json({kind = ev.kind, data = ev.data}) end end return table.concat(out, " ") end
local function holds() return s.find_entities_filtered{name = "provisional-rocket-silo-ready"} end
local function count(e, n) return e.get_item_count(n) end
local function copies() return s.find_entities_filtered{name = "ai-engineer-wooden-silo"} end
local function pack(rec) local e, t = rec.entity, {} for _, id in ipairs({defines.inventory.character_main, defines.inventory.character_armor, defines.inventory.character_guns, defines.inventory.character_ammo, defines.inventory.character_trash}) do for _, c in ipairs(e.get_inventory(id).get_contents()) do t[#t + 1] = id .. ":" .. c.name .. "=" .. c.count end end local ar = e.get_inventory(defines.inventory.character_armor)[1] if ar.valid_for_read and ar.grid then for _, q in ipairs(ar.grid.equipment) do t[#t + 1] = "grid:" .. q.name end end table.sort(t) return table.concat(t, " ") end
local function flight() local t = {} for _, x in ipairs(copies()) do local st for k, v in pairs(defines.rocket_silo_status) do if v == x.rocket_silo_status then st = k end end local r = x.rocket t[#t + 1] = st .. " " .. (r and string.format("rocket %.2f", r.position.y) or "no rocket") end for _, rec in pairs(storage.engineers) do if rec.entity and rec.entity.valid then local pod = rec.entity.cargo_pod t[#t + 1] = rec.id .. (pod and (" in pod " .. pod.cargo_pod_state .. string.format(" %.2f", rec.entity.position.y)) or " on foot") end end table.sort(t) return table.concat(t, "; ") end "##;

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
        let why = format!("no lignumis zip in {}", mods.display());
        crate::case::skip("travel/lignumis", &why);
        return Ok(());
    }
    let save = root().join(".local").join("travel-lignumis-save.zip");
    std::fs::create_dir_all(save.parent().expect("a parent")).map_err(|e| e.to_string())?;
    let mut before = String::new();
    s.server(options(ports::TRAVEL), async |server: &Server| {
        before = case(server).await?;
        server.keep_save(&save).await
    })
    .await?;
    let mut again = options(ports::TRAVEL_2);
    again.save = Some(save.clone());
    let done = s
        .server(again, async |server: &Server| landed(server, &before).await)
        .await;
    let _ = std::fs::remove_file(&save);
    done
}

fn options(port: u16) -> StartOptions {
    let mut o = StartOptions::port(port);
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
    o
}

/// Up to the middle of three flights; returns what the two who stay alive carry.
async fn case(server: &Server) -> R<String> {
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
    lua(server, r##"local E = mod("engineer") local rec = E.create(88, s, f, {x = 0, y = 8}, {1, 1, 1}, "Second", 880) rec.kit_given = true local third = E.create(89, s, f, {x = 0, y = 12}, {1, 1, 1}, "Third", 881) third.kit_given = true rcon.print("{}")"##).await?;
    // 40 stacks of wood and one of plates: one stack more than the hold takes.
    lua(server, r##"for _, rec in ipairs({a, b}) do local e = rec.entity e.clear_items_inside() e.get_inventory(defines.inventory.character_armor).insert{name = "heavy-armor"} e.get_inventory(defines.inventory.character_guns).insert{name = "pistol"} e.get_inventory(defines.inventory.character_ammo).insert{name = "firearm-magazine", count = 10} end
a.entity.insert{name = "coal", count = 2000} a.entity.insert{name = "gun-turret", count = 5} a.entity.insert{name = "wood-darts-magazine", count = 100} a.entity.insert{name = "iron-plate", count = 100} b.entity.insert{name = "copper-plate", count = 30} b.entity.insert{name = "gun-turret", count = 5}
local ar = b.entity.get_inventory(defines.inventory.character_armor) ar.clear() ar.insert{name = "power-armor"} ar[1].grid.put{name = "solar-panel-equipment"} b.entity.insert{name = "stone", count = 1950}
rcon.print("{}")"##).await?;

    lua(server, r#"for _, x in ipairs({20, 36, 52}) do s.create_entity{name = "provisional-rocket-silo", position = {x, 0}, force = f, raise_built = true} end rcon.print("{}")"#).await?;
    refusal(server, "planet-discovery-nauvis isn't researched").await?;
    lua(server, r#"f.research_all_technologies() rcon.print("{}")"#).await?;
    refusal(server, "nobody has arrived on nauvis yet").await?;
    server
        .lua("__lignumis__ storage.nauvis_visited = true rcon.print(1)")
        .await?;
    refusal(server, "no rocket of yours here is ready").await?;
    // A silo with no hold is no chest: what it won't take isn't for want of slots.
    lua(server, r#"storage.events = {} rcon.print("{}")"#).await?;
    let r = server
        .game("travel")
        .tool(
            "insert",
            json!({"item": "iron-plate", "count": 5, "x": 20, "y": 0}),
        )
        .await?;
    check!(T, r.ok, "insert at an unready silo starts: {}", r.error);
    let said = arrives(server, "a").await?;
    check!(
        T,
        said.contains("won't accept iron-plate") && !said.contains("slots used"),
        "the silo's refusal: {said}"
    );
    ready_silo(server, 20).await?;
    ready_silo(server, 36).await?;
    ready_silo(server, 52).await?;

    // The guard: our launcher passes them over.
    let guard = say(server, r#"(function() local silo, states = mod("ship").silo(a) return tostring(silo) .. " " .. table.concat(states, "; ") end)()"#).await?;
    check!(
        T,
        guard.starts_with("nil ") && guard.matches("doesn't fly to ships").count() == 3,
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
    let asked = say(server, r#"go(a, {to = "nauvis"})"#).await?;
    check!(
        T,
        asked.contains("is loaded")
            && asked.contains("5 coal (1 of")
            && asked.contains("force true"),
        "loaded holds are asked about: {asked}"
    );
    lua(server, r#"for _, h in ipairs(holds()) do h.get_inventory(defines.inventory.chest).clear() end rcon.print("{}")"#).await?;
    let free = say(server, r#"(function() local c = s.create_entity{name = "aie-test-output-chest", position = {-4.5, -6.5}, force = f} c.insert{name = "coal", count = 3}
local had = count(a.entity, "coal") local ok, err = pcall(mod("jobs").start, a, "take", {x = c.position.x, y = c.position.y, item = "coal", count = 3, external = true}) storage.t_had = had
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
        r#"a.entity.remove_item{name = "coal", count = 3} rcon.print("{}")"#,
    )
    .await?;

    // The hold of a rocket the request names is loaded and emptied; nobody named: refused, and told to ask.
    let load = json!({"item": "iron-plate", "count": 5, "x": 20, "y": 0});
    let r = server.game("travel").tool("insert", load.clone()).await?;
    check!(
        T,
        !r.ok && r.error.contains("Ask them"),
        "an unnamed hold is left alone: {} {}",
        r.ok,
        r.error
    );
    lua(server, r#"storage.events = {} mod("marks").annotate(a.id, a.owner, "that rocket (20.5,-1.0)") rcon.print("{}")"#).await?;
    for (tool, held) in [("insert", "5 0"), ("take", "0 0")] {
        lua(server, r#"storage.events = {} rcon.print("{}")"#).await?;
        let r = server.game("travel").tool(tool, load.clone()).await?;
        check!(T, r.ok, "{tool} at the named hold: {}", r.error);
        let said = arrives(server, "a").await?;
        check!(T, said.contains("job_done"), "{tool} ends: {said}");
        let got = say(server, r#"(function() local n = 0 local silo = s.find_entities_filtered{name = "provisional-rocket-silo", position = {20, 0}, radius = 1}[1] for i = 1, silo.get_max_inventory_index() do local inv = silo.get_inventory(i) if inv then n = n + inv.get_item_count("iron-plate") end end
return s.find_entities_filtered{name = "provisional-rocket-silo-ready", position = {20, 0}, radius = 1}[1].get_item_count("iron-plate") .. " " .. n end)()"#).await?;
        check_eq!(
            T,
            got.as_str(),
            held,
            "{tool}: the hold, never the silo under it"
        );
    }
    // Named when the call came in: a later message without points leaves the rest of its steps to go on.
    lua(server, r#"storage.events = {} mod("marks").annotate(a.id, a.owner, "that rocket (20.5,-1.0)") rcon.print("{}")"#).await?;
    let insert = json!({"action": "insert", "item": "iron-plate", "count": 2, "x": 20, "y": 0});
    let r = server.game("travel").tool("steps", json!({"steps": [insert.clone(), {"action": "walk_to", "x": 0, "y": 30}, insert.clone(), insert]})).await?;
    check!(T, r.ok, "steps into the named hold: {}", r.error);
    let held = r#"s.find_entities_filtered{name = "provisional-rocket-silo-ready", position = {20, 0}, radius = 1}[1].get_item_count("iron-plate")"#;
    server
        .until("the first insert", 60.0, async || {
            Ok((say(server, held).await? != "0").then_some(()))
        })
        .await?;
    lua(
        server,
        r#"mod("marks").annotate(a.id, a.owner, "hurry") rcon.print("{}")"#,
    )
    .await?;
    check_eq!(
        T,
        say(server, held).await?.as_str(),
        "2",
        "only the first is in when the next message comes"
    );
    let said = arrives(server, "a").await?;
    check!(T, said.contains("job_done"), "the rest still go in: {said}");
    check_eq!(
        T,
        say(server, held).await?.as_str(),
        "6",
        "all three inserts"
    );
    let r = server.game("travel").tool("insert", load.clone()).await?;
    check!(T, !r.ok, "a new call after that message is not named");
    lua(server, r#"s.find_entities_filtered{name = "provisional-rocket-silo-ready", position = {20, 0}, radius = 1}[1].clear_items_inside() a.entity.insert{name = "iron-plate", count = 6} rcon.print("{}")"#).await?;
    // `insert all` into a named hold gets the same rule as any insert; what went in is handed back for the trips below.
    lua(server, r#"storage.events = {} mod("marks").annotate(a.id, a.owner, "that rocket (20.5,-1.0)") rcon.print("{}")"#).await?;
    let r = server
        .game("travel")
        .tool("insert", json!({"all": true, "x": 20, "y": 0}))
        .await?;
    check!(T, r.ok, "insert all at the named hold: {}", r.error);
    let said = arrives(server, "a").await?;
    check!(T, said.contains("job_done"), "insert all ends: {said}");
    let held = say(server, r#"(function() local h = holds() local inv for _, c in ipairs(h) do if c.position.x > 19 and c.position.x < 22 then inv = c.get_inventory(defines.inventory.chest) end end
local n = inv.get_item_count() for i = 1, #inv do if inv[i].valid_for_read then a.entity.get_main_inventory().insert(inv[i]) end end inv.clear() return tostring(n > 0) end)()"#).await?;
    check_eq!(T, held.as_str(), "true", "what was carried is in the hold");
    lua(
        server,
        r#"mod("marks").annotate(a.id, a.owner, "hurry") rcon.print("{}")"#,
    )
    .await?;

    // A pinged hold is no chest: what doesn't fit goes to a chest of its own though the hold is nearer, and with none it isn't going.
    let hold = r#"s.find_entities_filtered{name = "provisional-rocket-silo-ready", position = {20, 0}, radius = 1}[1]"#;
    let held = format!(
        r#"(function() local h = {hold} return h.get_item_count("iron-gear-wheel") .. " " .. h.get_item_count() end)()"#
    );
    lua(server, &format!(r#"storage.events = {{}} game.speed = 1 {hold}.insert{{name = "iron-gear-wheel", count = 100}} local c = s.create_entity{{name = "steel-chest", position = {{-8.5, 4.5}}, force = f}} mod("memory").designate(a, c, "build") mod("marks").annotate(a.id, a.owner, "that rocket (20.5,-1.0)") rcon.print("{{}}")"#)).await?;
    check_eq!(
        T,
        say(server, r#"go(a, {to = "nauvis"})"#).await?.as_str(),
        "",
        "the trip on the named rocket starts"
    );
    let chest = r#"s.find_entities_filtered{name = "steel-chest", position = {-8.5, 4.5}, radius = 0.5}[1]"#;
    server
        .until("what doesn't fit to be left", 60.0, async || {
            check_eq!(
                T,
                say(server, &held).await?.as_str(),
                "100 100",
                "the hold is as it was before boarding"
            );
            Ok((say(
                server,
                &format!(r#"{chest}.get_item_count("coal") .. " " .. count(a.entity, "coal")"#),
            )
            .await?
                == "2000 0")
                .then_some(()))
        })
        .await?;
    check_eq!(
        T,
        say(server, &held).await?.as_str(),
        "100 100",
        "the overflow is in the chest, not the hold"
    );
    lua(server, &format!(r#"mod("jobs").cancel(a) {chest}.destroy() a.entity.insert{{name = "coal", count = 2000}} rcon.print("{{}}")"#)).await?;
    let none = say(server, &format!(r#"(function() local before = pack(a) local said = go(a, {{to = "nauvis"}}) return said .. " | pack " .. tostring(pack(a) == before) .. " hold " .. {held} end)()"#)).await?;
    check!(
        T,
        none.contains("nowhere to leave the rest") && none.ends_with("| pack true hold 100 100"),
        "no chest but the hold: not going, nothing moved: {none}"
    );
    lua(server, &format!(r#"{hold}.clear_items_inside() mod("marks").annotate(a.id, a.owner, "thanks") rcon.print("{{}}")"#)).await?;
    // (Had it got back to the rocket before the cancel, its unused copy goes by itself.)
    server
        .until("no copy of a silo left", 60.0, async || {
            Ok((say(server, "#copies()").await? == "0").then_some(()))
        })
        .await?;
    lua(server, r#"game.speed = 10 rcon.print("{}")"#).await?;

    // A worm near where it would land: risky is refused unless forced (then the pack check is next), deadly always.
    for (reach, level, forced) in [
        (1.25, "risky", "nowhere to leave the rest"),
        (0.5, "deadly", "deadly"),
    ] {
        lua(server, &format!(r#"local n = game.surfaces.nauvis n.peaceful_mode = false local at = f.get_spawn_position(n) local w = n.create_entity{{name = "medium-worm-turret", position = {{at.x + 200, at.y}}, force = "enemy"}} local d = {reach} * mod("enemies").reach(w, 8) w.destroy() n.create_entity{{name = "medium-worm-turret", position = {{at.x + d, at.y}}, force = "enemy"}}.disabled_by_script = true rcon.print("{{}}")"#)).await?;
        refusal(server, level).await?;
        let got = say(server, r#"go(a, {to = "nauvis", force = true})"#).await?;
        check!(
            T,
            got.contains(forced),
            "a {level} landing with force: {got}"
        );
        lua(server, r#"for _, w in pairs(game.surfaces.nauvis.find_entities_filtered{type = "turret", force = "enemy"}) do w.destroy() end game.surfaces.nauvis.peaceful_mode = true rcon.print("{}")"#).await?;
    }

    refusal(server, "nowhere to leave the rest").await?;
    lua(server, r##"local c = s.create_entity{name = "steel-chest", position = {-8.5, 0.5}, force = f} mod("memory").designate(a, c, "storage") local c2 = s.create_entity{name = "steel-chest", position = {-8.5, 2.5}, force = f} mod("memory").designate(b, c2, "storage") rcon.print("{}")"##).await?;

    // The trips, all three at once. (At the game's own speed: the flight is read while it lasts.)
    let started = game_tick(server).await?;
    lua(
        server,
        r#"game.speed = 1 storage.events = {} storage.t_start = game.tick rcon.print("{}")"#,
    )
    .await?;
    // (`b` is sent to the rocket at 52, which its owner loaded: 30 of 40 slots, so only its turrets and plates fit beside them.)
    lua(server, r#"s.find_entities_filtered{name = "provisional-rocket-silo-ready", position = {52, 0}, radius = 1}[1].insert{name = "iron-gear-wheel", count = 3000} mod("marks").annotate(b.id, b.owner, "ride it (52.0,-0.5)") rcon.print("{}")"#).await?;
    let why = say(server, r#"go(b, {to = "nauvis"}) .. go(a, {to = "nauvis"}) .. go(storage.engineers[881], {to = "nauvis"})"#).await?;
    check_eq!(T, why.as_str(), "", "the trips start");
    let told = say(
        server,
        r#"table.concat(a.job.warnings, "; ") .. " | " .. table.concat(b.job.warnings, "; ")"#,
    )
    .await?;
    check!(
        T,
        told.contains("2000 coal")
            && told.contains("1950 stone")
            && told.contains("3000 iron-gear-wheel"),
        "what stays and what comes is said first: {told}"
    );
    server
        .until("all three launched", 120.0, async || {
            Ok((say(server, r#"tostring(a.ride ~= nil and b.ride ~= nil and storage.engineers[881].ride ~= nil)"#).await? == "true").then_some(()))
        })
        .await?;
    println!(
        "  launched after {} ticks",
        game_tick(server).await? - started
    );
    let up = say(server, r#"(function() local c = storage.engineers[881] return table.concat({tostring(a.entity.cargo_pod ~= nil and b.entity.cargo_pod ~= nil and c.entity.cargo_pod ~= nil), #holds(), s.count_entities_filtered{name = "provisional-rocket-silo"}, #copies(), a.entity.surface.name}, " ") end)()"#).await?;
    check_eq!(
        T,
        up.as_str(),
        "true 0 0 3 lignumis",
        "each in a pod of its own rocket, the real silos and holds used up"
    );
    let lignumis = server
        .lua("__lignumis__ rcon.print(table_size(storage.transitions or {}))")
        .await?;
    check_eq!(
        T,
        lignumis.trim(),
        "0",
        "Lignumis takes our launch for nobody's (no player is moved)"
    );
    let before = say(server, r#"pack(a) .. " | " .. pack(b)"#).await?;
    check!(
        T,
        before.contains("iron-gear-wheel=3000")
            && !before.contains("stone=")
            && !before.contains("coal=")
            && before.contains("grid:solar-panel-equipment"),
        "cargo, pack and grid in the pod: {before}"
    );
    let counts = say(server, r#"(function() local coal, stone = 0, 0 for _, c in ipairs(s.find_entities_filtered{name = "steel-chest"}) do coal, stone = coal + c.get_item_count("coal"), stone + c.get_item_count("stone") end
return table.concat({coal, stone, count(a.entity, "gun-turret"), count(a.entity, "wood-darts-magazine"), count(a.entity, "iron-plate") + 4 * (count(a.entity, "firearm-magazine") - 10), count(b.entity, "gun-turret"), count(b.entity, "copper-plate"), count(b.entity, "iron-gear-wheel")}, " ") end)()"#).await?;
    check_eq!(
        T,
        counts.as_str(),
        "2000 1950 5 100 100 5 30 3000",
        "turrets, ammo and made things fly, coal and stone stay in the chests, the cargo whole"
    );
    let early = say(server, "flight()").await?;
    println!("  in flight: {early}");
    // Stop for one, death for another: the pod flies on.
    lua(
        server,
        r#"mod("jobs").cancel(b) storage.engineers[881].entity.die() rcon.print("{}")"#,
    )
    .await?;
    let later_at = game_tick(server).await? + 1000;
    server
        .until("higher up", 60.0, async || {
            Ok((game_tick(server).await? >= later_at).then_some(()))
        })
        .await?;
    let later = say(server, "flight()").await?;
    println!("  later: {later}");
    check!(
        T,
        later.contains("rocket_flying")
            && later != early
            && later.contains("0 in pod")
            && later.contains("880 in pod"),
        "the rockets fly with them: {early} -> {later}"
    );
    Ok(before)
}

/// The world loaded in mid-flight: the two arrive with all they had, and the three silos burn and die.
async fn landed(server: &Server, before: &str) -> R<()> {
    server.lua("rcon.print(1)").await?;
    let loaded = say(server, r#"tostring(a.ride ~= nil and b.ride ~= nil and a.entity.cargo_pod ~= nil) .. " " .. #copies()"#).await?;
    check_eq!(
        T,
        loaded.as_str(),
        "true 3",
        "the flight came through the load"
    );
    let done = arrives(server, "a").await?;
    check!(
        T,
        done.contains("job_done") && done.contains("by_script"),
        "the first arrives: {done}"
    );
    server
        .until("the second one's flight to end", 60.0, async || {
            Ok((say(server, "tostring(b.ride == nil)").await? == "true").then_some(()))
        })
        .await?;
    let took = say(server, "game.tick - storage.t_start").await?;
    let there = say(server, r#"(function() return table.concat({a.entity.surface.name, b.entity.surface.name, a.auto_at, b.auto_at, tostring(a.travel == nil and b.travel == nil and a.ride == nil and b.ride == nil), tostring(a.entity.cargo_pod == nil and b.entity.cargo_pod == nil), tostring(storage.engineers[881].ride == nil)}, " ") end)()"#).await?;
    check_eq!(
        T,
        there.as_str(),
        "nauvis nauvis nauvis nauvis true true true",
        "both stand on nauvis ({took} ticks after the order)"
    );
    let after = say(server, r#"pack(a) .. " | " .. pack(b)"#).await?;
    check_eq!(
        T,
        after.as_str(),
        before,
        "with the pack, armor, grid and guns whole"
    );
    let mut burnt = 0;
    server
        .until("the silos burn and die", 120.0, async || {
            let v = say(
                server,
                r#"#copies() .. " " .. s.count_entities_filtered{name = "crash-site-fire-flame"}"#,
            )
            .await?;
            let (silos, fires) = v.split_once(' ').ok_or("no counts")?;
            burnt = burnt.max(fires.parse().unwrap_or(0));
            Ok((silos == "0").then_some(()))
        })
        .await?;
    check!(T, burnt > 0, "the silos burnt before they died");
    let left = say(server, r#"(function() return table.concat({#holds(), s.count_entities_filtered{name = "provisional-rocket-silo"}, s.count_entities_filtered{type = {"rocket-silo", "rocket-silo-rocket", "cargo-pod", "entity-ghost"}}, table_size(storage.lignumis_silos)}, " ") end)()"#).await?;
    check_eq!(T, left.as_str(), "0 0 0 0", "nothing of them left");

    // Lignumis, with our used silos still in its list, readies the next one as ever. (A player's launch of it needs a player.)
    lua(server, r#"game.speed = 10 s.create_entity{name = "provisional-rocket-silo", position = {20, 0}, force = f, raise_built = true} rcon.print("{}")"#).await?;
    ready_silo(server, 20).await?;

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
    peat(server).await?;
    println!(
        "  travel/lignumis: guard, hold left alone, refusals, three one-way flights (stop, death, save and load), arrival, the silos' end"
    );
    Ok(())
}

/// Refuelling where the world's fuel is peat: from its own drill's chest (the peat and nothing else), dug when every burner is dead,
/// and said once when none is left.
async fn peat(server: &Server) -> R<()> {
    let got = lua(server, r##"local rec = mod("engineer").create(90, s, f, {x = -30, y = 20}, {1, 1, 1}, "Peat", 882) rec.kit_given = true local e = rec.entity e.clear_items_inside()
local fuel = mod("goals").fuel_item(s, f) local res
for n, p in pairs(prototypes.get_entity_filtered{{filter = "type", type = "resource"}}) do for _, x in ipairs(p.mineable_properties.products or {}) do if x.name == fuel then res = n end end end
local function patch() for i = -3, 2 do for j = -3, 2 do s.create_entity{name = res, position = {-36 + i + 0.5, 26 + j + 0.5}, amount = 500} end end end
local function own(m) mod("core.built").add(rec, m) rec.built = rec.built or {} rec.built[m.unit_number] = m return m end
for _, r in ipairs(s.find_entities_filtered{name = res}) do r.destroy() end
patch()
local d = own(s.create_entity{name = "burner-mining-drill", position = {-36, 26}, direction = defines.direction.south, force = f})
local c = own(s.create_entity{name = "wooden-chest", position = d.drop_position, force = f}) c.insert{name = fuel, count = 30} c.insert{name = "wood", count = 10}
own(s.create_entity{name = "stone-furnace", position = {-24, 20}, force = f})
local function upkeep() storage.sources_seen = nil rec.own_view = nil local ap = mod("autopilot_upkeep") return ap.maintenance(rec, mod("autopilot_survey").survey(rec), false) end
local out = {fuel = fuel}
local a = upkeep() local st = a and a.args.steps and a.args.steps[1] out.chest = st and (st.action .. " " .. tostring(st.item) .. " " .. tostring(st.x == c.position.x and st.y == c.position.y)) or (a and a.kind or "nothing")
if st then mod("base_supply").take_out(rec, c, fuel, st.count, nil, "work") end
out.wood = c.get_item_count("wood")
e.clear_items_inside() c.clear_items_inside()
a = upkeep() out.dead = a and a.kind or "nothing"
for _, r in ipairs(s.find_entities_filtered{name = res}) do r.destroy() end
local state = mod("autopilot").H.state(rec) local n = 0 state.no_fuel_said = nil
for _ = 1, 2 do state.news = nil upkeep() if state.news and state.news:find("No " .. fuel .. " is left", 1, true) then n = n + 1 end end
out.said = n rcon.print(helpers.table_to_json(out))"##).await?;
    println!("  travel/lignumis: refuelling {got}");
    let fuel = got["fuel"].as_str().unwrap_or_default();
    check!(
        T,
        fuel != "coal" && !fuel.is_empty(),
        "the world's fuel: {got}"
    );
    check_eq!(
        T,
        got["chest"].as_str().unwrap_or_default(),
        format!("take {fuel} true").as_str(),
        "taken from its own drill's chest"
    );
    check_eq!(
        T,
        got["wood"].as_i64().unwrap_or(-1),
        10,
        "nothing else comes along"
    );
    check_eq!(
        T,
        got["dead"].as_str().unwrap_or_default(),
        "mine",
        "everything dead: it digs"
    );
    check_eq!(
        T,
        got["said"].as_i64().unwrap_or(-1),
        1,
        "none left is said once"
    );
    Ok(())
}

async fn game_tick(server: &Server) -> R<i64> {
    Ok(say(server, "game.tick").await?.parse().unwrap_or(0))
}

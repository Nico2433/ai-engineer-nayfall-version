//! Who sees to an attack and with how many turrets (combat/guards). Attacks are the game's own events; what an engineer would set out to
//! do is asked of autopilot's look and counted, and no fight is played. The last rows hand the deciding part made-up facts. `CASE=guard`.
use super::*;

/// When a turret is to go up at all: the faults the engine's evaluation found.
mod when;

/// What each step uses. Its engineers are numbered from 900, carry turrets and magazines, and autopilot's own look is held off them.
const H: &str = r#"
local s, f = game.surfaces[1], game.forces.player
local function eng(id, x, y, turrets)
  f.technologies['gun-turret'].researched = true
  local rec = mod("crew.engineer").create(78, s, f, {x = x, y = y}, {1, 1, 1}, "Guard " .. id, id)
  storage.keep_busy = storage.keep_busy or {}
  storage.keep_busy[id] = true
  local e = rec.entity
  if turrets ~= 0 then e.insert{name = "gun-turret", count = turrets or 40} end
  e.insert{name = "firearm-magazine", count = 400}
  e.insert{name = "repair-pack", count = 5}
  -- (So that it can make a turret when it holds none.)
  e.insert{name = "iron-plate", count = 400}
  e.insert{name = "copper-plate", count = 200}
  rec.defense = {kit_on = false}
  local a = mod("auto.autopilot_core").state(rec)
  a.home, a.opened, a.pause_until = {x = 0, y = 0}, true, game.tick + 1000000
  return rec
end
local function put(name, x, y) return s.create_entity{name = name, position = {x, y}, force = f, raise_built = false} end
local function biter(x, y, kind)
  local b = s.create_entity{name = kind or "small-biter", position = {x, y}, force = "enemy"}
  b.disabled_by_script = true
  return b
end
-- `n` biters in one group round (x, y), `here` of them by (near_x, near_y).
local function group(n, here, x, y, near_x, near_y, kind)
  local g = s.create_unit_group{position = {x, y}, force = "enemy"}
  local first
  for i = 1, n do
    local at = i <= here and {near_x + (i % 6), near_y + math.floor(i / 6)} or {x + (i % 8), y + math.floor(i / 8)}
    local b = biter(at[1], at[2], kind)
    g.add_member(b)
    first = first or b
  end
  return first
end
local function plates(n) f.get_item_production_statistics(s).on_flow("iron-plate", n) end
-- `rec` with nothing to do: free to be sent.
local function quiet(rec)
  -- (No hunt: the turrets wait while one goes, and that is sally's own.)
  rec.job, storage.sally = nil, nil
  -- (Nor anything crafting: the upkeep's own rounds from the plates it holds would have it busy.)
  local e = rec.entity
  while e.crafting_queue_size > 0 do e.cancel_crafting{index = 1, count = 100000} end
  rec.crafting, rec.crafts = nil, nil
end
-- One look of autopilot's for turrets by engineer `id`: what it set out to place, put there at once. The places it placed at.
local function look(id)
  local rec = storage.engineers[id]
  quiet(rec)
  local D, A = mod("auto.autopilot_defend"), mod("auto.autopilot")
  local job = D.defend(rec, A.survey(rec))
  local at = {}
  local placing = false
  for _, step in ipairs(job and job.args.steps or {}) do
    if step.action == "place" then
      placing = true
      local t = s.create_entity{name = step.item, position = {step.x, step.y}, force = f}
      if t then
        at[#at + 1] = {x = t.position.x, y = t.position.y}
        t.insert{name = "firearm-magazine", count = 10}
        rec.entity.remove_item{name = step.item, count = 1}
        rec.job = {auto = {guard = job.guard}}
        mod("job.jobs").on_placed(rec, t)
        rec.job = nil
      end
    end
  end
  -- (A trip that only gathers or crafts: it comes back with the two turrets.)
  if job and not placing then rec.entity.insert{name = "gun-turret", count = 2} end
  return at
end
local function turrets(x, y, r) return s.count_entities_filtered{position = {x, y}, radius = r or 20, type = "ammo-turret", force = f} end
-- The raiders have left: what was counted stays in the record.
local function gone() for _, u in ipairs(s.find_entities_filtered{type = 'unit'}) do u.destroy() end end
-- A raid of `n` counted at a wall of ours at (20, 0), and gone again.
local function raided(n, kind)
  local w = put('stone-wall', 20.5, 0.5)
  local b = group(n, n, 24, 4, 24, 4, kind)
  w.damage(1, 'enemy', 'physical', b)
  b.commandable.parent_group.destroy()
  gone()
  return w
end
-- `n` turrets of `rec`'s own in a row from (16, 6), with `mags` magazines.
local function own(rec, n, mags)
  rec.built = rec.built or {}
  for i = 0, n - 1 do
    local t = put('gun-turret', 16 + 3 * i, 6)
    if mags > 0 then t.insert{name = 'firearm-magazine', count = mags} end
    rec.built[t.unit_number] = t
  end
  rec.built_index = nil
end
-- What the place was last told of (the code), and how many places' answers are in the log.
local function said() local out for _, p in pairs(storage.guard or {}) do if p.position then out = p.answer or out end end return out or 'nothing' end
local function lines(id, text) local n = 0 for _, x in ipairs(storage.engineers[id].auto.log or {}) do if x.text:find(text, 1, true) then n = n + 1 end end return n end
local function says(out)
  rcon.print(type(out) == "table" and helpers.table_to_json(out) or type(out) == "string" and ('"' .. (out:gsub('"', "'")) .. '"') or tostring(out))
end
"#;

/// Takes the last case's engineers and record away and lays flat ground.
async fn fresh(server: &Server) -> R<()> {
    modl(
        server,
        "for id, r in pairs(storage.engineers) do if id >= 900 then if r.entity and r.entity.valid then r.entity.destroy() end \
           storage.engineers[id] = nil if storage.keep_busy then storage.keep_busy[id] = nil end end end \
         storage.engineer_order, storage.guard, storage.guard_gathered, storage.sally, storage.attack_counts = nil, nil, nil, nil, nil \
         game.forces.player.get_item_production_statistics(game.surfaces[1]).clear() \
         for _, t in ipairs(game.surfaces[1].find_entities_filtered{type = 'ammo-turret'}) do t.destroy() end rcon.print(1)",
    )
    .await?;
    modl(server, &flat(128, true)).await?;
    Ok(())
}

async fn ask(server: &Server, code: &str) -> R<Value> {
    modj(server, &format!("{H} {code}")).await
}

/// Looks `n` times, a few ticks apart: the places each look placed turrets at.
async fn looks(server: &Server, id: u32, n: u32) -> R<Vec<Value>> {
    let mut all = Vec::new();
    for _ in 0..n {
        wait_ticks(server, 3).await?;
        let at = ask(server, &format!("says((look({id})))")).await?;
        all.extend(at.as_array().into_iter().flatten().cloned());
    }
    Ok(all)
}

/// A row's verdict: kept, so that one run says all that is wrong.
fn row(wrong: &mut Vec<String>, name: &str, right: bool, got: impl std::fmt::Display) {
    println!(
        "guard  {} {name}: {got}",
        if right { "ok" } else { "WRONG" }
    );
    if !right {
        wrong.push(format!("{name}: {got}"));
    }
}

pub(super) async fn guard_cases(server: &Server) -> R<()> {
    let case = "defense/guard";
    let mut wrong = Vec::new();
    // (Twice: a new save drops the first console command, with the warning about achievements.)
    for _ in 0..2 {
        modl(
            server,
            "game.speed=1 game.map_settings.enemy_expansion.enabled=false rcon.print(1)",
        )
        .await?;
    }

    fresh(server).await?;
    ask(
        server,
        "eng(900, -20, 0) plates(20000) local w = put('stone-furnace', 21, 1) local b = group(40, 40, 24, 4, 24, 4) \
         w.damage(1, 'enemy', 'physical', b) w.die('enemy', b) gone() says(1)",
    )
    .await?;
    looks(server, 900, 6).await?;
    let got = ask(server, "says(turrets(20, 0))").await?;
    row(
        &mut wrong,
        "sized to the raid: 40 small biters get five turrets",
        got == json!(5),
        &got,
    );

    // No raid yet: the cloud a chunk from five spawners, three chunks from five more, all within 200 tiles of the side threatened.
    fresh(server).await?;
    ask(
        server,
        "s.request_to_generate_chunks({0, 0}, 8) s.force_generate_chunk_requests() s.clear_pollution() \
         local rec = eng(900, -20, 0) plates(20000) home_furnace = put('stone-furnace', 11, 1) rec.built = {[home_furnace.unit_number] = home_furnace} rec.built_index = nil \
         for i = 0, 4 do for _, x in ipairs({132, -156}) do s.create_entity{name = 'biter-spawner', position = {x + 6 * (i % 3), 8 + 8 * math.floor(i / 3)}, force = 'enemy'}.disabled_by_script = true end end \
         f.chart(s, {{-224, -96}, {224, 96}}) s.set_pollution({112, 16}, 60) s.set_pollution({-48, 16}, 60) says(1)",
    )
    .await?;
    looks(server, 900, 8).await?;
    let got = ask(
        server,
        "local out = {stand = turrets(20, 0)} for _, p in pairs(storage.guard or {}) do if p.position then out.wave, out.asks = p.wave, p.asks end end says(out)",
    )
    .await?;
    row(
        &mut wrong,
        "sized to the nests the cloud reaches: 62 biters, eight turrets",
        got["stand"] == json!(8) && got["wave"] == json!(62),
        &got,
    );
    modl(server, "local s=game.surfaces[1] for _,x in pairs(s.find_entities_filtered{force='enemy'}) do x.destroy() end s.clear_pollution() rcon.print(1)").await?;

    fresh(server).await?;
    ask(
        server,
        "eng(900, -20, 0) plates(20000) local w = put('stone-wall', 20.5, 0.5) local b = group(40, 12, 100, 100, 26, 6) \
         w.damage(1, 'enemy', 'physical', b) says(1)",
    )
    .await?;
    let got = ask(
        server,
        "local n for _, p in pairs(storage.guard or {}) do n = p.raid and p.raid.n or n end says(n or 'no record')",
    )
    .await?;
    row(
        &mut wrong,
        "counts the group, not what is near",
        got == json!(40),
        &got,
    );

    fresh(server).await?;
    let got = ask(
        server,
        "eng(900, -20, 0) eng(901, -20, 8) local t = put('gun-turret', 20, 0) t.die('enemy', biter(24, 0)) \
         local a = look(900) local b = look(901) says({#a, #b})",
    )
    .await?;
    row(
        &mut wrong,
        "one goes: the other isn't sent too",
        got[0].as_i64() > Some(0) && got[1] == json!(0),
        &got,
    );

    fresh(server).await?;
    ask(
        server,
        "eng(900, 0, 20) local a, b = put('gun-turret', -40, 0), put('gun-turret', -38, 0) local x = biter(-44, 0) a.die('enemy', x) b.die('enemy', x) says(1)",
    )
    .await?;
    wait_ticks(server, 60).await?;
    ask(
        server,
        "local w = put('stone-wall', 60.5, 0.5) w.die('enemy', biter(64, 0)) says(1)",
    )
    .await?;
    let first = looks(server, 900, 1).await?;
    row(
        &mut wrong,
        "what a place lost comes before a newer loss elsewhere",
        first.len() == 2 && each(first.iter(), |p| p["x"].as_f64() < Some(-20.0)),
        json!(first),
    );

    fresh(server).await?;
    ask(
        server,
        "eng(900, -20, 0) local w = put('stone-wall', 20.5, 0.5) put('stone-wall', 22.5, 0.5) local b = group(30, 30, 24, 4, 24, 4) \
         w.damage(1, 'enemy', 'physical', b) b.commandable.parent_group.destroy() for _, u in ipairs(s.find_entities_filtered{type = 'unit'}) do u.destroy() end says(1)",
    )
    .await?;
    looks(server, 900, 3).await?;
    // (An hour on, by the record's own ticks.)
    let got = ask(
        server,
        "local hour = 60 * 3600 for _, p in pairs(storage.guard or {}) do if p.position then for _, k in ipairs({'seen', 'lost_at', 'looked', 'claimed'}) do if p[k] then p[k] = p[k] - hour end end \
         if p.raid then p.raid.tick = p.raid.tick - hour end end end look(900) \
         local n, raid = 0 for _, p in pairs(storage.guard or {}) do if p.position then n = n + 1 raid = p.raid and p.raid.n end end says({places = n, raid = raid or 0})",
    )
    .await?;
    row(
        &mut wrong,
        "a guarded place and its raid are kept",
        got == json!({"places": 1, "raid": 30}),
        &got,
    );

    fresh(server).await?;
    ask(
        server,
        "eng(900, -40, 0) local w = put('stone-furnace', 21, 1) w.die('enemy', biter(24, 0)) for _, u in ipairs(s.find_entities_filtered{type = 'unit'}) do u.destroy() end says(1)",
    )
    .await?;
    let got = ask(
        server,
        "local hour = 61 * 3600 for _, p in pairs(storage.guard or {}) do if p.position then p.seen, p.lost_at = p.seen - hour, p.lost_at - hour end end \
         look(900) local n = 0 for _, p in pairs(storage.guard or {}) do if p.position then n = n + 1 end end says(n)",
    )
    .await?;
    row(
        &mut wrong,
        "a place quiet an hour with nothing of ours left is forgotten",
        got == json!(0),
        &got,
    );

    fresh(server).await?;
    ask(
        server,
        "local rec = eng(900, -20, 0) pcall(function() mod('combat.guards').fortified(rec, {x = 20, y = 0}, 12, 4) end) \
         for i = 0, 3 do put('gun-turret', 20 + 10 * (i % 2 == 0 and 1 or -1), i < 2 and 8 or -8).insert{name = 'firearm-magazine', count = 10} end \
         local w = put('stone-furnace', 21, 1) local b = group(40, 40, 24, 4, 24, 4) w.damage(1, 'enemy', 'physical', b) w.die('enemy', b) says(1)",
    )
    .await?;
    let placed = looks(server, 900, 3).await?;
    let told = ask(
        server,
        "local n = 0 for _, p in pairs(storage.guard or {}) do if p.answer == 'fortified' then n = n + 1 end end says(n)",
    )
    .await?;
    row(
        &mut wrong,
        "nothing is built into an ordered ring, and it is said",
        placed.is_empty() && told == json!(1),
        format!("{} placed, said {told}", placed.len()),
    );

    fresh(server).await?;
    fresh(server).await?;
    ask(
        server,
        "eng(900, -20, 0, 2) local w = put('stone-wall', 20.5, 0.5) local b0 = group(70, 70, 24, 4, 24, 4) w.damage(1, 'enemy', 'physical', b0) gone() says(1)").await?;
    looks(server, 900, 1).await?;
    wait_ticks(server, 3).await?;
    fresh(server).await?;
    ask(
        server,
        "eng(900, -20, 0, 2) local w = put('stone-wall', 20.5, 0.5) local b = group(70, 70, 24, 4, 24, 4) w.damage(1, 'enemy', 'physical', b) gone() says(1)",
    )
    .await?;
    let placed = looks(server, 900, 4).await?;
    let got = ask(
        server,
        "local out = {} for _, p in pairs(storage.guard or {}) do if p.position then out = {want = p.want, said = p.answer} end end \
         out.lines = 0 for _, x in ipairs(storage.engineers[900].auto.log or {}) do if x.text:find('turrets stand at', 1, true) then out.lines = out.lines + 1 end end says(out)",
    )
    .await?;
    row(
        &mut wrong,
        "with no plates made, the first pair only, and it is said why once",
        placed.len() == 2 && got["said"] == json!("cant_pay") && got["lines"] == json!(1),
        format!("{} placed, {got}", placed.len()),
    );
    // Plates come for one pair more: the wait for the one after is the same news.
    ask(server, "plates(1000) says(1)").await?;
    let placed = looks(server, 900, 5).await?;
    let got = ask(
        server,
        "local out = {lines = 0} for _, x in ipairs(storage.engineers[900].auto.log or {}) do if x.text:find('turrets stand at', 1, true) then out.lines = out.lines + 1 end end says(out)",
    )
    .await?;
    row(
        &mut wrong,
        "a pair paid later, the wait for plates isn't said again",
        placed.len() == 2 && got["lines"] == json!(1),
        format!("{} placed, {got}", placed.len()),
    );

    fresh(server).await?;
    ask(
        server,
        "eng(900, -20, 0, 2) plates(1000) local w = put('stone-wall', 20.5, 0.5) local b = group(70, 70, 24, 4, 24, 4) w.damage(1, 'enemy', 'physical', b) gone() says(1)",
    )
    .await?;
    let placed = looks(server, 900, 5).await?;
    row(
        &mut wrong,
        "a share of 1000 plates made pays one pair past the first",
        placed.len() == 4,
        format!("{} placed", placed.len()),
    );

    // Damage noted while one engineer is there, which can't mend it: another, come later, is told to repair.
    fresh(server).await?;
    ask(
        server,
        "local first = eng(900, -20, 0) local w = put('stone-wall', 20.5, 0.5) local x = biter(24, 0) w.damage(20, 'enemy', 'physical', x) x.destroy() \
         storage.t_wall = w first.entity.clear_items_inside() says(1)",
    )
    .await?;
    let got = ask(
        server,
        "eng(901, -20, 8) local ok, err = pcall(mod('job.jobs').start, storage.engineers[901], 'repair') local job = storage.engineers[901].job \
         says(job and job.kind or (not ok and serpent.line(err):sub(1, 120)) or 'no job')",
    )
    .await?;
    wait_ticks(server, 600).await?;
    let healed = ask(
        server,
        "says(storage.t_wall.health == storage.t_wall.max_health)",
    )
    .await?;
    row(
        &mut wrong,
        "what was noted for one is mended by another told to",
        healed == json!(true),
        format!("{got}, mended: {healed}"),
    );

    fresh(server).await?;
    ask(
        server,
        "eng(900, -20, 0) for i = 0, 5 do put('gun-turret', 16 + 2 * i, 6).insert{name = 'firearm-magazine', count = 10} end \
         local w = put('stone-furnace', 21, 1) local b = biter(24, 0) w.damage(1, 'enemy', 'physical', b) w.die('enemy', b) says(1)",
    )
    .await?;
    let placed = looks(server, 900, 3).await?;
    row(
        &mut wrong,
        "a player's loaded turrets at a loss: nothing more",
        placed.is_empty(),
        format!("{} placed", placed.len()),
    );

    fresh(server).await?;
    ask(
        server,
        "eng(900, -20, 0) for i = 0, 19 do local x, y = -100 + 45 * (i % 5), -90 + 45 * math.floor(i / 5) \
           put('gun-turret', x, y) put('gun-turret', x + 2, y) local w, b = put('stone-furnace', x + 1, y + 5), biter(x + 4, y + 5) \
           w.die('enemy', b) b.destroy() end says(1)",
    )
    .await?;
    looks(server, 900, 24).await?;
    let looked = "local n, last = 0, 0 for _, p in pairs(storage.guard or {}) do if p.position then n = n + 1 last = math.max(last, p.looked or 0) end end says({n, last})";
    let before = ask(server, looked).await?;
    looks(server, 900, 20).await?;
    let after = ask(server, looked).await?;
    row(
        &mut wrong,
        "with nothing due, no place is searched",
        before[0].as_i64() >= Some(15) && before == after,
        format!("{before} then {after}"),
    );

    // Where no turret is to stand: within 29 tiles of a nest under a mod that takes it (compat's keep_out, stood in for), or within
    // a worm's reach (knowledge/danger: a small worm's 25 and 8, a behemoth's 48 and 8). A place all so gets no turret and says why,
    // once; partly so, its turrets go on the other spots.
    // (The mod's own is put by in a global: test servers stop on a function in storage.)
    const KEPT: &str = "local U = mod('core.util') t_keep = U.keep_out U.keep_out = function() return 29, {'unit-spawner'} end ";
    for (name, stub, enemy, x, barred, inside) in [
        (
            "kept out altogether: no, with the reason",
            KEPT,
            "biter-spawner",
            40,
            29.0,
            true,
        ),
        (
            "partly kept out: the turrets just outside",
            KEPT,
            "biter-spawner",
            56,
            29.0,
            false,
        ),
        (
            "under a worm's reach altogether: no turret, and which worm",
            "",
            "behemoth-worm-turret",
            59,
            56.0,
            true,
        ),
        (
            "partly under a worm's reach: the turrets outside it",
            "",
            "small-worm-turret",
            50,
            33.0,
            false,
        ),
    ] {
        fresh(server).await?;
        ask(
            server,
            &format!(
                "{stub}eng(900, -20, 0) plates(20000) local x = s.create_entity{{name = '{enemy}', position = {{{x}, 1}}, force = 'enemy'}} x.disabled_by_script = true \
                 local w = put('stone-furnace', 21, 1) w.die('enemy', biter(24, 0)) says(1)"
            ),
        )
        .await?;
        let placed = looks(server, 900, 3).await?;
        let said = ask(
            server,
            "if rawget(_G, 't_keep') then mod('core.util').keep_out = t_keep t_keep = nil end local n = 0 \
             for _, x in ipairs(storage.engineers[900].auto.log or {}) do if x.text:find('No turret can stand at', 1, true) then n = n + 1 end end says(n)",
        )
        .await?;
        modl(server, "for _,x in pairs(game.surfaces[1].find_entities_filtered{force='enemy'}) do x.destroy() end rcon.print(1)").await?;
        let outside = each(placed.iter(), |p| {
            let d = (p["x"].as_f64().unwrap_or(0.0) - f64::from(x))
                .hypot(p["y"].as_f64().unwrap_or(0.0) - 1.0);
            d > barred
        });
        let right = if inside {
            placed.is_empty() && said == json!(1)
        } else {
            !placed.is_empty() && outside && said == json!(0)
        };
        row(
            &mut wrong,
            name,
            right,
            format!("{}, said {said}", json!(placed)),
        );
    }

    // The net under it: the turret an enemy took is put back once; taken again by the same one, not a third time while that lives.
    fresh(server).await?;
    ask(
        server,
        "eng(900, -20, 0) plates(20000) storage.t_x = biter(40, 1) put('gun-turret', 21, 1).die('enemy', storage.t_x) says(1)",
    )
    .await?;
    let back = looks(server, 900, 1).await?;
    wait_ticks(server, 3).await?;
    ask(
        server,
        "for _, t in ipairs(s.find_entities_filtered{type = 'ammo-turret', force = f}) do t.die('enemy', storage.t_x) end says(1)",
    )
    .await?;
    let not = looks(server, 900, 4).await?;
    let told = ask(
        server,
        "local n = 0 for _, x in ipairs(storage.engineers[900].auto.log or {}) do if x.text:find('lost again to the same enemy', 1, true) then n = n + 1 end end \
         storage.t_x.destroy() says(n)",
    )
    .await?;
    let gone = looks(server, 900, 2).await?;
    row(
        &mut wrong,
        "lost again to the same enemy: no third while it lives, said once",
        !back.is_empty() && not.is_empty() && told == json!(1) && !gone.is_empty(),
        format!(
            "back {}, then {}, said {told}, once it is gone {}",
            back.len(),
            not.len(),
            gone.len()
        ),
    );

    // Put back means a turret went up, not that someone set out: one enemy taking two that stood while the engineer was still on its
    // way was told as lost again, and no turret went there while it lived.
    fresh(server).await?;
    ask(
        server,
        "eng(900, -20, 0) plates(20000) storage.t_x = biter(40, 1) put('gun-turret', 24, 1) put('gun-turret', 21, 1).die('enemy', storage.t_x) says(1)",
    )
    .await?;
    wait_ticks(server, 3).await?;
    let set_out = ask(
        server,
        "local rec = storage.engineers[900] quiet(rec) local job, why = mod('auto.autopilot_defend').defend(rec, mod('auto.autopilot').survey(rec)) \
         local q = mod('knowledge.guard_places').at(s.index, f.index, {x = 21, y = 1}) \
         says({job and job.guard ~= nil or false, job and job.kind or why or 'none', q and q.answer or '', q and q.by or 0})",
    )
    .await?;
    wait_ticks(server, 3).await?;
    ask(
        server,
        "for _, t in ipairs(s.find_entities_filtered{type = 'ammo-turret', force = f}) do t.die('enemy', storage.t_x) end says(1)",
    )
    .await?;
    let back = looks(server, 900, 2).await?;
    let told = ask(
        server,
        "local n = lines(900, 'lost again to the same enemy') storage.t_x.destroy() says(n)",
    )
    .await?;
    row(
        &mut wrong,
        "one enemy takes two that stood while the engineer is on its way: they go back, nothing is said of put back",
        set_out[0] == json!(true) && !back.is_empty() && told == json!(0),
        format!("set out {set_out}, back {}, said {told}", back.len()),
    );

    // One figure for "this engineer's": what is noted is what somebody sets out for.
    fresh(server).await?;
    let got = ask(
        server,
        "eng(900, 0, 0) for _, x in ipairs({180.5, 220.5}) do put('stone-wall', x, 0.5).die('enemy', biter(x, 10)) end \
         local P = mod('knowledge.guard_places') says({P.at(s.index, f.index, {x = 180.5, y = 0.5}) ~= nil, P.at(s.index, f.index, {x = 220.5, y = 0.5}) ~= nil})",
    )
    .await?;
    row(
        &mut wrong,
        "a loss is noted 180 from home, and not 220 from it, where nobody goes",
        got == json!([true, false]),
        &got,
    );

    // A clear's turrets are the clear's: one of a siege or an assault lost near home was written down, and guards put turrets up
    // beside the nest. Nor is it counted among what stood when one of the guard's own is lost beside it.
    const CLEARS: &str = "eng(900, -20, 0) plates(20000) local rec = storage.engineers[900] rec.job = {kind = 'clear'} \
         local t = mod('job.build_site').place(rec, {name = 'gun-turret', position = {24, 1}, force = f}, {item = 'gun-turret'}) rec.job = nil \
         storage.t_x = biter(40, 1) ";
    const PLACE: &str =
        "local q = mod('knowledge.guard_places').at(s.index, f.index, {x = 21, y = 1}) ";
    for (name, lose, want) in [
        (
            "a clear's turret lost near home: nothing is written down, nobody puts it back",
            "t.die('enemy', storage.t_x) ",
            json!([true, false]),
        ),
        (
            "one of its own lost beside a clear's: as many are to stand as stood of its own",
            "put('gun-turret', 21, 1).die('enemy', storage.t_x) ",
            json!([true, 1]),
        ),
    ] {
        fresh(server).await?;
        let got = ask(
            server,
            &format!(
                "{CLEARS}local had = t ~= nil t.insert{{name = 'firearm-magazine', count = 10}} {lose}{PLACE}says({{had, q and q.stood or false}})"
            ),
        )
        .await?;
        let put = if got[1] == json!(false) {
            looks(server, 900, 2).await?.len()
        } else {
            0
        };
        ask(server, "storage.t_x.destroy() says(1)").await?;
        row(
            &mut wrong,
            name,
            got == want && put == 0,
            format!("{got}, put up {put}"),
        );
    }

    // What the engineer says of turrets (turret_posts): with the furnace they stood by gone, they still guard that place.
    fresh(server).await?;
    let got = ask(
        server,
        "local a, b, c = put('gun-turret', 18, 0), put('gun-turret', 20, 0), put('gun-turret', 90, 0) \
         eng(900, -20, 0) put('stone-furnace', 21, 5).die('enemy', biter(24, 5)) \
         local P = mod('turret_posts') local w = P.words({a, b, c}, storage.engineers[900].entity) \
         mod('knowledge.guard_places').cloud(s.index, f.index, 900, {{x = 200, y = 0, near = true}}, {}) local d, e = put('gun-turret', 198, 0), put('gun-turret', 202, 0) \
         e.insert{name = 'firearm-magazine', count = 10} local one = P.left_bare({d}) d.insert{name = 'firearm-magazine', count = 10} \
         says({w.guarding or '', w.in_the_open or '', P.left_bare({a, b}) or '', P.words({d}, storage.engineers[900].entity).guarding or '', \
           one or '', P.left_bare({d, e}) or ''})",
    )
    .await?;
    let said = |i: usize, part: &str| got[i].as_str().unwrap_or_default().contains(part);
    row(
        &mut wrong,
        "turrets still guard a place whose buildings are gone",
        said(0, "2 at (")
            && said(1, "1 at (90,0)")
            && said(2, "the guarded spot at (")
            && said(3, "1 at (198,0)")
            && got[4] == json!("")
            && said(5, "the guarded spot at (200,0)"),
        &got,
    );

    // Its own gun's magazines are the kit's: the turrets get what is over them. With some over, fewer go up; with none, more are made
    // first, and the gun still has the kit's after the pair is loaded.
    const ARMED: &str = "local rec = eng(900, -20, 0) plates(20000) rec.defense = {} local e = rec.entity \
         e.get_inventory(defines.inventory.character_guns).clear() e.get_inventory(defines.inventory.character_ammo).clear() \
         e.get_main_inventory().remove{name = 'firearm-magazine', count = 1000} e.get_inventory(defines.inventory.character_guns)[1].set_stack{name = 'submachine-gun'} \
         local keep = mod('combat.defense').kit.targets(rec).ammo local w = put('stone-wall', 20.5, 0.5) \
         local b = group(70, 70, 24, 4, 24, 4) w.damage(1, 'enemy', 'physical', b) b.commandable.parent_group.destroy() for _, u in ipairs(s.find_entities_filtered{type = 'unit'}) do u.destroy() end ";
    fresh(server).await?;
    ask(
        server,
        &format!("{ARMED} e.insert{{name = 'firearm-magazine', count = keep + 3}} says(1)"),
    )
    .await?;
    let placed = looks(server, 900, 1).await?;
    row(
        &mut wrong,
        "magazines for one turret over the kit's: one goes up",
        placed.len() == 1,
        format!("{} placed", placed.len()),
    );

    fresh(server).await?;
    ask(
        server,
        &format!("{ARMED} e.insert{{name = 'firearm-magazine', count = keep}} says(1)"),
    )
    .await?;
    modl(server, "game.speed=20 rcon.print(1)").await?;
    let (mut got, mut early, mut went) = (Value::Null, false, false);
    for _ in 0..12 {
        got = ask(
            server,
            "local rec = storage.engineers[900] local e = rec.entity local out = {busy = rec.job ~= nil, mags = {}} \
             for _, t in ipairs(s.find_entities_filtered{type = 'ammo-turret', force = f}) do out.mags[#out.mags + 1] = t.get_inventory(defines.inventory.turret_ammo).get_item_count() end \
             out.kept = (mod('core.util').gun_holds(e, 'firearm-magazine')) >= mod('combat.defense').kit.targets(rec).ammo \
             if not rec.job and #out.mags < 2 then local D, A = mod('auto.autopilot_defend'), mod('auto.autopilot') local job = D.defend(rec, A.survey(rec)) \
             if job then mod('job.jobs').start(rec, job.kind, job.args, {guard = job.guard, what = job.describe}) end end out.busy = out.busy or e.crafting_queue_size > 0 \
             out.went = out.went or rec.job ~= nil and rec.job.auto ~= nil and rec.job.auto.guard ~= nil \
             for _, p in pairs(storage.guard or {}) do if p.position and p.put then out.put = true end end says(out)",
        )
        .await?;
        went |= got["went"] == json!(true);
        early |= got["put"] == json!(true) && got["mags"].as_array().is_none_or(|m| m.is_empty());
        if got["busy"] == json!(false) && got["mags"].as_array().is_some_and(|m| m.len() >= 2) {
            break;
        }
        wait_ticks(server, 300).await?;
    }
    modl(server, "game.speed=1 rcon.print(1)").await?;
    let mags = got["mags"].as_array().cloned().unwrap_or_default();
    row(
        &mut wrong,
        "only the kit's magazines held: more are made, the pair loaded, the kit's kept",
        went && mags.len() >= 2
            && each(mags.iter(), |m| m.as_i64() >= Some(2))
            && got["kept"] == json!(true),
        &got,
    );
    row(
        &mut wrong,
        "a real trip's turrets count as put back once they are up, not while it is still gathering",
        !early && got["put"] == json!(true),
        format!("early {early}, {got}"),
    );

    when::cases(server, &mut wrong).await?;

    // The deciding part alone: made-up facts in, the answer out.
    fresh(server).await?;
    let got = ask(
        server,
        r#"local G = mod("combat.guards")
local base = {now = 100000, at = "{0, 0}", stand = 0, want = 7, asks = 7, wave = 60, held = 0, made = 0, who = 1}
local function d(over)
  local t = {}
  for k, v in pairs(base) do t[k] = v end
  for k, v in pairs(over) do t[k] = v end
  local a = G.decide(t)
  if a.done then return "done" end
  if a.no then return "no " .. a.no end
  if a.wait then return "wait " .. a.wait end
  local u = a.under_way
  return u.hunt and "hunt" or ("by " .. u.by .. " " .. tostring(u.n))
end
says({
  d{stand = 7}, d{}, d{want = 2, stand = 1}, d{stand = 2}, d{stand = 2, made = 2000}, d{stand = 2, held = 2},
  d{stand = 2, made = 1000, spent = 180}, d{stand = 2, made = 1000, spent = 180, lost = 99000},
  d{stand = 2, made = 600, want = 20, asks = 20, stood = false}, d{stand = 4, made = 500, want = 20, asks = 20},
  d{start = 10, rounds = 25, makes = false}, d{start = 10, rounds = 14, makes = true}, d{start = 10, rounds = 0, makes = true}, d{start = 10, rounds = 0, makes = false},
  d{stand = 3, stood = 6}, d{stand = 1, off_till = 100100}, d{ring = 4}, d{claimed = 2}, d{hunt = true}, d{who = false}, d{barred = "barred"}, d{slain = "a worm"},
  G.before({key = "a", stand = 0, stood = 2}, {key = "b", stand = 0, lost_at = 9}),
  G.before({key = "a", stand = 0, lost_at = 9}, {key = "b", stand = 2, want = 9}),
  G.before({key = "a", stand = 4, want = 5}, {key = "b", stand = 2, want = 9}),
  G.before({key = "b", stand = 0, lost_at = 5}, {key = "a", stand = 0, lost_at = 9}),
  G.picked({{id = 1, owner = 5, distance = 3}, {id = 2, owner = 7, distance = 90}}, 7),
  G.picked({{id = 1, owner = 5, distance = 3}, {id = 2, owner = 7, distance = 90}}),
})"#,
    )
    .await;
    let want = json!([
        "done",
        "by 1 2",
        "by 1 1",
        "wait cant_pay",
        "by 1 2",
        "by 1 2",
        "wait cant_pay",
        "by 1 2",
        "wait cant_pay",
        "no too_big",
        "by 1 2",
        "by 1 1",
        "by 1 2",
        "wait no_rounds",
        "by 1 2",
        "wait no_room",
        "no fortified",
        "by 2 nil",
        "hunt",
        "wait nobody_free",
        "no barred",
        "no lost_again",
        true,
        true,
        false,
        true,
        2,
        1
    ]);
    let got = got.unwrap_or_else(|e| json!(e.chars().take(200).collect::<String>()));
    row(
        &mut wrong,
        "the deciding part on made-up facts",
        got == want,
        &got,
    );

    modl(server, "game.speed=5 rcon.print(1)").await?;
    check!(case, wrong.is_empty(), "{}", wrong.join("; "));
    Ok(())
}

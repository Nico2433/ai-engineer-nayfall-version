//! When a turret is to go up at all, and what it costs (combat/guards): each row a fault the engine's evaluation found.
use super::*;

pub(super) async fn cases(server: &Server, wrong: &mut Vec<String>) -> R<()> {
    fresh(server).await?;
    let got = ask(
        server,
        "local rec = eng(900, -20, 0) plates(20000) rec.entity.remove_item{name = 'firearm-magazine', count = 1000} own(rec, 4, 0) raided(30) \
         says({placed = #look(900), said = said()})",
    )
    .await?;
    row(
        wrong,
        "empty turrets stand: magazines are waited for, none more go up",
        got == json!({"placed": 0, "said": "no_rounds"}),
        &got,
    );

    fresh(server).await?;
    let got = ask(
        server,
        "eng(900, -20, 0) plates(20000) local w = put('stone-furnace', 41, 1) local b = group(25, 25, 44, 4, 44, 4) w.damage(1, 'enemy', 'physical', b) \
         local first = #look(900) local again = #look(900) local told = lines(900, \"won't hold them\") \
         for _, u in ipairs(s.find_entities_filtered{type = 'unit'}) do u.destroy() end \
         says({first, again, told, #look(900)})",
    )
    .await?;
    row(
        wrong,
        "25 biters on the furnaces: it waits, says it once, and goes when they are gone",
        got == json!([0, 0, 1, 2]),
        &got,
    );

    // Turrets taken down on somebody's order aren't put back.
    for (name, order) in [
        (
            "marked by an order",
            "mod('tool.tools').run(900, 'deconstruct', {x = 24, y = 6, radius = 9})",
        ),
        (
            "picked up by an order",
            "mod('job.jobs').start(rec, 'pickup', {x = 16, y = 6, external = true})",
        ),
    ] {
        fresh(server).await?;
        let got = ask(
            server,
            &format!(
                "local rec = eng(900, -20, 0) plates(20000) own(rec, 4, 10) raided(30) look(900) {order} rec.job = nil \
                 for _, t in ipairs(s.find_entities_filtered{{type = 'ammo-turret'}}) do t.destroy() end \
                 for _, p in pairs(storage.guard or {{}}) do if p.position then p.due = true end end says(#look(900))"
            ),
        )
        .await?;
        row(
            wrong,
            &format!("turrets {name} stay down"),
            got == json!(0),
            &got,
        );
    }

    fresh(server).await?;
    let got = ask(
        server,
        "eng(900, -20, 0) plates(20000) game.forces.enemy.set_evolution_factor(0.6, s) raided(40, 'big-biter') \
         local placed = #look(900) game.forces.enemy.set_evolution_factor(0, s) says({placed = placed, said = said()})",
    )
    .await?;
    row(
        wrong,
        "big biters and firearm magazines: no, not a pair",
        got == json!({"placed": 0, "said": "resists"}),
        &got,
    );

    fresh(server).await?;
    let got = ask(
        server,
        "local rec = eng(900, -20, 0) plates(20000) local P = mod('auto.pollution') local was = P.threatened \
         P.threatened = function() return true, {level = 'reached'} end \
         mod('knowledge.guard_places').cloud(s.index, f.index, 900, {{x = 59, y = 0, near = true}}, {}) \
         s.create_entity{name = 'behemoth-worm-turret', position = {59, 8}, force = 'enemy'}.disabled_by_script = true \
         local ok, out = pcall(function() local placed = #look(900) \
           return {placed = placed, said = said(), first = mod('auto.autopilot_defend').guard_first(rec, {turrets = {}})} end) \
         P.threatened = was says(ok and out or tostring(out))",
    )
    .await?;
    row(
        wrong,
        "no turret can stand at the first spot: the opening doesn't wait for one",
        got == json!({"placed": 0, "said": "barred", "first": false}),
        &got,
    );

    fresh(server).await?;
    ask(
        server,
        "local rec = eng(900, -20, 0, 0) plates(1000) own(rec, 2, 10) raided(70) says(1)",
    )
    .await?;
    wait_ticks(server, 3).await?;
    let got = ask(
        server,
        "local rec = storage.engineers[900] local G = mod('knowledge.guard_places') local D, A = mod('auto.autopilot_defend'), mod('auto.autopilot') \
         D.defend(rec, A.survey(rec)) local answered = G.spent(1, 1) for _ = 1, 5 do look(900) end says({answered, turrets(20, 0), (G.spent(1, 1))})",
    )
    .await?;
    row(
        wrong,
        "iron plates are spent when the turrets stand, not when asked",
        got == json!([0, 4, 180]),
        &got,
    );

    // A ring of twenty tiles by order: its turrets all count.
    fresh(server).await?;
    let got = ask(
        server,
        "local rec = eng(900, -20, 0) plates(20000) pcall(function() mod('combat.guards').fortified(rec, {x = 20, y = 0}, 30, 12) end) \
         for _, o in ipairs({{20, 0}, {-20, 0}, {0, 20}, {0, -20}, {14, 14}, {-14, 14}, {14, -14}, {-14, -14}, {24, 0}, {-24, 0}, {0, 24}, {0, -24}}) do \
           put('gun-turret', 20 + o[1], o[2]).insert{name = 'firearm-magazine', count = 10} end \
         raided(40) says({placed = #look(900), said = said()})",
    )
    .await?;
    row(
        wrong,
        "a ring's far turrets count: twelve stand, nothing is short",
        got == json!({"placed": 0, "said": "nothing"}),
        &got,
    );

    // A second engineer's reading with no nests of its own takes nothing from the first's.
    fresh(server).await?;
    let got = ask(
        server,
        "eng(900, -20, 0) eng(901, -20, 8) plates(20000) local G = mod('knowledge.guard_places') \
         G.cloud(s.index, f.index, 900, {{x = 20, y = 0, near = true}}, {{position = {x = 100, y = 0}, gap = 0, sends = 35, unit = 'small-biter'}}) \
         G.cloud(s.index, f.index, 901, {}, {}) put('stone-furnace', 21, 1) look(901) \
         local want for _, p in pairs(storage.guard or {}) do if p.position then want = p.want end end says(want)",
    )
    .await?;
    row(
        wrong,
        "the nests one engineer read count for the place, whoever looks",
        got.as_i64() >= Some(7),
        &got,
    );

    // An old save's lists are taken in for an engineer with no body, with no owner (0) or one whose player was removed (999: an
    // index no player has). It runs as the save loads: a raise there and the save doesn't open.
    fresh(server).await?;
    let got = ask(
        server,
        "local G = mod('knowledge.guard_places') local out = {} \
         for i, owner in ipairs({0, 999}) do local at = {x = 40 * i, y = 0} \
           local rec = {owner = owner, died_on = s.name, auto = {attacks = {{position = at, tick = game.tick, want = 4}}}} \
           local ok, err = pcall(G.take_in, rec) local p = G.at(s.index, game.forces.player.index, at) \
           out[i] = {ok and 'ok' or err, p and p.stood or 0, rec.auto.attacks == nil} end \
         says(out)",
    )
    .await?;
    row(
        wrong,
        "an old save's engineer with no body and no owner, or a removed one, is taken in",
        got == json!([["ok", 4, true], ["ok", 4, true]]),
        &got,
    );

    // It is taken in again at each change of the game's mods: the ring of an old order goes in once, not anew each time.
    fresh(server).await?;
    const RING: &str = "local G = mod('knowledge.guard_places') local p = {surface = s.index, force = f.index, position = {x = 20, y = 0}} ";
    let first = ask(
        server,
        &format!(
            "{RING} local rec = eng(900, -20, 0) rec.defense = {{fortify = {{x = 20, y = 0, reach = 20, turrets = 8}}}} \
             G.take_in(rec) says(G.ring_of(p).tick)"
        ),
    )
    .await?;
    wait_ticks(server, 5).await?;
    let again = ask(
        server,
        &format!("{RING} G.take_in(storage.engineers[900]) says(G.ring_of(p).tick)"),
    )
    .await?;
    row(
        wrong,
        "taken in twice, an old ring goes in once",
        first == again,
        format!("ring of tick {first}, then {again}"),
    );

    // What pollutes waits for a side's first pair only, counted as the engine counts: in an ordered ring, the ring's.
    fresh(server).await?;
    let got = ask(
        server,
        "local rec = eng(900, -20, 0) local G, E = mod('knowledge.guard_places'), mod('combat.guards') \
         G.cloud(s.index, f.index, 900, {{x = 20, y = 0, near = true}}, {}) local p = G.at(s.index, f.index, {x = 20, y = 0}) p.want = 6 \
         local function loaded(x) local t = put('gun-turret', x, 0) t.insert{name = 'firearm-magazine', count = 10} return t end \
         local out = {} local a = loaded(20) out[1] = E.covered(rec, p) local b = loaded(23) out[2] = E.covered(rec, p) \
         a.destroy() b.destroy() p.answer = 'too_big' out[3] = E.covered(rec, p) p.answer = nil \
         G.ring(rec, {x = 20, y = 0}, 30, 12) loaded(0) loaded(40) out[4] = E.covered(rec, p) says(out)",
    )
    .await?;
    row(
        wrong,
        "held for 1 of 6, not for 2 of 6, a no, or two inside a ring",
        got == json!([false, true, true, true]),
        &got,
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
        wrong,
        "a loss is noted 180 from home, and not 220 from it, where nobody goes",
        got == json!([true, false]),
        &got,
    );

    // Turrets taken out stay out past half an hour, until something there is attacked again.
    fresh(server).await?;
    ask(
        server,
        "local rec = eng(900, -20, 0) plates(20000) raided(40) own(rec, 4, 10) \
         for _, t in ipairs(s.find_entities_filtered{type = 'ammo-turret'}) do mod('combat.guards').taken(t, true) t.destroy() end says(1)",
    )
    .await?;
    let at_once = looks(server, 900, 2).await?;
    modl(server, "game.speed=1000 rcon.print(1)").await?;
    let waited = wait_ticks(server, 31 * 3600).await;
    modl(server, "game.speed=1 rcon.print(1)").await?;
    waited?;
    // (The plates of the statistics are old by now.)
    ask(server, "plates(20000) says(1)").await?;
    wait_ticks(server, 3).await?;
    let later = looks(server, 900, 3).await?;
    let told = ask(
        server,
        "says({lines(900, 'A turret was taken out'), lines(900, 'on an order'), lines(900, 'by hand')})",
    )
    .await?;
    ask(
        server,
        "local w = s.find_entities_filtered{name = 'stone-wall'}[1] local b = group(40, 40, 24, 4, 24, 4) \
         w.damage(1, 'enemy', 'physical', b) b.commandable.parent_group.destroy() gone() says(1)",
    )
    .await?;
    let attacked = looks(server, 900, 3).await?;
    row(
        wrong,
        "taken out: none back after half an hour, said once; some again after an attack",
        at_once.is_empty() && later.is_empty() && told == json!([1, 1, 0]) && !attacked.is_empty(),
        format!(
            "at once {}, 31 minutes on {}, said {told}, after a bite {}",
            at_once.len(),
            later.len(),
            attacked.len()
        ),
    );

    // The place's middle goes to a loss 19 tiles off: the turrets of the old one count toward the number and read as guards, but the
    // new middle gets its first pair (not the whole number again), and a side the cloud moves to is held till it has one.
    fresh(server).await?;
    ask(
        server,
        "local rec = eng(900, -20, 0) plates(20000) raided(40) rec.built = {} \
         for i = 0, 5 do local t = put('gun-turret', 8 + 3 * i, 6) t.insert{name = 'firearm-magazine', count = 10} rec.built[t.unit_number] = t end \
         put('stone-furnace', 39.5, 0.5).die('enemy', biter(44, 0)) gone() says(1)",
    )
    .await?;
    let more = looks(server, 900, 3).await?;
    let got = ask(
        server,
        "local rec = storage.engineers[900] local G, E = mod('knowledge.guard_places'), mod('combat.guards') \
         local p = G.at(s.index, f.index, {x = 39.5, y = 0.5}) \
         local words = mod('turret_posts').words({s.find_entity('gun-turret', {8, 6})}, rec.entity) \
         local function loaded(x) put('gun-turret', x, 60).insert{name = 'firearm-magazine', count = 10} end \
         G.cloud(s.index, f.index, 900, {{x = 40, y = 60, near = true}}, {}) loaded(28) loaded(30) \
         G.cloud(s.index, f.index, 900, {{x = 58, y = 60, near = true}}, {}) local q = G.at(s.index, f.index, {x = 58, y = 60}) \
         says({p.position.x > 30, p.fire or 0, words.guarding ~= nil, q.position.x > 50, E.covered(rec, q)})",
    )
    .await?;
    row(
        wrong,
        "a middle moved by a loss or by the cloud: a pair there, the turrets left behind counted for the rest",
        more.len() == 2
            && more.iter().all(|t| t["x"].as_f64() > Some(30.0))
            && got == json!([true, 8, true, true, false]),
        format!("{} more went up, {got}", more.len()),
    );

    // A place its turrets were taken from isn't forgotten (the cloud would name it anew), and a reading that names the same spot
    // again leaves what stands there as it was looked at.
    fresh(server).await?;
    ask(
        server,
        "eng(900, -40, 0) put('stone-furnace', 21, 1).die('enemy', biter(24, 0)) gone() \
         local t = put('gun-turret', 20, 0) mod('combat.guards').taken(t, true) t.destroy() says(1)",
    )
    .await?;
    let got = ask(
        server,
        "local hour = 61 * 3600 for _, p in pairs(storage.guard or {}) do if p.position then p.seen, p.lost_at = p.seen - hour, p.lost_at - hour end end \
         look(900) local n = 0 for _, p in pairs(storage.guard or {}) do if p.position then n = n + 1 end end \
         local G = mod('knowledge.guard_places') local spot = {{x = 20, y = 60, near = true}} G.cloud(s.index, f.index, 900, spot, {}) \
         local q = G.at(s.index, f.index, {x = 20, y = 60}) q.stand = 3 G.cloud(s.index, f.index, 900, spot, {}) says({n, q.stand or 'none'})",
    )
    .await?;
    row(
        wrong,
        "a place turrets were taken from is kept, and the same spot read again changes nothing",
        got == json!([1, 3]),
        &got,
    );

    // Two spots of one square, 28 tiles apart: what the north one has counts for the paid pairs, not for the south's first pair, what
    // stood there, or the hold. (No plates made, and no turret held: whatever goes up is unpaid.)
    const MOVED: &str = "local rec = eng(900, -20, 0, 0) put('stone-furnace', 16, 3).die('enemy', biter(20, 3)) \
         local function pair(y) for _, x in ipairs({14, 18}) do put('gun-turret', x, y).insert{name = 'firearm-magazine', count = 10} end end \
         put('stone-wall', 16.5, -3.5) pair(2) put('stone-furnace', 16, 30).die('enemy', biter(20, 30)) gone() ";
    const SQUARE: &str = "local G = mod('knowledge.guard_places') local p = G.at(s.index, f.index, {x = 16, y = 30}) ";
    let y = |t: &Value| t["y"].as_f64().unwrap_or_default();
    fresh(server).await?;
    ask(server, &format!("{MOVED} says(1)")).await?;
    let held = ask(
        server,
        &format!("{SQUARE} says(mod('combat.guards').covered(storage.engineers[900], p))"),
    )
    .await?;
    row(
        wrong,
        "the only loaded pair at an earlier middle: still held",
        held == json!(false),
        &held,
    );
    let south = looks(server, 900, 4).await?;
    row(
        wrong,
        "a loss 28 tiles from a pair, in its square: a pair goes there",
        south.len() == 2 && south.iter().all(|t| y(t) > 20.0),
        format!("{south:?}"),
    );

    fresh(server).await?;
    ask(
        server,
        &format!(
            "{MOVED} pair(30) s.find_entities_filtered{{type = 'ammo-turret', area = {{{{0, 20}}, {{32, 45}}}}}}[1].die('enemy', biter(30, 40)) gone() says(1)"
        ),
    )
    .await?;
    let back = looks(server, 900, 4).await?;
    row(
        wrong,
        "one turret of a pair lost while the other spot holds the number: it goes back",
        back.len() == 1 && back.iter().all(|t| y(t) > 20.0),
        format!("{back:?}"),
    );
    let got = ask(
        server,
        &format!(
            "{SQUARE} local before = #(p.also or {{}}) for _, t in ipairs(s.find_entities_filtered{{type = 'ammo-turret', area = {{{{0, -10}}, {{32, 12}}}}}}) do t.destroy() end \
             p.due, p.looked = true, 0 look(900) says({{before, #(p.also or {{}})}})"
        ),
    )
    .await?;
    row(
        wrong,
        "an earlier middle nothing stands at any more is dropped",
        got == json!([1, 0]),
        &got,
    );

    // Where the cloud's spot is measured from: what is wanted kept, never what defends it. The guard's own turret was the building
    // nearest the nest, so each reading put the spot 10 tiles past the last one put up, all the way to the nest.
    const CLOUD: &str = "local rec = eng(900, 0, 0) rec.built = {} \
         local function mine(name, x, y) local t = put(name, x, y) rec.built[t.unit_number], rec.built_index = t, nil return t end \
         local nest = s.create_entity{name = 'biter-spawner', position = {112, 16}, force = 'enemy'} nest.disabled_by_script = true \
         for i = 0, 2 do s.set_pollution({16 + 32 * i, 16}, 10) end \
         local function spot() rec.pollution = nil mod('auto.pollution').status(rec, {x = 0, y = 0}) \
           local q = mod('knowledge.guard_places').spots(s.index, f.index)[1] return q and math.floor(q.x + 0.5) or -1 end \
         mine('stone-furnace', 16, 16) ";
    const CLEAR: &str = "nest.destroy() s.clear_pollution() ";
    fresh(server).await?;
    let got = ask(
        server,
        &format!(
            "{CLOUD} local a = spot() mine('gun-turret', 26, 16) local b = spot() mine('stone-wall', 30.5, 16.5) mine('gate', 33.5, 16.5) \
             local c = spot() {CLEAR} says({{a, b, c}})"
        ),
    )
    .await?;
    row(
        wrong,
        "the cloud's spot stays put when a turret, a wall or a gate goes up past it",
        got[0] == got[1] && got[0] == got[2] && got[0].as_i64().is_some_and(|x| x > 16),
        &got,
    );

    // A player's own turret line out toward the nest: nothing goes up beyond it, and it doesn't keep that side held.
    fresh(server).await?;
    ask(
        server,
        &format!(
            "{CLOUD} for y = 10, 19, 3 do put('gun-turret', 56, y).insert{{name = 'firearm-magazine', count = 10}} end spot() says(1)"
        ),
    )
    .await?;
    let placed = looks(server, 900, 4).await?;
    let got = ask(
        server,
        "local G = mod('knowledge.guard_places') local q = G.spots(s.index, f.index)[1] \
         local held = q and mod('combat.guards').covered(storage.engineers[900], q.place) \
         for _, n in ipairs(s.find_entities_filtered{type = 'unit-spawner'}) do n.destroy() end s.clear_pollution() says({held})",
    )
    .await?;
    row(
        wrong,
        "a player's turret line out there: the guard goes this side of it, and its side is then safe",
        placed.len() == 2
            && placed.iter().all(|t| t["x"].as_f64() < Some(56.0))
            && got == json!([true]),
        format!("{placed:?} {got}"),
    );

    // A record an older build walked out: nothing but turrets stands round its far middles, so they aren't kept.
    const FAR: &str = "local rec = eng(900, 0, 0, 0) rec.built = {} local G = mod('knowledge.guard_places') \
         local function loaded(x) local t = put('gun-turret', x, 16) t.insert{name = 'firearm-magazine', count = 10} rec.built[t.unit_number] = t end ";
    fresh(server).await?;
    let got = ask(
        server,
        &format!(
            "{FAR} G.cloud(s.index, f.index, 900, {{{{x = 62, y = 16, near = true}}}}, {{}}) loaded(62) loaded(59) \
             local t = put('stone-furnace', 30, 16) rec.built[t.unit_number] = t \
             G.cloud(s.index, f.index, 900, {{{{x = 40, y = 16, near = true}}}}, {{}}) \
             local q = G.at(s.index, f.index, {{x = 40, y = 16}}) says({{q.position.x, #(q.also or {{}})}})"
        ),
    )
    .await?;
    row(
        wrong,
        "the cloud's place moves back from among turrets only: the far middle isn't kept",
        got == json!([40, 0]),
        &got,
    );
    fresh(server).await?;
    let got = ask(
        server,
        &format!(
            "{FAR} local t = put('stone-furnace', 16, 16) rec.built[t.unit_number] = t \
             G.cloud(s.index, f.index, 900, {{{{x = 26, y = 16, near = true}}}}, {{}}) loaded(26) loaded(29) loaded(60) loaded(63) \
             local p = G.at(s.index, f.index, {{x = 26, y = 16}}) p.also = {{{{x = 60, y = 16}}}} p.lost_at, p.named = game.tick, 'loss' p.due, p.looked = true, 0 look(900) \
             says({{#(p.also or {{}}), p.fire, G.holder(s.index, f.index)({{x = 63, y = 16}}) ~= nil}})"
        ),
    )
    .await?;
    row(
        wrong,
        "an older build's far middle with its turrets is dropped: they hold nothing",
        got == json!([0, 2, false]),
        &got,
    );

    // Idle units standing about are no raid: nothing of ours was bitten.
    fresh(server).await?;
    let got = ask(
        server,
        "local rec = eng(900, -20, 0) plates(20000) mod('knowledge.guard_places').cloud(s.index, f.index, 900, {{x = 20, y = 0, near = true}}, {}) \
         for i = 0, 24 do biter(50 + i % 5, math.floor(i / 5)) end \
         local a = mod('combat.guards').next(rec, {by = 'autopilot', threatened = true, \
           kit = {turret = 'gun-turret', proto = prototypes.entity['gun-turret'], ammo = 'firearm-magazine', start = 2}}) \
         says({a.under_way and a.under_way.n or 0, a.wait or ''})",
    )
    .await?;
    row(
        wrong,
        "25 idle units 30 tiles off and nothing bitten: the pair goes up",
        got == json!([2, ""]),
        &got,
    );

    // A side's first pair goes before any paid pair on the surface: paid ones took the plates it waited for.
    const SIDES: &str = "local rec, other = eng(900, 30, -10), eng(901, -30, 40) plates(20000) \
         local G, E = mod('knowledge.guard_places'), mod('combat.guards') \
         local kit = {turret = 'gun-turret', proto = prototypes.entity['gun-turret'], ammo = 'firearm-magazine', start = 2} \
         local function loaded(x, y) put('gun-turret', x, y).insert{name = 'firearm-magazine', count = 10} end \
         G.cloud(s.index, f.index, 900, {{x = 20, y = 0, near = true}, {x = -20, y = 40, near = true}}, {}) \
         local a, b = G.at(s.index, f.index, {x = 20, y = 0}), G.at(s.index, f.index, {x = -20, y = 40}) \
         loaded(-20, 40) loaded(-17, 40) b.raid = {n = 40, kinds = {['small-biter'] = 40}, tick = game.tick} \
         local function asks(who, calm) local x = E.next(who, {by = 'autopilot', threatened = not calm, kit = kit}) local u = x.under_way \
           if u and u.by == who.id and u.n then return u.place == a and 'first' or 'paid' end return x.wait or x.no or (u and 'other') or 'done' end ";
    fresh(server).await?;
    let got = ask(
        server,
        &[
            SIDES,
            "local one, two = asks(rec), asks(other) a.off_till = game.tick + 1000 local three = asks(other) \
             a.off_till, b.by = nil, nil loaded(20, 0) loaded(23, 0) says({one, two, three, asks(other)})",
        ]
        .concat(),
    )
    .await?;
    row(
        wrong,
        "a side has no first pair yet, another is on it: no paid pair goes anywhere till it stands, or can't",
        got == json!(["first", "first_pair", "paid", "paid"]),
        &got,
    );
    let got = ask(
        server,
        "local G = mod('combat.guards') \
         local function d(t) local x = {now = 100000, at = 'x', stand = 0, want = 7, asks = 7, wave = 60, held = 0, made = 2000, who = 1} \
           for k, v in pairs(t) do x[k] = v end local a = G.decide(x) return a.wait or (a.under_way and a.under_way.n) or a.no or 'done' end \
         says({d{stand = 2, first_waits = 'y'}, d{stand = 2, held = 2, first_waits = 'y'}, d{first_waits = 'y'}, \
           d{stand = 3, stood = 6, first_waits = 'y'}, d{stand = 2}})",
    )
    .await?;
    row(
        wrong,
        "while a side waits for its first pair: paid ones wait, held turrets or not; a first pair and what stood go",
        got == json!(["first_pair", "first_pair", 2, 2, 2]),
        &got,
    );

    // Nothing is held for a pair that waits for materials: the hold stopped the income they are made of.
    fresh(server).await?;
    ask(
        server,
        &[
            CLOUD,
            "for _, n in pairs({'gun-turret', 'iron-plate', 'copper-plate', 'iron-gear-wheel'}) do rec.entity.remove_item{name = n, count = 10000} end \
             spot() says(1)",
        ]
        .concat(),
    )
    .await?;
    const AT: &str = "local rec = storage.engineers[900] local G, E = mod('knowledge.guard_places'), mod('combat.guards') \
         local D, A = mod('auto.autopilot_defend'), mod('auto.autopilot') local q = G.spots(s.index, f.index)[1] \
         local function goes() rec.job = nil local job, why = D.defend(rec, A.survey(rec)) return job and job.kind or why or 'nothing' end ";
    let short = ask(
        server,
        &[
            AT,
            "local did = {goes(), goes(), goes()} says({E.covered(rec, q.place), lines(900, 'wait for materials'), did})",
        ]
        .concat(),
    )
    .await?;
    let supplied = ask(
        server,
        &[
            AT,
            "rec.entity.insert{name = 'gun-turret', count = 2} local did = goes() local held = E.covered(rec, q.place) \
             for _, n in ipairs(s.find_entities_filtered{type = 'unit-spawner'}) do n.destroy() end s.clear_pollution() says({held, did})",
        ]
        .concat(),
    )
    .await?;
    row(
        wrong,
        "the pair waits for materials: nothing is held for it, said once; with them to hand it is again",
        short[0] == json!(true) && short[1] == json!(1) && supplied[0] == json!(false),
        format!("{short} then {supplied}"),
    );
    fresh(server).await?;
    let got = ask(
        server,
        "local rec = eng(900, -20, 0) local G, E = mod('knowledge.guard_places'), mod('combat.guards') \
         rec.entity.remove_item{name = 'firearm-magazine', count = 10000} f.recipes['firearm-magazine'].enabled = false \
         G.cloud(s.index, f.index, 900, {{x = 20, y = 0, near = true}}, {}) \
         local a = E.next(rec, {by = 'autopilot', threatened = true, \
           kit = {turret = 'gun-turret', proto = prototypes.entity['gun-turret'], ammo = 'firearm-magazine', start = 2}}) \
         local held = E.covered(rec, G.spots(s.index, f.index)[1].place) f.recipes['firearm-magazine'].enabled = true \
         says({a.wait or '', held})",
    )
    .await?;
    row(
        wrong,
        "no magazines for a pair and none can be made: nothing is held for it",
        got == json!(["no_rounds", true]),
        &got,
    );
    // The same for turrets that stand empty: the hold stayed while no magazine was to be had or made.
    fresh(server).await?;
    let got = ask(
        server,
        "local rec = eng(900, 0, 0, 0) local G, E, U = mod('knowledge.guard_places'), mod('combat.guards'), mod('combat.defense') \
         for _, n in pairs({'firearm-magazine', 'iron-plate', 'copper-plate'}) do rec.entity.remove_item{name = n, count = 10000} end \
         own(rec, 2, 0) G.cloud(s.index, f.index, 900, {{x = 20, y = 0, near = true}}, {}) local p = G.at(s.index, f.index, {x = 20, y = 0}) \
         local before = E.covered(rec, p) mod('jobs').upkeep_turn(rec, U.try_upkeep) mod('jobs').upkeep_turn(rec, U.try_upkeep) \
         local dry, told = E.covered(rec, p), lines(900, \"are empty and I can't make magazines\") \
         rec.entity.insert{name = 'firearm-magazine', count = 50} mod('jobs').upkeep_turn(rec, U.try_upkeep) says({before, dry, told, E.covered(rec, p)})",
    )
    .await?;
    row(
        wrong,
        "empty turrets and no magazines to be had or made: nothing is held for them, said once; with rounds it is again",
        got == json!([false, true, 1, false]),
        &got,
    );
    // A spot nobody reads any more (its engineer's autopilot off, gone to another planet, removed) isn't waited for by one whose own
    // cloud is clear: it was never on their list, and every paid pair waited on it, unsaid.
    fresh(server).await?;
    let got = ask(
        server,
        &[SIDES, "storage.keep_busy[900] = nil local calm = asks(other, true) b.by = nil says({calm, asks(other)})"].concat(),
    )
    .await?;
    row(
        wrong,
        "a cloud's spot another left behind: one with no cloud of its own gets its paid pair, one with it goes there",
        got == json!(["paid", "first"]),
        &got,
    );
    // Empty turrets the upkeep never loads (their engineer on another planet, no safe way to them): ten minutes, then nothing waits.
    fresh(server).await?;
    let got = ask(
        server,
        &[
            SIDES,
            "own(rec, 2, 0) storage.keep_busy[900] = nil local at_first = asks(other) \
             if a.empty_since then a.empty_since = game.tick - 36000 end b.by = nil says({at_first, asks(other), E.covered(rec, a)})",
        ]
        .concat(),
    )
    .await?;
    row(
        wrong,
        "empty turrets nobody has loaded for ten minutes: no other side's pairs wait on them, and nothing is held",
        got == json!(["first_pair", "paid", true]),
        &got,
    );
    Ok(())
}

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
    Ok(())
}

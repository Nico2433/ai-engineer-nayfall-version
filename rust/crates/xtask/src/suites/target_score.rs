//! What the engineer shoots first: the enemy that matters most to what it wears, on foot, in a vehicle and while clearing,
//! not the nearest one. `BENCH=1` also prints what the choice costs with 200 biters near.

use super::util::modl;
use crate::harness::with_session;
use crate::server::{Server, StartOptions};
use crate::suites::ports;
use crate::{R, check};

pub async fn run() -> R<()> {
    with_session("target-score", async |s| {
        s.server(
            StartOptions::port(ports::TRAVEL),
            async |server: &Server| cases(server).await,
        )
        .await
    })
    .await
}

/// Flat ground, the engineer at the middle, in a loaded car when `car`, and still enemies where the case puts them.
const STAGE: &str = "local s = game.surfaces.nauvis local rec = storage.engineers[0] local e = rec.entity \
    if e.vehicle then e.vehicle.set_driver(nil) end \
    for _, x in pairs(s.find_entities_filtered{area = {{-60, -60}, {60, 60}}}) do if x ~= e then x.destroy() end end \
    e.teleport({0, 0}) rec.engage, rec.shooting, rec.aim = nil, nil, nil \
    local function car() local v = s.create_entity{name = 'car', position = {0, 0}, force = e.force} \
    v.insert{name = 'firearm-magazine', count = 50} v.set_driver(e) return v end \
    local function biter(name, x, y) local u = s.create_entity{name = name, position = {x, y}, force = 'enemy'} u.disabled_by_script = true return u end ";

const SHOT: &str = "local function at() local p = e.shooting_state.position return math.floor(p.x + 0.5) .. ',' .. math.floor(p.y + 0.5) end ";

async fn cases(server: &Server) -> R<()> {
    let game = server.game("target-score");
    server.lua("rcon.print(1)").await?;
    server.lua("local s = game.surfaces.nauvis s.peaceful_mode = true s.request_to_generate_chunks({0,0}, 3) s.force_generate_chunk_requests() \
        local t = {} for x = -60, 60 do for y = -60, 60 do t[#t+1] = {name = 'grass-1', position = {x, y}} end end s.set_tiles(t) rcon.print(1)").await?;
    game.test_spawn(Some((0.0, 0.0)), None, None).await?;

    if crate::case::selector("BENCH").is_some() {
        for (label, seat) in [("on foot", ""), ("in a car", "car()")] {
            let out = modl(server, &format!("{STAGE} {seat} if not e.vehicle then e.get_inventory(defines.inventory.character_guns)[1].set_stack('submachine-gun') \
                e.get_inventory(defines.inventory.character_ammo)[1].set_stack({{name = 'firearm-magazine', count = 100}}) end \
                local kinds = {{'small-biter', 'medium-biter', 'big-biter', 'small-spitter', 'medium-spitter'}} \
                for i = 0, 199 do local a = i * 0.31 local r = 5 + (i % 12) biter(kinds[i % 5 + 1], math.cos(a) * r, math.sin(a) * r) end \
                local E, S = mod('engineer'), mod('clear_stages') local job = {{group = {{}}}} \
                local p = helpers.create_profiler() for _ = 1, 100 do E.defend(rec) end p.stop() p.divide(100) \
                local q = helpers.create_profiler() for _ = 1, 100 do S.aim(rec, job, e.position, 18) end q.stop() q.divide(100) \
                local r = helpers.create_profiler() for _ = 1, 100 do job.foe = nil S.aim(rec, job, e.position, 18) end r.stop() r.divide(100) \
                rcon.print({{'', 'defend ', p, ' | aim, same tick ', q, ' | aim, chosen anew ', r}})")).await?;
            println!("BENCH {label}, 200 biters: {out}");
        }
    }

    // What can bite within a round comes first (its reach plus a second of its walk: 12.5 tiles for a small biter, 15.3 for a big one,
    // 15.4 for a medium, 19.5 for a behemoth),
    // then what does the most harm. From a seat too: they bite the car, and what they do to it is what is weighed (`threat.worn`).
    // First neither can yet: the big one, in a car and on the way to a nest. Then only the small one can: that one.
    for (x, y, big_first) in [(15, 17, true), (6, 17, false)] {
        let in_car = modl(
            server,
            &format!(
                "{STAGE}{SHOT} car() biter('small-biter', {x}, 0) biter('big-biter', 0, {y}) \
        mod('engineer').defend(rec) rcon.print(at())"
            ),
        )
        .await?;
        println!("in the car shoots at {in_car}");
        let want = if big_first {
            format!("0,{y}")
        } else {
            format!("{x},0")
        };
        check!(
            "target-score",
            in_car.trim() == want,
            "from the seat, small at {x} and big at {y}: want {want}, got {in_car}"
        );
        let clearing = modl(server, &format!("{STAGE} car() biter('small-biter', {x}, 0) biter('big-biter', 0, {y}) \
            local shot = mod('clear_stages').aim(rec, {{group = {{}}}}, e.position, 18) rcon.print(shot.name)")).await?;
        println!("clearing aims at {clearing}");
        check!(
            "target-score",
            clearing.trim()
                == if big_first {
                    "big-biter"
                } else {
                    "small-biter"
                },
            "clear's aim too, small at {x} and big at {y}: {clearing}"
        );
    }
    // It holds the one it has over one only a little better, and drops it for one much better (none of them near enough to bite).
    let held = modl(server, &format!("{STAGE}{SHOT} car() local a = biter('medium-biter', 18, 0) mod('engineer').defend(rec) local first = at() \
        biter('medium-biter', 0, 17) mod('engineer').defend(rec) local kept = at() biter('behemoth-biter', -20, 0) mod('engineer').defend(rec) \
        rcon.print(first .. ' ' .. kept .. ' ' .. at())")).await?;
    println!("held: {held}");
    check!(
        "target-score",
        held.trim() == "18,0 18,0 -20,0",
        "kept until clearly worse: {held}"
    );

    Ok(())
}

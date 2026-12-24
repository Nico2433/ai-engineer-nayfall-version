//! The green science case (`ONLY=goals-green`): the owner's goal goes all the way by itself, and its rate holds after.
use super::game_minutes;
use crate::game::Game;
use crate::server::Server;
use crate::suites::util::tool;
use crate::{R, check};
use serde_json::{Value, json};
use std::time::Duration;

/// The rung-2 fixture of the eval on Nauvis (red science researched with its goal COMPLETE, steam power researched, nothing built, no
/// green): the owner's `goal logistic-science-pack` goes all the way to COMPLETE by itself, with no model. Dumps the goal's state
/// and the engineer's job and log every game minute so a stall shows where.
pub(super) async fn green(server: &Server) -> R<()> {
    let game = server.game("test-app");
    server.lua("rcon.print(\"ok\")").await?;
    server.lua("rcon.print(\"ok\")").await?;
    server
        .lua("game.surfaces[1].peaceful_mode=true for _,e in pairs(game.surfaces[1].find_entities_filtered{force=\"enemy\"}) do e.destroy() end")
        .await?;
    game.test_spawn(None, None, None).await?;
    let rung = server
        .lua(concat!(
            "__ai-engineer-nayfall__ local f=game.forces.player for _,n in pairs({\"electronics\",\"steam-power\",\"automation-science-pack\",\"automation\"}) do f.technologies[n].researched=true end ",
            "local G = mod('goals') ",
            "local ok,g=pcall(G.add,storage.engineers[0],\"automation-science-pack\",nil,\"PLAYER\") ",
            "if ok and type(g)==\"table\" and g.status then g.line,g.block=nil,nil local m=g.rate*0.9 ",
            "g.status,g.finished=\"COMPLETE\",game.tick g.reason=g.item..\" is automated: \"..G.verified_text(g,m,\"by hand (the engineer carries the inputs)\") ",
            "for _,k in ipairs(g.tasks or {}) do k.status=\"COMPLETE\" if k.kind==\"VERIFY\" then k.measured=m end end end ",
            // (A technology the owner started meanwhile, as the eval's model does: the goal's own research waits behind it.)
            "f.add_research(\"electric-mining-drill\") ",
            "rcon.print(tostring(ok)..\" \"..tostring(ok and g.status)..\" \"..tostring(ok and g.id or g))",
        ))
        .await?;
    println!("rung 1 goal: {rung}");
    check!(
        "goals/green",
        rung.starts_with("true COMPLETE "),
        "the red science goal of rung 1 is set up and complete: {rung}"
    );
    let goal = tool(
        &game,
        "goal",
        json!({"item": "logistic-science-pack", "per_second": 0.167}),
    )
    .await?;
    let id = goal["id"].clone();
    // (The engineer's time on fuel, looked at once a second: refuelling and coal jobs against all.)
    server
        .lua(concat!(
            "__ai-engineer-nayfall__ storage.t_fuel={0,0} script.on_nth_tick(61,function() local j=storage.engineers[0].job ",
            "local d=j and j.describe or '' local t=storage.t_fuel t[2]=t[2]+1 ",
            "if d:find('refuel') or d:find('coal') or d:find('fuel') then t[1]=t[1]+1 end end) rcon.print(1)",
        ))
        .await?;
    server.lua("game.speed=30").await?;
    let mut next_dump = 1.0;
    let (mut at_30, mut checked_40) = (None, false);
    loop {
        tokio::time::sleep(Duration::from_secs(2)).await;
        let minutes = game_minutes(server).await?;
        let status = tool(&game, "goal", json!({"action": "status", "id": id})).await?;
        if minutes >= 30.0 && at_30.is_none() {
            at_30 = Some(research(server).await?);
        }
        if (minutes >= 40.0 || status["status"] == "COMPLETE") && !checked_40 {
            checked_40 = true;
            let (share, now) = (fuel_share(server).await?, research(server).await?);
            println!(
                "at {minutes:.1} game min: {share:.2} of the time on fuel, research {now:.2} (1: done; at 30 min {at_30:?})"
            );
            if share >= 1.0 / 3.0 {
                return Err(format!(
                    "[goals/green] fuel takes {share:.2} of the engineer's time"
                ));
            }
            if now < 1.0 && at_30.is_some_and(|before| now <= before) {
                return Err(format!(
                    "[goals/green] research doesn't advance: {now:.2} at {minutes:.1} game min"
                ));
            }
        }
        if status["status"] == "COMPLETE" {
            let share = fuel_share(server).await?;
            println!(
                "green science goal COMPLETE at {minutes:.1} game min, {share:.2} of the time on fuel"
            );
            return held(server, &game, &id, minutes).await;
        }
        if minutes >= next_dump {
            next_dump = minutes + 2.0;
            let job = server
                .lua("__ai-engineer-nayfall__ local r=storage.engineers[0] local l=r.auto and r.auto.log or {} local o={} for i=math.max(1,#l-2),#l do o[#o+1]=tostring(type(l[i])==\"table\" and serpent.line(l[i]) or l[i]) end local f=game.forces.player local cr=f.current_research local lab=game.surfaces[1].find_entities_filtered{type=\"lab\"}[1] local ch=r.entity local inv=ch.get_main_inventory() rcon.print(serpent.line(r.job and (r.job.describe or r.job.kind) or \"no job\")..\" | research=\"..(cr and cr.name or \"-\")..\" \"..math.floor(f.research_progress*100)..\"% lab=\"..(lab and (lab.get_item_count(\"automation-science-pack\")..\" red, status \"..lab.status) or \"none\")..\" me: red \"..inv.get_item_count(\"automation-science-pack\")..\" fe \"..inv.get_item_count(\"iron-plate\")..\" cu \"..inv.get_item_count(\"copper-plate\")..\" | \"..table.concat(o,\" / \")..\" | auto:\"..(function() local x={} for k,v in pairs(r.auto or {}) do if type(v)~=\"table\" then x[#x+1]=k..\"=\"..tostring(v) end end table.sort(x) return table.concat(x,\",\") end)()..\" tick \"..game.tick..\" furnaces:\"..(function() local x={} for _,fu in pairs(game.surfaces[1].find_entities_filtered{name={\"stone-furnace\",\"steel-furnace\",\"electric-furnace\"}}) do x[#x+1]=\"(\"..fu.position.x..\",\"..fu.position.y..\" fuel \"..serpent.line(fu.get_fuel_inventory().get_contents(),{compact=true})..\" items \"..serpent.line(fu.get_inventory(defines.inventory.crafter_input).get_contents(),{compact=true})..\" out \"..serpent.line(fu.get_inventory(defines.inventory.crafter_output).get_contents(),{compact=true})..\")\" end return table.concat(x,\" \") end)())")
                .await?;
            println!(
                "[{minutes:.1} min] {} next={} waiting={} blocked={} | {job}",
                status["status"], status["next"], status["waiting"], status["reason"]
            );
        }
        if status["status"] == "BLOCKED" || minutes > 180.0 {
            return Err(format!(
                "[goals/green] the green science goal didn't complete ({} at {minutes:.1} game min): {status}",
                status["status"]
            ));
        }
    }
}

/// The share of the looks so far that found the engineer refuelling or fetching coal.
async fn fuel_share(server: &Server) -> R<f64> {
    let r = server
        .lua("__ai-engineer-nayfall__ rcon.print(storage.t_fuel[1] .. ' ' .. storage.t_fuel[2])")
        .await?;
    let (on_fuel, looks) = r.trim().split_once(' ').unwrap_or_default();
    let looks = crate::case::number(looks);
    check!(
        "goals/green",
        looks >= 60.0,
        "the fuel-time sampler looked at the engineer: {r}"
    );
    Ok(crate::case::number(on_fuel) / looks)
}

/// The green science research: 1 once done, else its progress.
async fn research(server: &Server) -> R<f64> {
    let r = server
        .lua("local f=game.forces.player local t=f.technologies['logistic-science-pack'] rcon.print(t.researched and 1 or (f.current_research==t and f.research_progress or t.saved_progress))")
        .await?;
    Ok(crate::case::number(&r))
}

/// Green packs made so far, by the game's own count, and the tick.
async fn made(server: &Server) -> R<(f64, f64)> {
    let r = server
        .lua("rcon.print(game.forces.player.get_item_production_statistics(game.surfaces[1]).get_input_count('logistic-science-pack') .. ' ' .. game.tick)")
        .await?;
    let (packs, tick) = r.trim().split_once(' ').unwrap_or_default();
    Ok((crate::case::number(packs), crate::case::number(tick)))
}

/// One good minute can be a stock running through: the goal's output, measured a minute apart five times after it
/// completed, has to average what completing takes (0.8 of 0.167 a second), by the mod's meter and by the packs the game
/// counts as made over the same minutes.
async fn held(server: &Server, game: &Game, id: &Value, from: f64) -> R<()> {
    let mut rates = Vec::new();
    let (before, start) = made(server).await?;
    while rates.len() < 5 {
        tokio::time::sleep(Duration::from_millis(500)).await;
        if game_minutes(server).await? < from + rates.len() as f64 + 1.0 {
            continue;
        }
        let status = tool(game, "goal", json!({"action": "status", "id": id})).await?;
        rates.push(status["measured_per_second"].as_f64().unwrap_or(0.0));
    }
    let mean = rates.iter().sum::<f64>() / rates.len() as f64;
    println!("green science a second, the five minutes after: {rates:?}, mean {mean:.3}");
    if mean < 0.8 * 0.167 {
        return Err(format!(
            "[goals/green] the rate didn't hold after completing: {rates:?}, mean {mean:.3}"
        ));
    }
    let (after, end) = made(server).await?;
    let counted = (after - before) / ((end - start) / 60.0);
    println!("green science the game counted over those minutes: {counted:.3} a second");
    check!(
        "goals/green",
        counted >= 0.8 * 0.167,
        "the packs made bear the meter out: {counted:.3} a second"
    );
    Ok(())
}

//! What a player takes out stays out, on a real machine column the engineer built (knowledge/parts.lua): its output
//! inserter taken out is said once and not rebuilt, and put back by hand the goal goes on without a word; saved and
//! loaded with it out, nothing pauses or is rebuilt on loading. A player's mining can't be raised from a script: the
//! case calls what the mined and built handlers call.
use super::util::{PRELUDE, tool};
use crate::game::Game;
use crate::harness::{Session, with_session};
use crate::server::{Server, StartOptions};
use crate::suites::ports;
use crate::suites::util::OwnSave;
use crate::suites::util::wait_ticks;
use crate::{R, check};
use serde_json::{Value, json};
use std::time::Duration;

const C: &str = "parts-column";

async fn lua(server: &Server, code: &str) -> R<String> {
    Ok(server
        .mod_lua(&format!("{PRELUDE} {code}"))
        .await?
        .trim()
        .to_string())
}

/// `status removed made inserter_stands` of the goal, the last for the spot the inserter was taken from.
const STATE: &str = "local g = mod('goals').get(0, storage.t_goal) local t = storage.t_spot \
    local there = t and #game.surfaces[1].find_entities_filtered{name = t.name, position = t.position, radius = 0.4} or 0 \
    rcon.print(g.status .. ' ' .. mod('parts').removed(g) .. ' ' .. math.floor(g.made or 0) .. ' ' .. there)";

/// The output inserter (the one dropping into a chest) taken out, as a player's mining does it.
const TAKE: &str = "local g = mod('goals').get(0, storage.t_goal) for _, p in pairs(g.parts or {}) do \
    local x = p.type == 'inserter' and p.unit and game.surfaces[1].find_entities_filtered{name = p.name, position = {p.x, p.y}, radius = 0.4}[1] \
    if x and x.drop_target and x.drop_target.type == 'container' then \
    storage.t_spot = {name = x.name, position = x.position, direction = x.direction} \
    mod('parts').taken(x.unit_number) x.destroy() rcon.print('taken') return end end \
    rcon.print('no output inserter among ' .. serpent.line(g.parts))";

/// The owner's own hand takes one of the goal's parts out and remembers where it stood.
const OWNER_TAKES: &str = "local g = mod('goals').get(0, storage.t_goal) local keys = {} for k, p in pairs(g.parts or {}) do if p.unit then keys[#keys + 1] = k end end table.sort(keys) \
    local p = g.parts[keys[1]] local x = game.surfaces[1].find_entities_filtered{name = p.name, position = {p.x, p.y}, radius = 0.4}[1] \
    storage.engineers[0].owner = 1 storage.t_owner = storage.t_owner or {} storage.t_owner[#storage.t_owner + 1] = {name = x.name, position = x.position, direction = x.direction} \
    mod('parts').taken(x.unit_number, storage.engineers[0].owner, x) x.destroy() storage.engineers[0].owner = 0 rcon.print('taken')";

/// The PART_REMOVED messages among the events after `after`, for `seconds`.
async fn news(game: &Game, after: &mut i64, seconds: u64) -> R<Vec<String>> {
    let mut out = Vec::new();
    for _ in 0..seconds {
        tokio::time::sleep(Duration::from_secs(1)).await;
        let poll = game.poll(*after).await?;
        for item in poll["items"].as_array().into_iter().flatten() {
            *after = (*after).max(item["id"].as_i64().unwrap_or(0));
            let text = item["data"]["result"].as_str().unwrap_or("");
            if text.starts_with("PART_REMOVED") {
                out.push(text.to_string());
            }
        }
    }
    Ok(out)
}

fn words(state: &str) -> Vec<&str> {
    state.split_whitespace().collect()
}

async fn build(server: &Server, save: &std::path::Path) -> R<()> {
    let game = server.game("parts-app");
    server.lua("rcon.print(1)").await?;
    server.lua("rcon.print(1)").await?;
    server
        .lua(concat!(
            "local s=game.surfaces[1] s.peaceful_mode=true for _,e in pairs(s.find_entities_filtered{area={{-80,-80},{80,80}}}) do e.destroy() end ",
            "local t={} for x=-80,80 do for y=-80,80 do t[#t+1]={name=\"grass-1\",position={x,y}} end end s.set_tiles(t) ",
            "local eei=s.create_entity{name=\"electric-energy-interface\",position={-12,-12},force=\"player\"} ",
            "eei.power_production=10000000/60 eei.electric_buffer_size=100000000 ",
            "s.create_entity{name=\"small-electric-pole\",position={-10.5,-10.5},force=\"player\"} ",
            "local f=game.forces.player for _,n in pairs({\"steam-power\",\"electronics\",\"automation-science-pack\",\"automation\"}) do f.technologies[n].researched=true end ",
            "f.chart(s,{{-96,-96},{96,96}}) rcon.print(1)",
        ))
        .await?;
    game.test_spawn(Some((0.0, 0.0)), None, None).await?;
    server
        .lua(concat!(
            "local e=game.surfaces[1].find_entities_filtered{type=\"character\"}[1] ",
            "for _,i in pairs({{\"iron-plate\",1500},{\"copper-plate\",300},{\"wood\",40}}) do e.insert{name=i[1],count=i[2]} end",
        ))
        .await?;
    let mut after = game.poll(0).await?["seq"].as_i64().unwrap_or(0);
    let goal = tool(
        &game,
        "goal",
        json!({"item": "iron-gear-wheel", "per_minute": 30}),
    )
    .await?;
    let id = goal["id"].as_str().unwrap_or("").to_string();
    lua(server, &format!("storage.t_goal = '{id}' rcon.print(1)")).await?;
    server.lua("game.speed=10").await?;
    server
        .until("the gear column built and measured", 420.0, async || {
            let status: Value = tool(&game, "goal", json!({"action": "status", "id": id})).await?;
            Ok((status["status"] == "COMPLETE").then_some(()))
        })
        .await?;
    news(&game, &mut after, 1).await?;

    // Taken out: said once, not rebuilt; paused only if nothing more comes of it.
    let taken = lua(server, TAKE).await?;
    check!(C, taken == "taken", "{taken}");
    let first = lua(server, STATE).await?;
    // (Well past the wait after which a goal that gives nothing pauses, at speed 10.)
    let said = news(&game, &mut after, 30).await?;
    let now = lua(server, STATE).await?;
    println!("  {first} -> {now}: {said:?}");
    let (was, is) = (words(&first), words(&now));
    check!(C, is[1] == "1" && is[3] == "0", "stays out: {now}");
    let paused = is[0] == "PAUSED_BY_OWNER";
    check!(
        C,
        paused || is[2].parse::<i64>().ok() > was[2].parse::<i64>().ok(),
        "gives nothing, yet isn't paused: {first} -> {now}"
    );
    let removals = said.iter().filter(|t| t.contains("taken out")).count();
    check!(
        C,
        removals == 1 && said.len() <= 1 + usize::from(paused),
        "said once: {said:?}"
    );

    // Put back by hand: its own again, on it goes, no word.
    lua(server, "local t = storage.t_spot local x = game.surfaces[1].create_entity{name = t.name, position = t.position, direction = t.direction, force = 'player'} mod('parts').built(x) rcon.print(1)").await?;
    let said = news(&game, &mut after, 3).await?;
    let back = lua(server, STATE).await?;
    check!(
        C,
        said.is_empty() && words(&back)[1] == "0" && words(&back)[0] != "PAUSED_BY_OWNER",
        "back without a word: {back} {said:?}"
    );

    // The owner takes parts down one after another, some seconds between: one piece of news, naming them, and no invitation.
    for _ in 0..3 {
        let taken = lua(server, OWNER_TAKES).await?;
        check!(C, taken == "taken", "{taken}");
        wait_ticks(server, 300).await?;
    }
    let said = news(&game, &mut after, 6).await?;
    check!(
        C,
        said.len() == 1
            && said[0].contains("by your owner")
            && said[0].contains("only if asked")
            && !said[0].contains("To have it back"),
        "one piece of news, who it was, and it is theirs to ask: {said:?}"
    );
    lua(server, "for _, t in ipairs(storage.t_owner) do local x = game.surfaces[1].create_entity{name = t.name, position = t.position, direction = t.direction, force = 'player'} mod('parts').built(x) end rcon.print(1)").await?;
    news(&game, &mut after, 2).await?;

    // Out again, and saved at once.
    server.lua("game.speed=1").await?;
    let taken = lua(server, TAKE).await?;
    check!(C, taken == "taken", "{taken}");
    server.lua("game.tick_paused = true rcon.print(1)").await?;
    server.keep_save(save).await?;
    Ok(())
}

async fn loaded(server: &Server) -> R<()> {
    server.lua("game.tick_paused = true rcon.print(1)").await?;
    let first = lua(server, STATE).await?;
    server
        .lua("game.speed=5 game.tick_paused = false rcon.print(1)")
        .await?;
    tokio::time::sleep(Duration::from_secs(8)).await;
    let now = lua(server, STATE).await?;
    println!("  loaded: {first} -> {now}");
    for state in [&first, &now] {
        let w = words(state);
        check!(
            C,
            w[0] != "PAUSED_BY_OWNER" && w[1] == "1" && w[3] == "0",
            "neither paused nor rebuilt on loading: {state}"
        );
    }
    Ok(())
}

pub async fn run() -> R<()> {
    with_session(C, async |s: &Session| {
        let save = OwnSave::new("parts-save")?;
        s.server(StartOptions::port(ports::PARTS), async |server: &Server| {
            build(server, &save).await
        })
        .await?;
        let mut o = StartOptions::port(ports::PARTS_2);
        o.save = Some(save.to_path_buf());
        // (Another version, so loading runs on_configuration_changed, as an update of the mod does.)
        o.mod_version = Some("99.0.0".into());
        let result = s
            .server(o, async |server: &Server| loaded(server).await)
            .await;
        result?;
        println!("PARTS COLUMN TEST PASSED");
        Ok(())
    })
    .await
}

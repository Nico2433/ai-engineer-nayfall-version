//! Keep-busy's pollution watch: a row of iron drills and a (switched-off) biter nest six chunks east.
//! Pollution is set by hand, chunk by chunk, to stand in for the cloud spreading toward the nest: first gun turret research, nothing
//! held back before the opening stands, then drills paused while no loaded turret guards that side, all back once two do (cloud still
//! there), paused again for a while after a building was lost, and back with the setting or keep-busy turned off. `SPEED` (default 10).
use super::util::{und, undefined};
use crate::case::{falsy, number};
use crate::game::Game;
use crate::harness::with_server;
use crate::server::{Server, StartOptions};
use crate::suites::ports;
use crate::{R, check, check_eq, check_match};
use serde_json::{Value, json};
use std::cell::Cell;
use std::time::{Duration, Instant};

pub async fn run() -> R<()> {
    with_server("pollution", StartOptions::port(ports::POLLUTION), body).await
}

#[derive(Clone, Copy)]
enum Cloud {
    Nothing,
    /// Chunks 0..k along y=0 (centers at 16 + 32i), below the 15 at which pollution spreads further.
    Chunks(u32),
    Clear,
}

struct Watch<'a> {
    server: &'a Server,
    game: Game,
    speed: f64,
    /// Set pollution decays and spreads a little; it's set again while waiting.
    cloud: Cell<Cloud>,
}

impl Watch<'_> {
    async fn set_cloud(&self, k: u32) -> R<()> {
        self.server
            .lua(&format!("local s=game.surfaces[1] s.clear_pollution() for i=0,{k} do s.set_pollution({{16+32*i,16}},10) end rcon.print(\"ok\")"))
            .await?;
        Ok(())
    }

    async fn keep(&self) -> R<()> {
        match self.cloud.get() {
            Cloud::Nothing => Ok(()),
            Cloud::Chunks(k) => self.set_cloud(k).await,
            Cloud::Clear => self
                .server
                .lua("game.surfaces[1].clear_pollution()")
                .await
                .map(|_| ()),
        }
    }

    async fn tool(&self, name: &str, args: Value) -> R<Value> {
        let r = self.game.tool(name, args).await?;
        if !r.ok {
            return Err(format!("{name} failed: {}", r.error));
        }
        Ok(r.result)
    }

    async fn paused(&self) -> R<f64> {
        Ok(number(
            &self
                .server
                .lua("local n=0 for _,d in pairs(game.surfaces[1].find_entities_filtered{type=\"mining-drill\"}) do if d.disabled_by_script then n=n+1 end end rcon.print(n)")
                .await?,
        ))
    }

    /// Waits up to `minutes` of game time at this speed (plus 5 s), keeping the cloud up meanwhile.
    async fn until<T>(
        &self,
        what: &str,
        minutes: f64,
        mut check: impl AsyncFnMut() -> R<Option<T>>,
    ) -> R<T> {
        let start = Instant::now();
        let limit = Duration::from_secs_f64(minutes * 60.0 / self.speed + 5.0);
        while start.elapsed() < limit {
            self.keep().await?;
            if let Some(r) = check().await? {
                return Ok(r);
            }
            tokio::time::sleep(Duration::from_secs(1)).await;
        }
        Err(format!("Timed out waiting for {what}"))
    }
}

async fn body(server: &Server) -> R<()> {
    let speed: f64 = std::env::var("SPEED")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(10.0);
    let w = Watch {
        server,
        game: server.game("test-app"),
        speed,
        cloud: Cell::new(Cloud::Nothing),
    };
    server.lua("rcon.print(\"ok\")").await?;
    server.lua("rcon.print(\"ok\")").await?;
    // Flat grass with no trees (sparse land), no other enemies, a row of 8 burner iron drills into furnaces, and one nest at chunk
    // (6, 0), switched off so it sends nothing.
    server
        .lua(concat!(
            "local s=game.surfaces[1] game.map_settings.enemy_expansion.enabled=false ",
            "for _,e in pairs(s.find_entities_filtered{force=\"enemy\"}) do e.destroy() end ",
            "s.request_to_generate_chunks({96,0},5) s.force_generate_chunk_requests() ",
            "for _,e in pairs(s.find_entities_filtered{area={{-64,-64},{256,64}}}) do if e.type~=\"character\" then e.destroy() end end ",
            "local t={} for x=-64,256 do for y=-64,64 do t[#t+1]={name=\"grass-1\",position={x,y}} end end s.set_tiles(t) ",
            "for x=8,26 do for y=-2,1 do s.create_entity{name=\"iron-ore\",position={x+0.5,y+0.5},amount=5000} end end ",
            "for i=0,7 do local x=10+2*i ",
            "  local d=s.create_entity{name=\"burner-mining-drill\",position={x,0},direction=defines.direction.south,force=\"player\"} ",
            "  d.insert{name=\"coal\",count=20} ",
            "  local f=s.create_entity{name=\"stone-furnace\",position={x,2},force=\"player\"} f.insert{name=\"coal\",count=20} end ",
            "local n=s.create_entity{name=\"biter-spawner\",position={208,16},force=\"enemy\"} n.disabled_by_script=true ",
            "local f=game.forces.player f.technologies[\"automation-science-pack\"].researched=true ",
            "f.chart(s,{{-96,-96},{256,96}}) s.clear_pollution() rcon.print(\"ready\")",
        ))
        .await?;
    w.game.test_spawn(Some((0.0, 6.0)), None, None).await?;
    server
        .lua(concat!(
            "local e=game.surfaces[1].find_entities_filtered{type=\"character\"}[1] ",
            "for _,i in pairs({{\"iron-plate\",400},{\"copper-plate\",100},{\"coal\",100},{\"wood\",20}}) do e.insert{name=i[1],count=i[2]} end",
        ))
        .await?;
    server.lua(&format!("game.speed={speed}")).await?;
    w.game.test_keep_busy(true).await?;

    // No pollution: clear.
    let seen = w
        .until("a clear reading", 2.0, async || {
            let p = w.tool("observe", json!({"radius": 16})).await?["pollution"].clone();
            Ok((!falsy(&p)).then_some(p))
        })
        .await?;
    println!("clear: {seen}");
    check_match!(
        "pollution/clear",
        seen["status"].as_str().unwrap_or(""),
        "^clear",
        "no pollution reads clear"
    );

    // The cloud 5 chunks from the nest: getting ready (turret research first), nothing paused.
    w.cloud.set(Cloud::Chunks(1));
    let ready = w
        .until("the prepare level", 3.0, async || {
            let p = w.tool("observe", json!({"radius": 16})).await?["pollution"].clone();
            Ok((p["chunks_from_nest"] == json!(5)).then_some(p))
        })
        .await?;
    println!("prepare: {ready}");
    check_match!(
        "pollution/prepare",
        ready["status"].as_str().unwrap_or(""),
        "spreading",
        "getting ready"
    );
    w.until("gun turret research", 1.0, async || {
        let r = server.lua("rcon.print(tostring(game.forces.player.current_research and game.forces.player.current_research.name))").await?;
        Ok((r.trim() == "gun-turret").then_some(()))
    })
    .await?;
    check_eq!(
        "pollution/prepare",
        w.paused().await?,
        0.0,
        "nothing paused while only getting ready"
    );

    // 3 chunks away (closer than the 4 at which the cloud counts as at the nest on bare land without turrets), the opening not up: nothing
    // is held back.
    w.cloud.set(Cloud::Chunks(3));
    let at_nest = |p: &Value| p["status"].as_str().unwrap_or("").starts_with("at a nest");
    let early = w
        .until("the cloud at the nest", 3.0, async || {
            let p = w.tool("observe", json!({"radius": 16})).await?["pollution"].clone();
            Ok(at_nest(&p).then_some(p))
        })
        .await?;
    check_match!(
        "pollution/opening",
        early["status"].as_str().unwrap_or(""),
        "builds on$",
        "the opening goes on"
    );
    check_eq!(
        "pollution/opening",
        w.paused().await?,
        0.0,
        "nothing paused before the opening stands"
    );

    // The opening up, no turret to be had: what pollutes is held back, the rest isn't, and drills are paused (two kept running).
    server
        .mod_lua("local _, rec = next(storage.engineers) rec.auto.opened = true rcon.print(1)")
        .await?;
    let n = w
        .until("drills paused", 6.0, async || {
            let p = w.paused().await?;
            Ok((p != 0.0).then_some(p))
        })
        .await?;
    let held = w.tool("observe", json!({"radius": 16})).await?["pollution"].clone();
    println!("paused: {n} {held}");
    check_eq!("pollution/pause", n, 3.0, "three drills paused at a time");
    check_match!(
        "pollution/hold",
        held["status"].as_str().unwrap_or(""),
        "no loaded turret",
        "it says why"
    );
    let drills = number(
        &server
            .lua("rcon.print(game.surfaces[1].count_entities_filtered{type=\"mining-drill\"})")
            .await?,
    );
    check!("pollution/pause", drills >= 8.0, "paused drills stay built");
    let what = server
        .mod_lua(concat!(
            "local _, rec = next(storage.engineers) local held = mod('pollution').held local out = {} ",
            "for _, item in ipairs{'electric-mining-drill', 'stone-furnace', 'assembling-machine-1', 'boiler', 'steam-engine', 'lab', 'gun-turret', 'small-electric-pole', 'transport-belt', 'inserter', 'radar', 'wooden-chest'} do ",
            "if held(rec, {kind = 'steps', args = {steps = {{action = 'place', item = item}}}}) then out[#out + 1] = item end end rcon.print(table.concat(out, ' '))"))
        .await?;
    check_eq!(
        "pollution/hold",
        what.trim(),
        "electric-mining-drill stone-furnace assembling-machine-1 boiler",
        "what pollutes is held back, nothing else"
    );

    // Turrets researched (and on hand): two go up between the drills and the nest. (With them the cloud counts as at it from 2 chunks.)
    w.cloud.set(Cloud::Chunks(4));
    server
        .lua(concat!(
            "game.forces.player.technologies[\"gun-turret\"].researched=true ",
            "local e=game.surfaces[1].find_entities_filtered{type=\"character\"}[1] e.insert{name=\"gun-turret\",count=2} e.insert{name=\"firearm-magazine\",count=100}",
        ))
        .await?;
    // (Distances from the nest; `nearest` is the engineer's building nearest it.)
    let turrets = w
        .until("guard turrets", 5.0, async || {
            let t = server
                .lua_json(concat!(
                    "local s,n=game.surfaces[1],{x=208,y=16} local function d(e) return math.sqrt((e.position.x-n.x)^2+(e.position.y-n.y)^2) end ",
                    "local out={turrets={}} for _,t in pairs(s.find_entities_filtered{name=\"gun-turret\"}) do out.turrets[#out.turrets+1]={d=d(t),ammo=t.get_item_count(\"firearm-magazine\")} end ",
                    "for _,b in pairs(s.find_entities_filtered{force=\"player\",type={\"mining-drill\",\"furnace\",\"container\"}}) do if not out.nearest or d(b)<out.nearest then out.nearest=d(b) end end ",
                    "rcon.print(helpers.table_to_json(out))",
                ))
                .await?;
            let list = t["turrets"].as_array().cloned().unwrap_or_default();
            Ok((list.len() >= 2 && list.iter().all(|x| x["ammo"].as_f64().unwrap_or(0.0) > 0.0)).then_some(t))
        })
        .await?;
    println!("turrets: {turrets}");
    let nearest = turrets["nearest"].as_f64().unwrap_or(f64::NAN);
    check!(
        "pollution/turrets",
        turrets["turrets"]
            .as_array()
            .is_some_and(|l| l
                .iter()
                .all(|t| t["d"].as_f64().unwrap_or(f64::NAN) < nearest
                    && t["d"].as_f64().unwrap_or(0.0) > 44.0)),
        "turrets between the base and the nest, outside its clearance"
    );

    // The cloud is still there, that side is guarded: every drill comes back.
    w.until("the drills back behind the turrets", 2.0, async || {
        Ok((w.paused().await? == 0.0).then_some(()))
    })
    .await?;
    let guarded = w.tool("observe", json!({"radius": 16})).await?["pollution"].clone();
    println!("guarded: {guarded}");
    check!(
        "pollution/guarded",
        at_nest(&guarded),
        "the cloud didn't move"
    );
    check_match!(
        "pollution/guarded",
        guarded["status"].as_str().unwrap_or(""),
        "builds on$",
        "guarded, it builds on"
    );

    // A building lost to enemies: held back for some minutes, then on again.
    server
        .lua(concat!(
            "local s = game.surfaces[1] local by = s.create_entity{name = 'small-biter', position = {150, 40}, force = 'enemy'} ",
            "s.find_entities_filtered{type = 'furnace'}[1].die('enemy', by) by.destroy() rcon.print(1)",
        ))
        .await?;
    w.until("drills paused after a loss", 4.0, async || {
        Ok((w.paused().await? > 0.0).then_some(()))
    })
    .await?;
    let lost = w.tool("observe", json!({"radius": 16})).await?["pollution"].clone();
    check_match!(
        "pollution/lost",
        lost["status"].as_str().unwrap_or(""),
        "enemies destroyed",
        "it says why"
    );
    w.until("the drills back after a loss", 6.0, async || {
        Ok((w.paused().await? == 0.0).then_some(()))
    })
    .await?;
    println!("held back after a loss, then on again");

    // The turrets gone and none to be had: held back again. The map setting off: the watch stops as if the map had no pollution, and
    // paused drills restart; keep-busy off does so too.
    server
        .lua(concat!(
            "game.forces.player.technologies['gun-turret'].researched = false game.forces.player.recipes['gun-turret'].enabled = false ",
            "for _, t in pairs(game.surfaces[1].find_entities_filtered{name = 'gun-turret'}) do t.destroy() end ",
            "game.surfaces[1].find_entities_filtered{type = 'character'}[1].remove_item{name = 'gun-turret', count = 100} rcon.print(1)",
        ))
        .await?;
    let respect =
        |on: bool| format!("settings.global[\"ai-engineer-respect-pollution\"] = {{value = {on}}}");
    w.until("drills paused without turrets", 5.0, async || {
        Ok((w.paused().await? > 0.0).then_some(()))
    })
    .await?;
    server.mod_lua(&respect(false)).await?;
    w.until("the watch turned off by the map setting", 3.0, async || {
        let obs = w.tool("observe", json!({"radius": 16})).await?;
        Ok((w.paused().await? == 0.0 && und(&obs, "pollution") == undefined()).then_some(()))
    })
    .await?;
    println!("map setting off: watch stopped");
    server.mod_lua(&respect(true)).await?;
    w.until("drills paused with the setting on again", 5.0, async || {
        Ok((w.paused().await? > 0.0).then_some(()))
    })
    .await?;
    w.game.test_keep_busy(false).await?;
    check_eq!(
        "pollution/keep-busy-off",
        w.paused().await?,
        0.0,
        "keep-busy off restarts all paused drills"
    );
    w.game.test_keep_busy(true).await?;

    // No nest known: the engineer scouts the edge of the revealed map the cloud nears. (A headless server charts
    // nothing, so generated land is what's revealed: chunks east of 4 are deleted, and the cloud reaches chunk 3, two chunks from the
    // edge.)
    server
        .lua(concat!(
            "local s=game.surfaces[1] for _,e in pairs(s.find_entities_filtered{force=\"enemy\"}) do e.destroy() end ",
            "for c in s.get_chunks() do if c.x>=5 then s.delete_chunk({c.x,c.y}) end end rcon.print(\"ok\")",
        ))
        .await?;
    w.cloud.set(Cloud::Chunks(3));
    let edge = w
        .until("an edge reading", 3.0, async || {
            let p = w.tool("observe", json!({"radius": 16})).await?["pollution"].clone();
            Ok((p.get("chunks_from_edge").is_some()).then_some(p))
        })
        .await?;
    println!("edge: {edge}");
    check_match!(
        "pollution/edge",
        edge["status"].as_str().unwrap_or(""),
        "revealed map",
        "the edge reading says so"
    );
    w.until("scouting reveals past the edge", 8.0, async || {
        Ok((server
            .lua("rcon.print(tostring(game.surfaces[1].is_chunk_generated({6,0})))")
            .await?
            .trim()
            == "true")
            .then_some(()))
    })
    .await?;
    println!("scouted past the edge");

    w.game.test_keep_busy(false).await?;
    println!("Pollution test passed.");
    Ok(())
}

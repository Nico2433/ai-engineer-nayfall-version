//! The smelting columns' layout (autopilot's smelter_layout) on its own: every part placed on flat grass in
//! each frame (four directions, mirrored or not), nothing colliding, every underground belt paired, every inserter and furnace
//! powered once a pole connects to an energy interface. Then ore and coal fed into the trunk: plates come out on both of the bus's
//! plate rows, and coal on its middle row. `SMELTER_FRAMES=all` for all eight frames; default east and one turned. (`RECIPE_FURNACES=1`: with
//! furnaces whose recipe must be set, server.rs.)
use super::util::{num, wait_ticks};
use crate::harness::with_server;
use crate::server::{Server, StartOptions};
use crate::suites::ports;
use crate::{R, check, check_eq};
use serde_json::Value;

pub async fn run() -> R<()> {
    with_server("smelter", StartOptions::port(ports::SMELTER), body).await
}

const MODS: &str = "local ap, bus, frame = mod('autopilot'), mod('bus'), mod('frame') ";

fn parse(raw: &str) -> R<Value> {
    serde_json::from_str(raw).map_err(|_| format!("not JSON: {raw}"))
}

async fn body(server: &Server) -> R<()> {
    let all = crate::case::filter("SMELTER_FRAMES", &["all"])?.names("all");
    let frames: Vec<(i64, bool)> = if all {
        (0..4).flat_map(|d| [(d, false), (d, true)]).collect()
    } else {
        vec![(1, false), (2, true)]
    };
    server.lua("rcon.print(\"ok\")").await?;
    server.lua("rcon.print(\"ok\")").await?;
    // The server loaded its map: what it smelts from what is known already, so no tick pays the pass over every recipe
    // (167 ms with a mod pack of 24,800).
    let made = server
        .mod_lua("rcon.print(tostring(mod('smelter').warm(0)))")
        .await?;
    check_eq!(
        "smelter/warm",
        made.trim(),
        "true",
        "made while the save loads"
    );
    for (dir, mirror) in frames {
        server
            .lua(concat!(
                "local s=game.surfaces[1] s.peaceful_mode=true for _,e in pairs(s.find_entities_filtered{area={{-100,-100},{100,100}}}) do if e.type~=\"character\" then e.destroy() end end ",
                "local t={} for x=-100,100 do for y=-100,100 do t[#t+1]={name=\"grass-1\",position={x,y}} end end s.set_tiles(t) ",
                "local f=game.forces.player f.research_all_technologies() rcon.print(\"ok\")",
            ))
            .await?;
        let code = format!(
            "{MODS}{}",
            [
                format!("local m=frame.make({dir}, {mirror}) local o=frame.at(m,{{x=0,y=0}},-20,-20) "),
                "local places, entries, box, chests, g = ap.smelter_layout(o.x, o.y, 6, 3, false, m) ".into(),
                "local s=game.surfaces[1] local out={placed=0,failed={},unpaired=0,unpowered=0} ".into(),
                "for _,pl in ipairs(places) do local name=prototypes.item[pl[1]].place_result.name local at=pl[2] ".into(),
                "local e=s.create_entity{name=name,position=at.position,direction=at.direction and at.direction*4 or nil,type=at.belt_type,force=\"player\",raise_built=false} ".into(),
                "if e then out.placed=out.placed+1 if at.recipe then e.set_recipe(at.recipe) end else out.failed[#out.failed+1]=name..\"@\"..serpent.line(at.position) end end ".into(),
                "for _,u in pairs(s.find_entities_filtered{name=\"underground-belt\"}) do if not u.underground_belt_neighbour then out.unpaired=out.unpaired+1 end end ".into(),
                // Power: an energy interface west of the first column, on a pole in wire reach of its first pole.
                "s.create_entity{name=\"small-electric-pole\",position=bus.tile(g,-1,12),force=\"player\"} ".into(),
                "local eei=s.create_entity{name=\"electric-energy-interface\",position=bus.at(g,-3,13),force=\"player\"} ".into(),
                "eei.power_production=10000000/60 eei.electric_buffer_size=100000000 ".into(),
                "for _,i in pairs(s.find_entities_filtered{type=\"inserter\"}) do if not i.is_connected_to_electric_network() then out.unpowered=out.unpowered+1 end end ".into(),
                // Feed the trunk from infinity chests by loaders on its entries, then let it run.
                "out.entries={} for ore,t in pairs(entries) do local item=ore ".into(),
                "local d=frame.dir(m,1) local lx,ly=frame.vec(m,-1,0) ".into(),
                "local loader=s.create_entity{name=\"loader-1x1\",position={t.x+0.5,t.y+0.5},direction=d*4,type=\"output\",force=\"player\"} ".into(),
                "local c=s.create_entity{name=\"infinity-chest\",position={t.x+0.5+lx,t.y+0.5+ly},force=\"player\"} ".into(),
                "if c then c.set_infinity_container_filter(1,{name=item,count=100}) end out.entries[#out.entries+1]=ore..\":\"..tostring(loader~=nil)..tostring(c~=nil) end ".into(),
                "storage.smelter_test={g=g,chests=chests} rcon.print(helpers.table_to_json(out))".into(),
            ]
            .concat()
        );
        let r = parse(&server.mod_lua(&code).await?)?;
        println!(
            "frame dir {dir}{}: {r}",
            if mirror { " mirrored" } else { "" }
        );
        // (An empty Lua list comes back as {}.)
        check!(
            "smelter/layout",
            r["failed"].as_object().is_some_and(|o| o.is_empty())
                || r["failed"].as_array().is_some_and(Vec::is_empty),
            "every part fits: {}",
            r["failed"]
        );
        check_eq!(
            "smelter/layout",
            r["unpaired"],
            serde_json::json!(0),
            "every underground belt is paired"
        );
        check_eq!(
            "smelter/layout",
            r["unpowered"],
            serde_json::json!(0),
            "every inserter is powered"
        );
        server.lua("game.speed=20").await?;
        wait_ticks(server, 30000).await?;
        server.lua("game.speed=1").await?;
        let flow = parse(
            &server
                .mod_lua(&format!(
                    "{MODS}{}",
                    concat!(
                        "local g=storage.smelter_test.g local s=game.surfaces[1] local out={} ",
                        "for _,row in pairs({5,6,7}) do local p=bus.tile(g,g.X,row) local b=s.find_entities_filtered{type=\"transport-belt\",position=p,radius=0.3}[1] ",
                        "local c={} if b then for l=1,2 do for _,it in pairs(b.get_transport_line(l).get_contents()) do c[it.name]=(c[it.name] or 0)+it.count end end end ",
                        "out[\"row\"..row]=c end ",
                        "out.taps={} for _,p in pairs(storage.smelter_test.chests) do local ch=s.find_entities_filtered{name=\"wooden-chest\",position=p,radius=0.3}[1] ",
                        "out.taps[#out.taps+1]=ch and helpers.table_to_json(ch.get_inventory(defines.inventory.chest).get_contents()) or \"none\" end ",
                        "out.smelting=0 for _,f in pairs(s.find_entities_filtered{name=\"stone-furnace\"}) do if f.status==defines.entity_status.working then out.smelting=out.smelting+1 end end ",
                        "rcon.print(helpers.table_to_json(out))",
                    )
                ))
                .await?,
        )?;
        println!("  flow: {flow}");
        let present = |row: &str, item: &str| flow[row].get(item).is_some_and(|v| num(v) > 0.0);
        check!(
            "smelter/flow",
            present("row5", "iron-plate") || present("row5", "copper-plate"),
            "plates reach the bus's top row"
        );
        check!(
            "smelter/flow",
            present("row7", "iron-plate") || present("row7", "copper-plate"),
            "plates reach the bus's bottom row"
        );
        check!(
            "smelter/flow",
            present("row6", "coal"),
            "coal reaches the bus's middle row"
        );
        check!(
            "smelter/flow",
            num(&flow["smelting"]) >= 8.0,
            "the furnaces are smelting"
        );
    }
    println!("SMELTER TEST PASSED");
    Ok(())
}

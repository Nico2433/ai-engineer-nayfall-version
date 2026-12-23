//! What comes from another planet: a Lignumis goal blocked on iron plates goes on once they're there, in a landing pad; a
//! platform that keeps delivering counts as a rate; a pad with the force's production off is asked about, not taken from.
use crate::harness::with_server;
use crate::planets::{World, options, start_planet};
use crate::server::Server;
use crate::suites::ports;
use crate::{R, check};
use serde_json::{Value, json};
use std::time::Duration;

pub async fn run() -> R<()> {
    let o = options("lignumis", ports::IMPORTS)?;
    with_server("imports", o, body).await
}

const PRE: &str = "__ai-engineer-nayfall__ local rec=storage.engineers[0] local e=rec.entity local s=e.surface local f=e.force ";

const SET: &str = "settings.global['ai-engineer-use-force-production']={value=";

// A pad near the engineer, the ground under it cleared.
const PAD: &str = "local c={x=math.floor(e.position.x)+14,y=math.floor(e.position.y)} for _,x in pairs(s.find_entities_filtered{area={{c.x-6,c.y-6},{c.x+6,c.y+6}}}) do if x.type~='character' and x.type~='resource' then x.destroy() end end local t={} for x=c.x-6,c.x+6 do for y=c.y-6,c.y+6 do t[#t+1]={name='grass-1',position={x,y}} end end s.set_tiles(t) local pad=s.create_entity{name='cargo-landing-pad',position=c,force=f,raise_built=true} assert(pad,'pad') ";

const PADS: &str = "local pad=s.find_entities_filtered{type='cargo-landing-pad',force=f}[1] ";

const GOALS: &str = "local o={} for _,g in ipairs(storage.goals[0].list) do if g.status~='CANCELLED' then o[#o+1]={item=g.item,status=g.status,reason=g.reason,awaits=g.awaits,from=g.outside and g.outside.text,made=g.made,finite=g.outside and g.outside.finite,machines=(function() local m={} for _,x in pairs(s.find_entities_filtered{type={'assembling-machine','furnace','container'},force=f}) do local t={name=x.name,done=x.type~='container' and x.products_finished or nil} for i=1,x.get_max_inventory_index() do local inv=x.get_inventory(i) for _,c in pairs(inv and inv.get_contents() or {}) do t[c.name]=(t[c.name] or 0)+c.count end end m[#m+1]=t end return m end)(),gears=e.get_item_count('iron-gear-wheel'),trace=g.trace} end end rcon.print(helpers.table_to_json({list=o,pad=(function() local p=s.find_entities_filtered{type='cargo-landing-pad',force=f}[1] return p and p.get_item_count('iron-plate') or 0 end)(),held=e.get_item_count('iron-plate')}))";

async fn read(w: &World<'_>) -> R<Value> {
    w.server.lua_json(&format!("{PRE}{GOALS}")).await
}

/// Looks until `done` or `seconds` (game speed 10) have passed; the last look.
async fn until(w: &World<'_>, seconds: u64, done: impl Fn(&Value) -> bool) -> R<Value> {
    let mut v = read(w).await?;
    for _ in 0..seconds {
        if done(&v) {
            break;
        }
        tokio::time::sleep(Duration::from_secs(1)).await;
        v = read(w).await?;
    }
    Ok(v)
}

fn goal(v: &Value) -> &Value {
    &v["list"][0]
}

/// The lines the engineer told its owner that hold `what`.
async fn told(w: &World<'_>, what: &str) -> R<Vec<String>> {
    let p = w.game.poll_full(0, false, false, 0).await?;
    Ok(p["build_log"]
        .as_array()
        .map(|a| {
            a.iter()
                .filter_map(|l| l["text"].as_str())
                .filter(|t| t.contains(what))
                .map(String::from)
                .collect()
        })
        .unwrap_or_default())
}

async fn ask_gears(w: &World<'_>) -> R<()> {
    w.game
        .tool_ok("goal", json!({"item": "iron-gear-wheel", "per_minute": 10}))
        .await?;
    Ok(())
}

async fn body(server: &Server) -> R<()> {
    let w = start_planet(server, "lignumis", None).await?;
    w.lua(&format!("{PRE}{SET}true}} rec.adopted=true f.research_all_technologies() game.speed=10 rcon.print(1)")).await?;

    // (Power and parts given, so the plates that come are for the gears.)
    w.lua(&format!(
        "{PRE}local at={{math.floor(e.position.x)-10,math.floor(e.position.y)}} for _,n in ipairs({{'electric-energy-interface','substation'}}) do local q=s.find_non_colliding_position(n,at,30,1) assert(s.create_entity{{name=n,position=q,force=f}},n) end for _,i in ipairs({{{{'assembling-machine-3',4}},{{'inserter',8}},{{'wooden-chest',8}},{{'small-electric-pole',40}},{{'medium-electric-pole',20}}}}) do if prototypes.item[i[1]] then e.insert{{name=i[1],count=i[2]}} end end rcon.print(1)"
    ))
    .await?;

    // Nothing from elsewhere: blocked, and waiting for the plates.
    ask_gears(&w).await?;
    let v = read(&w).await?;
    check!(
        "imports/blocked",
        goal(&v)["status"] == "BLOCKED" && goal(&v)["awaits"] == json!(["iron-plate"]),
        "{v}"
    );

    // With the force's production off, plates in a pad are asked about, once, and left where they are.
    w.lua(&format!(
        "{PRE}{SET}false}} {PAD}pad.insert{{name='iron-plate',count=40}} rcon.print(1)"
    ))
    .await?;
    tokio::time::sleep(Duration::from_secs(5)).await;
    let v = read(&w).await?;
    let asked = told(&w, "may I take it?").await?;
    check!(
        "imports/off",
        goal(&v)["status"] == "BLOCKED" && v["pad"] == 40 && asked.len() == 1,
        "{v} told {asked:?}"
    );

    // Allowed: the goal goes on by itself, and the plates come out of the pad.
    w.lua(&format!("{PRE}{SET}true}} rcon.print(1)")).await?;
    let v = until(&w, 30, |v| goal(v)["status"] != "BLOCKED").await?;
    let said = |v: &Value, what: &str| goal(v)["from"].as_str().is_some_and(|t| t.contains(what));
    check!(
        "imports/pile",
        goal(&v)["status"] == "ACTIVE" && said(&v, "enough for at most 20 iron-gear-wheel"),
        "a pile says how many it gives: {v}"
    );
    let v = until(&w, 150, |v| goal(v)["status"] == "COMPLETE").await?;
    check!(
        "imports/finite",
        goal(&v)["status"] == "COMPLETE"
            && goal(&v)["reason"]
                .as_str()
                .is_some_and(|r| r.contains("made from what was brought"))
            && v["pad"] == 0,
        "the pile is taken and the goal ends at what it gave: {v} told {:?}",
        told(&w, "").await?
    );

    // A platform that keeps sending: two deliveries make a rate.
    let made = w.lua(&format!(
        "{PRE}for _,g in ipairs(storage.goals[0].list) do g.status='CANCELLED' end mod('jobs').cancel(rec) rec.auto=nil for _,n in ipairs({{'iron-plate','iron-gear-wheel'}}) do e.remove_item{{name=n,count=100000}} end {PADS}pad.get_inventory(defines.inventory.cargo_landing_pad_main).clear() for _,c in pairs(s.find_entities_filtered{{type={{'container','assembling-machine'}},force=f}}) do local i=c.get_inventory(defines.inventory.chest) if i then i.clear() end end f.unlock_space_location('lignumis') local p=f.create_space_platform{{name='hauler',planet='lignumis',starter_pack='space-platform-starter-pack'}} local hub=p.apply_starter_pack() assert(hub,'no hub') assert(p.hub,'no p.hub') p.hub.get_inventory(defines.inventory.hub_main).insert{{name='iron-plate',count=1000}} local q=pad.get_logistic_point(defines.logistic_member_index.cargo_landing_pad_requester) local sec=q.sections[1] or q.add_section() sec.set_slot(1,{{value={{type='item',name='iron-plate',quality='normal'}},min=100,import_from='nauvis'}}) rcon.print(1)"
    ))
    .await?;
    check!("imports/platform", made == "1", "{made}");
    let rate =
        format!("{PRE}rcon.print(helpers.table_to_json(mod('outside').look(rec,'iron-plate')))");
    let landed = async |n: u64| -> R<()> {
        for _ in 0..60 {
            let got = w
                .lua(&format!(
                    "{PRE}{PADS}rcon.print(pad.get_item_count('iron-plate'))"
                ))
                .await?;
            if got.parse::<u64>().unwrap_or(0) >= n {
                return Ok(());
            }
            tokio::time::sleep(Duration::from_secs(1)).await;
        }
        let why = w.lua(&format!("{PRE}{PADS}local p for _,x in pairs(f.platforms) do p=x end if not p then rcon.print('no platform; force '..f.name..' player has '..table_size(game.forces.player.platforms)) return end local q=pad.get_logistic_point(defines.logistic_member_index.cargo_landing_pad_requester) rcon.print(serpent.line({{state=p.state,at=p.space_location and p.space_location.name,hub=p.hub and p.hub.get_inventory(defines.inventory.hub_main).get_contents(),filters=q.filters,on=q.enabled,pad=pad.get_item_count('iron-plate'),paused=p.paused}}))")).await?;
        Err(format!("nothing landed: {why}"))
    };
    landed(100).await?;
    let one = server.lua_json(&rate).await?;
    w.lua(&format!("{PRE}{PADS}pad.get_inventory(defines.inventory.cargo_landing_pad_main).clear() rcon.print(1)")).await?;
    tokio::time::sleep(Duration::from_secs(8)).await;
    landed(100).await?;
    let two = server.lua_json(&rate).await?;
    println!("rate: one delivery {one}, two {two}");
    check!(
        "imports/rate",
        one["rate"] == 0 && two["rate"].as_f64() > Some(0.0),
        "one delivery is no rate, two are: {one} then {two}"
    );
    w.lua(&format!("{PRE}{PADS}pad.get_inventory(defines.inventory.cargo_landing_pad_main).clear() rcon.print(1)")).await?;
    ask_gears(&w).await?;
    let v = read(&w).await?;
    check!(
        "imports/fed",
        goal(&v)["status"] == "ACTIVE"
            && goal(&v)["from"]
                .as_str()
                .is_some_and(|t| t.contains("keeps coming")),
        "{v}"
    );

    // A line that stands on a rate says so when it stops, and goes on when it's back.
    let request = |on: bool| {
        let slot = if on {
            "sec.set_slot(1,{value={type='item',name='iron-plate',quality='normal'},min=100,import_from='nauvis'}) "
        } else {
            "sec.clear_slot(1) "
        };
        format!(
            "{PRE}{PADS}local sec=pad.get_logistic_point(defines.logistic_member_index.cargo_landing_pad_requester).sections[1] {slot}rcon.print(1)"
        )
    };
    w.lua(&request(false)).await?;
    let v = until(&w, 30, |v| goal(v)["status"] == "BLOCKED").await?;
    let stopped = told(&w, "line has stopped").await?;
    check!(
        "imports/lost",
        goal(&v)["status"] == "BLOCKED"
            && goal(&v)["reason"]
                .as_str()
                .is_some_and(|r| r.contains("no landing pad asks"))
            && stopped.len() == 1,
        "{v} told {stopped:?}"
    );
    w.lua(&request(true)).await?;
    let v = until(&w, 30, |v| goal(v)["status"] != "BLOCKED").await?;
    check!("imports/again", goal(&v)["status"] == "ACTIVE", "{v}");
    w.lua(&format!(
        "{PRE}for _,p in pairs(f.platforms) do p.destroy() end rcon.print(1)"
    ))
    .await?;
    let v = until(&w, 30, |v| goal(v)["status"] == "BLOCKED").await?;
    check!(
        "imports/gone",
        goal(&v)["status"] == "BLOCKED"
            && goal(&v)["reason"]
                .as_str()
                .is_some_and(|r| r.contains("platform that brought it is gone")),
        "{v}"
    );

    // A part another goal already makes is counted on while it has that much to spare.
    w.lua(&format!("{PRE}for _,g in ipairs(storage.goals[0].list) do g.status='CANCELLED' end storage.goals[0].list={{}} mod('jobs').cancel(rec) rec.auto=nil {PADS}local i=pad.get_inventory(defines.inventory.cargo_landing_pad_main) i.clear() i.insert{{name='iron-plate',count=600}} i.insert{{name='copper-cable',count=600}} rcon.print(1)")).await?;
    let circuits = "local out={} for _,g in ipairs(storage.goals[0].list) do if g.status~='CANCELLED' then out[#out+1]={item=g.item,id=g.id,status=g.status,counts=g.counts_on,trace=g.trace} end end rcon.print(helpers.table_to_json({list=out}))";
    for (item, per_minute) in [
        ("electronic-circuit", 30),
        ("inserter", 5),
        ("small-lamp", 28),
    ] {
        w.game
            .tool_ok("goal", json!({"item": item, "per_minute": per_minute}))
            .await?;
    }
    let v = w.server.lua_json(&format!("{PRE}{circuits}")).await?;
    let of = |item: &str| {
        v["list"]
            .as_array()
            .and_then(|a| a.iter().find(|g| g["item"] == item))
            .cloned()
            .unwrap_or_default()
    };
    let line = |g: &Value, what: &str| {
        g["trace"].as_array().is_some_and(|a| {
            a.iter()
                .any(|l| l.as_str().is_some_and(|l| l.contains(what)))
        })
    };
    check!(
        "imports/shared",
        of("inserter")["counts"]["electronic-circuit"]["goal"] == of("electronic-circuit")["id"]
            && line(&of("inserter"), "electronic-circuit: counts on goal"),
        "the inserter goal counts on the circuit goal: {v}"
    );
    check!(
        "imports/spare",
        of("small-lamp")["counts"].is_null()
            && line(&of("small-lamp"), "electronic-circuit: planned its own"),
        "what is left over is not enough for the lamps: {v}"
    );

    // And its machines are fed from the maker's chest; with that empty and the maker built, it waits rather than making them.
    let feed = "local G=mod('goals') local ids={} for _,g in ipairs(storage.goals[0].list) do if g.status~='CANCELLED' then ids[g.item]=g end end local maker,user=ids['electronic-circuit'],ids['inserter'] local at={x=math.floor(e.position.x)+0.5,y=math.floor(e.position.y)+4.5} local chest=s.find_entity('wooden-chest',at) or assert(s.create_entity{name='wooden-chest',position=at,force=f}) chest.get_inventory(defines.inventory.chest).clear() maker.block={placed=true,outputs={{chest=at}}} maker.waiting=nil e.remove_item{name='electronic-circuit',count=10000} ";
    let ask = "local a,why=mod('autopilot_acquire').get_items(rec,{},{{'electronic-circuit',5}},'inserter machines',{counted=user.counts_on}) rcon.print(helpers.table_to_json({a=a and a.args and a.args.steps,why=why}))";
    let full = w
        .server
        .lua_json(&format!(
            "{PRE}{feed}chest.insert{{name='electronic-circuit',count=9}} {ask}"
        ))
        .await?;
    check!(
        "imports/feed",
        full["a"][0]["action"] == "take" && full["a"][0]["item"] == "electronic-circuit",
        "{full}"
    );
    let empty = w.server.lua_json(&format!("{PRE}{feed}{ask}")).await?;
    check!(
        "imports/wait",
        empty["why"]
            .as_str()
            .is_some_and(|t| t.contains("waiting for electronic-circuit from goal")),
        "{empty}"
    );
    Ok(())
}

//! What comes from another planet: a Lignumis goal blocked on iron plates goes on once they're there, in a landing pad; a
//! platform that keeps delivering counts as a rate; a pad with the force's production off is asked about, not taken from.
use crate::harness::with_server;
use crate::planets::{World, options, start_planet};
use crate::server::Server;
use crate::suites::ports;
use crate::suites::util::wait_ticks;
use crate::{R, check};
use serde_json::{Value, json};
use std::time::Duration;

pub async fn run() -> R<()> {
    let o = options("lignumis", ports::IMPORTS)?;
    with_server("imports", o, body).await?;
    let o = options("fulgora", ports::IMPORTS)?;
    with_server("imports-fuel", o, fuel).await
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

/// The timed round that plans blocked goals again (every five game minutes) put far off: what goes on now was woken by what arrived.
const NO_ROUND: &str = "storage.goals[0].replan_at=game.tick+10000000 ";

async fn ask_gears(w: &World<'_>) -> R<()> {
    w.game
        .tool_ok("goal", json!({"item": "iron-gear-wheel", "per_minute": 10}))
        .await?;
    Ok(())
}

async fn body(server: &Server) -> R<()> {
    let w = start_planet(server, "lignumis", None).await?;
    w.lua(&format!("{PRE}{SET}true}} rec.adopted=true f.research_all_technologies() game.speed=10 rcon.print(1)")).await?;

    // (Power and parts given, and the gun's five magazines, so the plates that come are for the gears.)
    w.lua(&format!(
        "{PRE}local at={{math.floor(e.position.x)-10,math.floor(e.position.y)}} for _,n in ipairs({{'electric-energy-interface','substation'}}) do local q=s.find_non_colliding_position(n,at,30,1) assert(s.create_entity{{name=n,position=q,force=f}},n) end for _,i in ipairs({{{{'assembling-machine-3',4}},{{'inserter',8}},{{'wooden-chest',8}},{{'small-electric-pole',40}},{{'medium-electric-pole',20}},{{'firearm-magazine',5}}}}) do if prototypes.item[i[1]] then e.insert{{name=i[1],count=i[2]}} end end rcon.print(1)"
    ))
    .await?;

    // Nothing from elsewhere: blocked, and waiting for the plates. A stock in a far chest not worth the walk (20 plates, 150 tiles) is named in the
    // ask, not counted.
    w.lua(&format!(
        "{PRE}local q={{math.floor(e.position.x)+150,math.floor(e.position.y)}} s.request_to_generate_chunks(q,1) s.force_generate_chunk_requests() local at=assert(s.find_non_colliding_position('wooden-chest',q,30,1)) storage.far=s.create_entity{{name='wooden-chest',position=at,force=f}} storage.far.insert{{name='iron-plate',count=20}} rcon.print(1)"
    ))
    .await?;
    ask_gears(&w).await?;
    // (The base is looked through first: till then it says so and names nothing.)
    let v = until(&w, 30, |v| {
        goal(v)["reason"]
            .as_str()
            .is_some_and(|r| !r.contains("still looking"))
    })
    .await?;
    check!(
        "imports/far-stock-named",
        goal(&v)["reason"]
            .as_str()
            .is_some_and(|r| r.contains("20 iron-plate in the chest at (")
                && r.contains("a stock, not a supply, enough for about 1 minute of this")),
        "{v}"
    );
    w.lua(&format!(
        "{PRE}storage.far.destroy() storage.far=nil rcon.print(1)"
    ))
    .await?;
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
    w.lua(&format!("{PRE}{NO_ROUND}{SET}true}} rcon.print(1)"))
        .await?;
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
    // (By its own log too: a pod still in the air when the platform goes brings enough to finish on what is here.)
    let gone = |v: &Value| {
        let told =
            |t: Option<&str>| t.is_some_and(|t| t.contains("platform that brought it is gone"));
        goal(v)["status"] == "BLOCKED" && told(goal(v)["reason"].as_str())
            || goal(v)["trace"]
                .as_array()
                .is_some_and(|a| a.iter().any(|l| told(l.as_str())))
    };
    let v = until(&w, 30, gone).await?;
    check!("imports/gone", gone(&v), "{v}");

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
    let feed = "local G=mod('goals') local ids={} for _,g in ipairs(storage.goals[0].list) do if g.status~='CANCELLED' then ids[g.item]=g end end local maker,user=ids['electronic-circuit'],ids['inserter'] local chest=storage.feed_chest if not (chest and chest.valid) then chest=assert(s.create_entity{name='wooden-chest',position=s.find_non_colliding_position('wooden-chest',{e.position.x,e.position.y+4},8,1,true),force=f}) storage.feed_chest=chest rec.built[chest.unit_number]=chest rec.built_index=nil end local at=chest.position chest.get_inventory(defines.inventory.chest).clear() local was=maker.block maker.block={placed=true,outputs={{chest=at}}} maker.waiting=nil e.remove_item{name='electronic-circuit',count=10000} local held=rec.crafts rec.crafts=nil ";
    let ask = "local a,why=mod('autopilot_acquire').get_items(rec,{},{{'electronic-circuit',5}},'inserter machines',{counted=user.counts_on}) why=why and mod('words.init').say(why) rcon.print(helpers.table_to_json({a=a and (a.args and a.args.steps or a),why=why}))";
    // (One chest for every ask, and stopped meanwhile: what the maker's own building puts up would be taken from too.)
    w.lua(&format!(
        "{PRE}mod('jobs').cancel(rec) mod('crew.stopped').hold(rec,'player') rcon.print(1)"
    ))
    .await?;
    // (The made-up block is gone again in the same command: a tick would take it for a built one. And what its own building has
    // set aside by now is left out: with wood in the pack the answer was to wait for that.)
    let back = " maker.block=was rec.crafts=held";
    let full = settled(
        &w,
        &format!("{PRE}{feed}chest.insert{{name='electronic-circuit',count=9}} {ask}{back}"),
    )
    .await?;
    check!(
        "imports/feed",
        full["a"][0]["action"] == "take" && full["a"][0]["item"] == "electronic-circuit",
        "{full}"
    );
    let empty = settled(&w, &format!("{PRE}{feed}{ask}{back}")).await?;
    check!(
        "imports/wait",
        empty["why"]
            .as_str()
            .is_some_and(|t| t.contains("waiting for electronic-circuit from goal")),
        "{empty} {}",
        w.lua(&format!("{PRE}local o={{}} for _,x in ipairs(s.find_entities_filtered{{force=f}}) do local i=x.get_output_inventory() if i and i.get_item_count('electronic-circuit')>0 then o[#o+1]=x.name..serpent.line(x.position)..serpent.line(x.last_user and x.last_user.name) end end rcon.print(serpent.line(o))")).await?
    );
    w.lua(&format!(
        "{PRE}mod('crew.stopped').let_go(rec) rcon.print(1)"
    ))
    .await?;
    maker_cancelled(&w).await?;
    one_pile(&w).await?;
    two_players(&w).await?;
    helper_yields(&w).await?;
    busy_pad(&w).await?;
    Ok(())
}

/// The answer once the base has been looked through: that takes ticks, shared with whatever else is being planned.
async fn settled(w: &World<'_>, ask: &str) -> R<Value> {
    let mut last = Value::Null;
    for _ in 0..60 {
        last = w.server.lua_json(ask).await?;
        let why = last["why"].as_str().unwrap_or("");
        if !why.contains("looking through the base") && !why.contains("seeing what can be had") {
            break;
        }
        tokio::time::sleep(Duration::from_millis(250)).await;
    }
    Ok(last)
}

/// Every goal of every engineer forgotten, the pad holding `plates`, engineer 0 carrying only what's in `held`.
async fn fresh(w: &World<'_>, plates: u32, held: &str) -> R<()> {
    // (A pod that had left its platform still lands: sixty plates on top of a scene's hundred. So nothing more is asked for, no
    // platform is left, and what is in the air has come down before the pad is filled.)
    w.lua(&format!("{PRE}for _,p in pairs(f.platforms) do p.destroy(0) end {PADS}local q=pad.get_logistic_point(defines.logistic_member_index.cargo_landing_pad_requester) if q.sections[1] then q.sections[1].clear_slot(1) end rcon.print(1)")).await?;
    let mut air = String::new();
    for look in 0..120 {
        air = w.lua(&format!("{PRE}local n=0 for _,x in pairs(game.surfaces) do n=n+x.count_entities_filtered{{type='cargo-pod'}} end rcon.print(n+table_size(f.platforms))")).await?;
        if air.trim() == "0" {
            break;
        }
        if look == 0 {
            println!("imports: {air} pods or platforms still there, waiting for them");
        }
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
    check!(
        "imports/fresh",
        air.trim() == "0",
        "still in the air after a minute: {air}"
    );
    w.lua(&format!(
        "{PRE}for _,x in pairs(storage.engineers) do mod('jobs').cancel(x) x.auto=nil x.defense={{kit_on=false}} end for id,b in pairs(storage.goals) do b.list={{}} b.watch_cursor=nil b.watch_at=nil b.watch_own=nil b.watch_given=nil end \
         {PADS}local i=pad.get_inventory(defines.inventory.cargo_landing_pad_main) i.clear() if {plates}>0 then i.insert{{name='iron-plate',count={plates}}} end \
         for _,c in pairs(s.find_entities_filtered{{type={{'container','assembling-machine','inserter'}},force=f}}) do c.destroy() end \
         for _,x in pairs(storage.engineers) do x.entity.get_main_inventory().clear() end \
         for _,i in ipairs({{{held}}}) do e.insert{{name=i[1],count=i[2]}} end rcon.print(1)"
    ))
    .await?;
    Ok(())
}

const EVERY: &str = "local out={} for id,b in pairs(storage.goals) do for _,g in ipairs(b.list) do if g.status~='CANCELLED' then out[#out+1]={who=id,id=g.id,item=g.item,status=g.status,reason=g.reason,counts=g.counts_on,from=g.outside and g.outside.text,finite=g.outside and g.outside.finite,parts=g.outside and g.outside.parts,trace=g.trace,awaits=g.awaits,short=g.short_of,seen=g.seen_outside} end end end rcon.print(helpers.table_to_json({list=out}))";

async fn every(w: &World<'_>) -> R<Value> {
    w.server.lua_json(&format!("{PRE}{EVERY}")).await
}

/// `every`, once no goal says it is still looking through the base: till it is read, nothing is asked of the owner or said to be kept.
async fn every_once_read(w: &World<'_>) -> R<Value> {
    let mut v = every(w).await?;
    for _ in 0..30 {
        let looking = v["list"].as_array().is_some_and(|a| {
            a.iter().any(|g| {
                g["reason"]
                    .as_str()
                    .is_some_and(|r| r.contains("still looking"))
            })
        });
        if !looking {
            break;
        }
        tokio::time::sleep(Duration::from_secs(1)).await;
        v = every(w).await?;
    }
    Ok(v)
}

fn pick(v: &Value, who: u64, item: &str) -> Value {
    v["list"]
        .as_array()
        .and_then(|a| {
            a.iter()
                .find(|g| g["who"].as_u64() == Some(who) && g["item"] == item)
        })
        .cloned()
        .unwrap_or_default()
}

fn mentions(g: &Value, key: &str, what: &str) -> bool {
    match &g[key] {
        Value::Array(a) => a
            .iter()
            .any(|l| l.as_str().is_some_and(|l| l.contains(what))),
        v => v.as_str().is_some_and(|t| t.contains(what)),
    }
}

async fn maker_cancelled(w: &World<'_>) -> R<()> {
    fresh(w, 600, "").await?;
    w.lua(&format!(
        "{PRE}{PADS}pad.insert{{name='copper-cable',count=600}} rcon.print(1)"
    ))
    .await?;
    for (item, per_minute) in [("electronic-circuit", 30), ("inserter", 5)] {
        w.game
            .tool_ok("goal", json!({"item": item, "per_minute": per_minute}))
            .await?;
    }
    let before = every(w).await?;
    let maker = pick(&before, 0, "electronic-circuit")["id"]
        .as_str()
        .unwrap_or("?")
        .to_string();
    check!(
        "imports/maker",
        pick(&before, 0, "inserter")["counts"]["electronic-circuit"]["goal"] == maker.as_str(),
        "{before}"
    );
    w.game
        .tool_ok("goal", json!({"action": "cancel", "id": maker}))
        .await?;
    let mut v = every(w).await?;
    for _ in 0..30 {
        if mentions(
            &pick(&v, 0, "inserter"),
            "trace",
            "planned again: electronic-circuit",
        ) {
            break;
        }
        tokio::time::sleep(Duration::from_secs(1)).await;
        v = every(w).await?;
    }
    let user = pick(&v, 0, "inserter");
    let own = pick(&v, 0, "electronic-circuit");
    let said = told(w, "was cancelled").await?;
    check!(
        "imports/maker",
        mentions(&user, "trace", "planned again: electronic-circuit: goal")
            && said.len() == 1
            && (user["counts"]["electronic-circuit"]["goal"] == own["id"]
                || mentions(&user, "trace", "can't make its own")),
        "{v} told {said:?}"
    );
    println!("maker cancelled: {}", said.join(" | "));
    Ok(())
}

// A pile has one count: each engineer's parts first, then what nobody else counts on.
async fn one_pile(w: &World<'_>) -> R<()> {
    // Inserters aren't carried: two, six plates' worth, come out of the pile before any gear. (The gun's five magazines are: they
    // would come out of it too. No armor is: it isn't made of what the goal fetched.)
    let held = "{'assembling-machine-3',2},{'electronic-circuit',4},{'wooden-chest',4},{'medium-electric-pole',10},{'small-electric-pole',20},{'firearm-magazine',5}";
    fresh(w, 100, held).await?;
    ask_gears(w).await?;
    w.game
        .tool_ok("goal", json!({"item": "iron-stick", "per_minute": 10}))
        .await?;
    let v = every_once_read(w).await?;
    let (gears, sticks) = (pick(&v, 0, "iron-gear-wheel"), pick(&v, 0, "iron-stick"));
    let parts = gears["parts"]["iron-plate"].as_u64().unwrap_or(0);
    let count = gears["finite"].as_u64().unwrap_or(0);
    check!(
        "imports/parts",
        parts > 0
            && count > 0
            && count * 2 + parts <= 100
            && mentions(&gears, "from", "for its machines"),
        "the machines' plates come off the count: {v}"
    );
    check!(
        "imports/one-pile",
        sticks["status"] == "BLOCKED"
            && mentions(&sticks, "reason", "kept for the iron-gear-wheel goal"),
        "the second goal has nothing to spare: {v}"
    );
    let v = until(w, 150, |v| {
        v["list"].as_array().is_some_and(|a| {
            a.iter()
                .any(|g| g["item"] == "iron-gear-wheel" && g["status"] == "COMPLETE")
        })
    })
    .await?;
    let all = every(w).await?;
    check!(
        "imports/holds",
        pick(&all, 0, "iron-gear-wheel")["status"] == "COMPLETE",
        "the count is reached: {v} {all}"
    );
    // More arrives: the second goal is planned again on what's free.
    w.lua(&format!(
        "{PRE}{NO_ROUND}{PADS}pad.insert{{name='iron-plate',count=80}} rcon.print(1)"
    ))
    .await?;
    let mut all = every(w).await?;
    for _ in 0..30 {
        if pick(&all, 0, "iron-stick")["status"] != "BLOCKED" {
            break;
        }
        tokio::time::sleep(Duration::from_secs(1)).await;
        all = every(w).await?;
    }
    // (Planned again: under way or done. A goal that is gone, or cancelled, has no status here.)
    check!(
        "imports/more",
        matches!(
            pick(&all, 0, "iron-stick")["status"].as_str(),
            Some("ACTIVE" | "COMPLETE")
        ),
        "{all}"
    );
    Ok(())
}

// A goal added to feed another takes nothing ahead of it, whichever of the two is planned first.
async fn helper_yields(w: &World<'_>) -> R<()> {
    let held = "{'assembling-machine-3',2},{'electronic-circuit',4},{'wooden-chest',4},{'medium-electric-pole',20},{'small-electric-pole',40}";
    fresh(w, 100, held).await?;
    let add = |item: &str, tag: &str| {
        format!("{PRE}mod('goals').add(rec,'{item}',10,'PLAYER',nil,{tag}) rcon.print(1)")
    };
    w.lua(&add("iron-stick", "'supply:test'")).await?;
    w.lua(&add("iron-gear-wheel", "nil")).await?;
    let mut v = every(w).await?;
    let served = pick(&v, 0, "iron-gear-wheel");
    check!(
        "imports/served",
        served["status"] == "ACTIVE" && served["finite"].as_u64() > Some(0),
        "the goal served counts the pile past its helper's claim: {v}"
    );
    for _ in 0..30 {
        if pick(&v, 0, "iron-stick")["status"] == "BLOCKED" {
            break;
        }
        tokio::time::sleep(Duration::from_secs(1)).await;
        v = every(w).await?;
    }
    let early = pick(&v, 0, "iron-stick");
    check!(
        "imports/helper",
        early["status"] == "BLOCKED"
            && mentions(&early, "reason", "kept for the iron-gear-wheel goal"),
        "the helper planned first gives way and says whose it is: {v}"
    );
    println!("helper: {}", early["reason"].as_str().unwrap_or(""));
    // One added after the goal it feeds: only once the early one is gone (asked for again, the same goal stands).
    let id = early["id"].as_str().ok_or("the early helper has no id")?;
    w.game
        .tool_ok("goal", json!({"action": "cancel", "id": id}))
        .await?;
    let mut late = w
        .lua(&format!(
            "{PRE}local g=mod('goals').add(rec,'iron-stick',10,'PLAYER',nil,'supply:late') rcon.print(g.id..' '..g.status..' '..tostring(g.reason))"
        ))
        .await?;
    // (While the base is being read again it is refused with that as the reason, and says whose the pile is once it is read.)
    let new = late.split(' ').next().unwrap_or("").to_string();
    for _ in 0..30 {
        if !late.contains("still looking") {
            break;
        }
        tokio::time::sleep(Duration::from_secs(1)).await;
        late = w
            .lua(&format!(
                "{PRE}for _,g in ipairs(storage.goals[0].list) do if g.item=='iron-stick' and g.status~='CANCELLED' then rcon.print(g.id..' '..g.status..' '..tostring(g.reason)) end end"
            ))
            .await?;
    }
    check!(
        "imports/helper-late",
        !late.starts_with(&format!("{id} "))
            && late.starts_with(&format!("{new} BLOCKED "))
            && late.contains("kept for the iron-gear-wheel goal"),
        "a new one added later is refused at once: {late}"
    );
    Ok(())
}

// Two players' engineers on one pad: each asked once, and the pile is counted once between them.
async fn two_players(w: &World<'_>) -> R<()> {
    w.server
        .raw("imports", "test_pair", json!({"owner": 9}))
        .await?;
    w.lua(&format!("{PRE}{SET}false}} rcon.print(1)")).await?;
    let other = w.server.game("imports");
    other
        .test_engineer(9, 21, Some("Other"), Some((0.0, 0.0)))
        .await?;
    fresh(w, 0, "").await?;
    w.lua(&format!(
        "{PRE}local o=storage.engineers[21] o.adopted=true for _,x in ipairs({{rec,o}}) do for _,i in ipairs({{{{'assembling-machine-3',1}},{{'electronic-circuit',2}},{{'wooden-chest',2}},{{'medium-electric-pole',10}},{{'small-electric-pole',20}}}}) do x.entity.insert{{name=i[1],count=i[2]}} end end if o.entity.surface~=s then o.entity.teleport(s.find_non_colliding_position('character',{{e.position.x,e.position.y+3}},20,0.5),s) end \
         mod('goals').add(rec,'iron-gear-wheel',10,'PLAYER') mod('goals').add(o,'iron-gear-wheel',10,'PLAYER') {PADS}pad.insert{{name='iron-plate',count=60}} rcon.print(1)"
    ))
    .await?;
    // (An engineer has no log until it has said something.)
    let count = format!(
        "{PRE}local o={{}} for _,id in ipairs({{0,21}}) do local n=0 for _,l in ipairs(mod('autopilot').log(storage.engineers[id],0) or {{}}) do if l.text:find('may I take it',1,true) then n=n+1 end end o[#o+1]=n end rcon.print(o[1]..' '..o[2])"
    );
    let mut asked = w.lua(&count).await?;
    for _ in 0..60 {
        if !asked.split_whitespace().any(|n| n == "0") {
            break;
        }
        tokio::time::sleep(Duration::from_secs(1)).await;
        asked = w.lua(&count).await?;
    }
    // Two more rounds of the watch: asked once, not once a round.
    let tick = "rcon.print(game.tick)";
    let from: u64 = w
        .lua(tick)
        .await?
        .trim()
        .parse()
        .map_err(|e| format!("{e}"))?;
    while w.lua(tick).await?.trim().parse().unwrap_or(u64::MAX) < from + 700 {
        tokio::time::sleep(Duration::from_secs(1)).await;
    }
    asked = w.lua(&count).await?;
    let v = every(w).await?;
    check!(
        "imports/asked",
        asked.trim() == "1 1",
        "each engineer asks its own player once: {asked} {v}"
    );
    w.lua(&format!("{PRE}{SET}true}} rcon.print(1)")).await?;
    let mut v = every(w).await?;
    for _ in 0..30 {
        let done = |g: &Value| mentions(g, "from", "from elsewhere");
        if done(&pick(&v, 0, "iron-gear-wheel")) && done(&pick(&v, 21, "iron-gear-wheel")) {
            break;
        }
        tokio::time::sleep(Duration::from_secs(1)).await;
        v = every(w).await?;
    }
    let (a, b) = (
        pick(&v, 0, "iron-gear-wheel"),
        pick(&v, 21, "iron-gear-wheel"),
    );
    // (A goal with nothing to spare takes none, its parts neither.)
    let counted = |g: &Value| {
        g["finite"].as_u64().map_or(0, |n| {
            n * 2 + g["parts"]["iron-plate"].as_u64().unwrap_or(0)
        })
    };
    check!(
        "imports/two",
        counted(&a) + counted(&b) <= 60
            && (mentions(&a, "from", "for other goals") || mentions(&b, "from", "for other goals")),
        "no plate counted twice: {v}"
    );
    Ok(())
}

// A pad inserters unload gives only what is above what it asks for.
async fn busy_pad(w: &World<'_>) -> R<()> {
    fresh(w, 100, "").await?;
    let look =
        format!("{PRE}{PADS}local have=mod('outside').have(rec,'iron-plate') rcon.print(have)");
    w.lua(&format!(
        "{PRE}{PADS}local q=pad.get_logistic_point(defines.logistic_member_index.cargo_landing_pad_requester) local sec=q.sections[1] or q.add_section() sec.set_slot(1,{{value={{type='item',name='iron-plate',quality='normal'}},min=70,import_from='nauvis'}}) rcon.print(1)"
    ))
    .await?;
    let free = w.lua(&look).await?;
    w.lua(&format!(
        "{PRE}{PADS}local box=pad.bounding_box local at={{math.floor(box.left_top.x)-0.5,math.floor(pad.position.y)+0.5}} local arm=s.create_entity{{name='inserter',position=at,direction=defines.direction.east,force=f}} assert(arm,'arm') local p=arm.pickup_position assert(p.x>=box.left_top.x and p.x<=box.right_bottom.x,'the arm picks off the pad: '..p.x) rcon.print(1)"
    ))
    .await?;
    // (What unloads a pad is kept for 300 ticks, base_supply_pads: counted in ticks, a busy PC had not run them in two seconds.)
    wait_ticks(w.server, 330).await?;
    let busy = w.lua(&look).await?;
    check!(
        "imports/busy",
        free == "100" && busy == "30",
        "all of it, then what's above the 70 asked for: {free} then {busy}; {}",
        w.lua(&format!(
            "{PRE}{PADS}local a=mod('feeders').taking(pad,pad.force) local o={{tick=game.tick,arms=#a,kept=storage.pads and storage.pads.arms,held=e.get_item_count('iron-plate'),pad=pad.get_item_count('iron-plate'),near={{}}}} \
             for _,i in ipairs(s.find_entities_filtered{{type='inserter',position=pad.position,radius=9}}) do o.near[#o.near+1]={{i.position,i.pickup_position,i.force.name}} end \
             local q=pad.get_logistic_point(defines.logistic_member_index.cargo_landing_pad_requester) o.enabled=q.enabled o.filters=q.filters o.box=pad.bounding_box rcon.print(serpent.line(o))"
        ))
        .await?
    );
    Ok(())
}

// Fulgora's stone furnace has nothing to burn: the goal waits for fuel, goes on once it's in the pad, and feeds from it.
async fn fuel(server: &Server) -> R<()> {
    let w = start_planet(server, "fulgora", None).await?;
    w.lua(&format!(
        "{PRE}{SET}true}} rec.adopted=true game.speed=10 rcon.print(1)"
    ))
    .await?;
    hand_over(&w).await?;
    w.game
        .tool_ok("goal", json!({"item": "stone-brick", "per_minute": 10}))
        .await?;
    let v = every_once_read(&w).await?;
    let goal = pick(&v, 0, "stone-brick");
    let asked = goal["awaits"][0].as_str().unwrap_or("").to_string();
    check!(
        "imports/fuel-blocked",
        goal["status"] == "BLOCKED" && !asked.is_empty() && mentions(&goal, "reason", "fuel"),
        "{v}"
    );
    w.lua(&format!(
        "{PRE}{PAD}pad.insert{{name='{asked}',count=100}} for _,i in ipairs({{{{'stone',200}},{{'stone-furnace',4}},{{'burner-inserter',10}},{{'wooden-chest',8}}}}) do e.insert{{name=i[1],count=i[2]}} end rcon.print(1)"
    ))
    .await?;
    let state = format!(
        "{PRE}{PADS}local o={{status=tostring(rec.auto and rec.auto.status),job=tostring(rec.job and rec.job.describe),wait=(function() for _,g in ipairs(storage.goals[0].list) do if g.status~='CANCELLED' then return g.status..' '..tostring(g.waiting and mod('words.init').say(g.waiting.text))..' '..tostring(g.reason) end end end)(),pad=pad.get_item_count('{asked}'),held=e.get_item_count('{asked}'),furnaces={{}}}} for _,x in pairs(s.find_entities_filtered{{type='furnace',force=f}}) do o.furnaces[#o.furnaces+1]={{fuel=x.get_fuel_inventory().get_item_count('{asked}'),done=x.products_finished}} end rcon.print(helpers.table_to_json(o))"
    );
    let mut now = server.lua_json(&state).await?;
    for _ in 0..150 {
        if now["furnaces"]
            .as_array()
            .is_some_and(|a| a.iter().any(|x| x["done"].as_u64() > Some(0)))
        {
            break;
        }
        tokio::time::sleep(Duration::from_secs(1)).await;
        now = server.lua_json(&state).await?;
    }
    let v = every_once_read(&w).await?;
    println!("fuel from the pad ({asked}): {now}");
    check!(
        "imports/fuel",
        pick(&v, 0, "stone-brick")["status"] != "BLOCKED"
            && now["pad"].as_u64() < Some(100)
            && now["furnaces"]
                .as_array()
                .is_some_and(|a| a.iter().any(|x| x["done"].as_u64() > Some(0))),
        "it goes on and its furnace burns what came: {now} {v}"
    );
    Ok(())
}

// Coal handed over before the goal is asked for, no pad and no delivery: nothing says it came, so the first reply asks
// for it, and the goal goes on at the next check.
async fn hand_over(w: &World<'_>) -> R<()> {
    w.lua(&format!(
        "{PRE}e.insert{{name='coal',count=50}} rcon.print(1)"
    ))
    .await?;
    w.game
        .tool_ok("goal", json!({"item": "stone-brick", "per_minute": 10}))
        .await?;
    let first = pick(&every(w).await?, 0, "stone-brick");
    let mut v = every(w).await?;
    for _ in 0..30 {
        if pick(&v, 0, "stone-brick")["status"] == "ACTIVE" {
            break;
        }
        tokio::time::sleep(Duration::from_secs(1)).await;
        v = every(w).await?;
    }
    let after = pick(&v, 0, "stone-brick");
    println!(
        "fuel handed over first: {} then {}",
        first["status"], after["status"]
    );
    check!(
        "imports/handed",
        after["status"] == "ACTIVE" && mentions(&after, "from", "coal"),
        "it counts the coal it was handed: first {first} then {v}"
    );
    w.lua(&format!(
        "{PRE}for _,g in ipairs(storage.goals[0].list) do g.status='CANCELLED' end mod('jobs').cancel(rec) rec.auto=nil e.remove_item{{name='coal',count=1000}} rcon.print(1)"
    ))
    .await?;
    Ok(())
}

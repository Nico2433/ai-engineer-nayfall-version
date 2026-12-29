//! Scenes that play what was only read in the code about mending (`.local/clean-030/repair-build-0-1.md`). They print what came
//! out, tab-separated after `read`, and fail only when a scene can't be made.
use super::*;

/// One engineer's own turret low with rounds in the pack, damaged wall noted with a pack held, and a chest it built to restock from,
/// the engineer standing at (0, `y`).
fn own_things(id: u32, y: i32) -> String {
    format!(
        "do local r=storage.engineers[{id}] local e=r.entity local s=e.surface r.memory=nil r.defense={{kit_on=true}} e.clear_items_inside() e.teleport({{0,{y}}}) \
         e.insert{{name='firearm-magazine',count=100}} e.insert{{name='repair-pack',count=5}} \
         local t=s.create_entity{{name='gun-turret',position={{14,{y}}},force=e.force}} mod('core.built').add(r,t) t.insert{{name='firearm-magazine',count=1}} \
         local w=s.create_entity{{name='stone-wall',position={{-14.5,{y}.5}},force=e.force}} w.health=10 mod('guard_places').damaged(w) \
         local c=s.create_entity{{name='steel-chest',position={{0.5,{y}+30.5}},force=e.force}} c.insert{{name='rocket-turret',count=10}} c.insert{{name='bioflux',count=50}} \
         mod('core.built').add(r,c) end "
    )
}

const CLEAR: &str = "local s=game.surfaces[1] for _,id in ipairs(mod('util').engineer_order()) do mod('jobs').cancel(storage.engineers[id]) end \
    for _,x in pairs(s.find_entities_filtered{force='player'}) do if x.valid and x.type~='character' then x.destroy() end end storage.guard=nil ";

/// A paused game, run to the tick after the next pass of the turrets' clock (every 150 ticks, at (tick + 5) % 150 == 0).
async fn slot(server: &Server) -> R<()> {
    modl(server, "local t=game.tick while (t+5)%150~=0 do t=t+1 end game.ticks_to_run=t+1-game.tick rcon.print(1)").await?;
    server
        .until_every(
            "a pass of the turrets' clock",
            30.0,
            Duration::from_millis(50),
            async || {
                let left = modl(server, "rcon.print(game.ticks_to_run)").await?;
                Ok((left.trim() == "0").then_some(()))
            },
        )
        .await
}

/// Eight passes of the turrets' clock, run as the game runs them, and the job each engineer of `ids` has right after each.
async fn passes(server: &Server, ids: &[u32]) -> R<Vec<String>> {
    let mut lines = Vec::new();
    let jobs: String = ids
        .iter()
        .map(|id| {
            format!(
                "do local j=storage.engineers[{id}].job out[#out+1]=j and (j.kind..'/'..tostring(j.defense)) or 'none' end "
            )
        })
        .collect();
    for pass in 1..=8 {
        slot(server).await?;
        let got = modl(
            server,
            &format!("local out={{}} {jobs} rcon.print(table.concat(out,'\\t'))"),
        )
        .await?;
        lines.push(format!("{pass}\t{}", got.trim()));
    }
    Ok(lines)
}

/// What the passes left when the three shared one function: the turrets first, mending next, the kit when both are done.
const ONE: [&str; 8] = [
    "steps/upkeep",
    "repair/repair",
    "repair/repair",
    "none",
    "steps/kit",
    "none",
    "none",
    "none",
];
const TWO: [&str; 8] = [
    "steps/upkeep\tsteps/upkeep",
    "repair/repair\tnone",
    "repair/repair\tsteps/kit",
    "repair/repair\tnone",
    "repair/repair\tnone",
    "repair/repair\tnone",
    "none\tnone",
    "steps/kit\tnone",
];

fn numbered(want: [&str; 8]) -> Vec<String> {
    (1..).zip(want).map(|(n, w)| format!("{n}\t{w}")).collect()
}

/// The order of the turrets' upkeep, mending and the kit in one pass of their clock, with one engineer and with two.
pub(super) async fn mend_order(server: &Server) -> R<()> {
    let _feed = kitnext::world(server).await?;
    modl(server, "game.speed=1 game.tick_paused=true rcon.print(1)").await?;
    modl(
        server,
        &format!("{CLEAR} {} rcon.print(1)", own_things(0, 0)),
    )
    .await?;
    let one = passes(server, &[0]).await?;
    for l in &one {
        println!("read\tmendorder\t{l}");
    }
    server
        .game("mendorder")
        .test_engineer(1, 1, Some("Second"), Some((0.0, -60.0)))
        .await?;
    modl(
        server,
        &format!(
            "{CLEAR} {} {} rcon.print(1)",
            own_things(0, 0),
            own_things(1, -60)
        ),
    )
    .await?;
    let two = passes(server, &[0, 1]).await?;
    for l in &two {
        println!("read\tmendorder\ttwo\t{l}");
    }
    check_eq!("defense/mendorder", one, numbered(ONE), "one engineer");
    check_eq!("defense/mendorder", two, numbered(TWO), "two engineers");
    modl(server, "game.tick_paused=false rcon.print(1)").await?;
    Ok(())
}

/// `rec`, `e`, `s`, `P`, `put` (an entity of its force), `made` (one it built), `said` (its chat lines with `word`).
const AT: &str = "local rec=storage.engineers[0] local e=rec.entity local s=e.surface local P=mod('guard_places') \
    local function put(name,x,y) return s.create_entity{name=name,position={x,y},force=e.force} end \
    local function made(name,x,y) local m=put(name,x,y) mod('core.built').add(rec,m) return m end \
    local function said(word) local out={} for _,l in ipairs(storage.chat_log and storage.chat_log[rec.id] or {}) do \
    if l.text:find(word,1,true) then out[#out+1]=l.text end end return out end ";

/// A player types `t` to the engineer.
const SAY: &str = "local function say(t) mod('bridge_chat').player_says({index=0,name='Owner',force=game.forces.player,surface=s,valid=true,connected=true,print=function() end},t) end ";

pub(super) async fn ask(server: &Server, code: &str) -> R<Value> {
    modj(server, &format!("{AT} {SAY} {code}")).await
}

/// Nothing of anybody's, the engineer's state new and empty-handed at the middle.
pub(super) async fn fresh(server: &Server, code: &str) -> R<()> {
    modl(server, &format!(
        "{CLEAR} {AT} for _,x in pairs(s.find_entities_filtered{{force='enemy'}}) do x.destroy() end \
         rec.memory,rec.built,rec.corpses,rec.corpse=nil,nil,nil,nil mod('crafts').resume(rec) mod('stopped').let_go(rec) rec.defense={{kit_on=false}} storage.keep_busy={{}} e.clear_items_inside() e.teleport({{0,0}}) storage.chat_log={{}} {code} rcon.print(1)"
    ))
    .await?;
    Ok(())
}

pub(super) fn read(case: &str, what: &str, got: &Value) {
    println!("read\t{case}\t{what}\t{got}");
}

/// Ten packs in a chest it built itself, none in a given chest, none craftable.
pub(super) async fn own_pack(server: &Server) -> R<()> {
    let case = "ownpack";
    let _feed = kitnext::world(server).await?;
    fresh(server, "e.force.recipes['repair-pack'].enabled=false local c=made('steel-chest',-5.5,0.5) c.insert{name='repair-pack',count=10} storage.t_chest=c \
        local w=put('stone-wall',6.5,0.5) w.health=10 storage.t_wall=w P.damaged(w)").await?;
    let now = "local w=storage.t_wall local given=false for _,c in ipairs(mod('jobs').allowed_chests(rec,nil,nil,true)) do if c==storage.t_chest then given=true end end \
        rcon.print(helpers.table_to_json({health=w.health,max=w.max_health,chest=storage.t_chest.get_item_count('repair-pack'),held=e.get_item_count('repair-pack'),given=given, \
        listed=P.damaged_unit(rec,w.unit_number),job=rec.job and rec.job.describe,last=rec.defense.last_repair,said=said('repair')}))";
    let before = ask(server, now).await?;
    check!(
        "defense/ownpack",
        before["chest"] == 10 && before["listed"] == true && before["held"] == 0,
        "the scene: {before}"
    );
    read(case, "before", &before);
    wait_ticks(server, 900).await?;
    read(case, "after 15 s", &ask(server, now).await?);
    Ok(())
}

/// What the damage, death and after-death events are filtered by.
pub(super) const FILTERS: &str = "local f,d=script.get_event_filter,defines.events \
    rcon.print(serpent.line({f(d.on_entity_damaged),f(d.on_entity_died),f(d.on_post_entity_died)},{comment=false}))";

/// A loader a mod lets be built (the base game's is hidden, with no item that can be had).
pub(super) fn loader_fixture_mod() -> (String, Vec<(String, String)>) {
    let info = r#"{"name":"types-fixture","version":"0.0.1","title":"a loader that can be built","author":"test","factorio_version":"2.1","dependencies":["base"]}"#;
    let data = r#"local loader = table.deepcopy(data.raw.loader.loader)
loader.name, loader.hidden, loader.minable = "aie-loader", false, {mining_time = 0.1, result = "aie-loader"}
loader.flags = {"placeable-neutral", "player-creation"}
data:extend{loader, {type = "item", name = "aie-loader", icon = "__base__/graphics/icons/loader.png", stack_size = 50, place_result = "aie-loader"}}
"#;
    (
        "types-fixture".to_string(),
        vec![
            ("info.json".to_string(), info.to_string()),
            ("data.lua".to_string(), data.to_string()),
        ],
    )
}

/// A rocket silo, a logistic chest, a tank, a fusion reactor, a mod's loader and (to show the bite is heard) a wall of its own, each
/// bitten by a biter, packs held.
pub(super) async fn bitten_silo(server: &Server) -> R<()> {
    let case = "bittensilo";
    let _feed = kitnext::world(server).await?;
    let mut left = Vec::new();
    for (name, x) in [
        ("stone-wall", 8),
        ("rocket-silo", 14),
        ("storage-chest", 8),
        ("storage-tank", 8),
        ("fusion-reactor", 8),
        ("aie-loader", 8),
    ] {
        fresh(server, &format!(
            "e.insert{{name='repair-pack',count=5}} local t=put('{name}',{x}.5,0.5) storage.t_wall=t local b=s.create_entity{{name='small-biter',position=s.find_non_colliding_position('small-biter',{{{x},12}},10,0.5),force='enemy'}} \
             b.commandable.set_command{{type=defines.command.attack,target=t,distraction=defines.distraction.none}} storage.t_biter=b"
        ))
        .await?;
        server
            .until_every("defense/bittensilo", 60.0, Duration::from_millis(100), async || {
                let hurt = modl(server, "local t=storage.t_wall if t.health<t.max_health then storage.t_biter.destroy() rcon.print(1) end").await?;
                Ok((hurt.trim() == "1").then_some(()))
            })
            .await?;
        let now = "local t=storage.t_wall rcon.print(helpers.table_to_json({health=t.health,max=t.max_health,listed=P.damaged_unit(rec,t.unit_number)}))";
        read(case, name, &ask(server, now).await?);
        wait_ticks(server, 900).await?;
        let later = ask(server, now).await?;
        read(case, &format!("{name}, 15 s later"), &later);
        if later["health"] != later["max"] || later["listed"] != false {
            left.push(format!("{name}: {later}"));
        }
    }
    check!(
        "defense/bittensilo",
        left.is_empty(),
        "a bite on each is mended: {left:?}"
    );
    Ok(())
}

/// Three walls hurt, packs held; `ask` tells how they stand.
const WALLS: &str = "e.insert{name='repair-pack',count=10} storage.walls={} for i,p in ipairs({{10.5,0.5},{-10.5,0.5},{0.5,12.5}}) do \
    local w=put('stone-wall',p[1],p[2]) w.health=10 storage.walls[i]=w P.damaged(w) end";
const STAND: &str = "local h,n={},0 for i,w in ipairs(storage.walls) do h[i]=math.floor(w.health) if P.damaged_unit(rec,w.unit_number) then n=n+1 end end \
    rcon.print(helpers.table_to_json({health=h,listed=n,job=rec.job and rec.job.kind,crafts=mod('crafts').held(rec)~=nil,still=mod('stopped').holds(rec,'mending')}))";

/// (name, what stops it, what lets go of it, whether it holds mending). The autopilot is on only for the call that reads it.
const SAID: &str = "say('carry on')";
const STOPS: [(&str, &str, &str, bool); 6] = [
    ("chat stop", "say('stop')", SAID, true),
    (
        "chat stop, let go by Autopilot",
        "say('stop')",
        "mod('bridge_chat').switch_busy(rec.id,true) mod('bridge_chat').switch_busy(rec.id,false)",
        true,
    ),
    (
        "tool stop, autopilot off",
        "mod('tools').run(rec.id,'stop',{})",
        SAID,
        true,
    ),
    (
        "tool stop, autopilot on",
        "storage.keep_busy={[rec.id]=true} mod('tools').run(rec.id,'stop',{}) storage.keep_busy={}",
        SAID,
        false,
    ),
    ("stop crafting", "mod('crafts').stop(rec)", SAID, false),
    // (A new chat is no Stop, also with a corpse on record, which it does hold the engineer back from.)
    (
        "a new chat, a death on record",
        "local c=s.create_entity{name='character-corpse',position={30,30}} rec.corpses={{entity=c,position={x=30,y=30},surface=s.name,tick=game.tick,items=0,gear={}}} \
         mod('bridge_chat').clear({index=0,print=function() end},rec.id)",
        SAID,
        false,
    ),
];

/// Whether the walls left are all still listed and damaged (the first was whole before the Stop).
fn kept(got: &Value) -> bool {
    got["listed"] == 2 && got["job"].is_null() && got["health"][2] == 10
}

fn whole(got: &Value) -> bool {
    got["listed"] == 0 && got["health"] == serde_json::json!([350, 350, 350])
}

/// Each of `STOPS` in the middle of the second wall, then what lets go; and a moment before the job starts. A Stop that holds keeps
/// the walls left on the list, damaged, until it is let go; no other forgets them either.
pub(super) async fn stop_mend(server: &Server) -> R<()> {
    let case = "stopmend";
    let _feed = kitnext::world(server).await?;
    for (how, stop, go, holds) in STOPS {
        fresh(server, WALLS).await?;
        modl(server, "game.speed=1 rcon.print(1)").await?;
        server
            .until_every("defense/stopmend", 120.0, Duration::from_millis(50), async || {
                let got = modl(server, &format!(
                    "{AT} {SAY} local j=rec.job if j and j.kind=='repair' and j.fixed==1 and j.queue[1] and j.queue[1].health>40 then {stop} rcon.print(1) end"
                ))
                .await?;
                Ok((got.trim() == "1").then_some(()))
            })
            .await?;
        modl(server, "game.speed=5 rcon.print(1)").await?;
        read(case, &format!("{how}: at it"), &ask(server, STAND).await?);
        wait_ticks(server, 1800).await?;
        let later = ask(server, STAND).await?;
        read(case, &format!("{how}: 30 s later"), &later);
        check!(
            "defense/stopmend",
            if holds { kept(&later) } else { whole(&later) },
            "{how}: 30 s after it: {later}"
        );
        let told = modl(
            server,
            &format!("{AT} rcon.print(mod('tools').run(rec.id,'observe',{{}}).engineer.held or 'nothing')"),
        )
        .await?;
        read(
            case,
            &format!("{how}: observe's held"),
            &Value::from(told.trim()),
        );
        check!(
            "defense/stopmend",
            told.contains("mending what is damaged") == holds,
            "{how}: observe says mending is held, and only then: {told}"
        );
        ask(server, &format!("{go} rcon.print(1)")).await?;
        wait_ticks(server, 1800).await?;
        let after = ask(server, STAND).await?;
        read(case, &format!("{how}: 30 s after it was let go"), &after);
        check!(
            "defense/stopmend",
            whole(&after),
            "{how}: let go, all three are mended: {after}"
        );
        // Before it starts: no job to end.
        modl(server, "game.tick_paused=true rcon.print(1)").await?;
        fresh(server, &format!("{WALLS} {SAY} {stop}")).await?;
        read(
            case,
            &format!("{how}: before the job"),
            &ask(server, STAND).await?,
        );
        for pass in 1..=2 {
            slot(server).await?;
            let got = ask(server, STAND).await?;
            read(case, &format!("{how}: pass {pass} after it"), &got);
            check!(
                "defense/stopmend",
                got["listed"].as_i64() >= Some(2) && (got["job"] == "repair") != holds,
                "{how}: a Stop before the job, pass {pass}: {got}"
            );
        }
        modl(server, "game.tick_paused=false rcon.print(1)").await?;
    }
    Ok(())
}

/// The works have lost a chest the robots have in their network: asking whether ammo waits changes nothing, putting back leaves it
/// to them.
pub(super) async fn robots_ask(server: &Server) -> R<()> {
    let case = "robotsask";
    let _feed = kitnext::world(server).await?;
    fresh(server, "local port=put('roboport',10,10) put('substation',14,10) put('electric-energy-interface',16,10) \
        port.get_inventory(defines.inventory.roboport_robot).insert{name='construction-robot',count=5} put('storage-chest',6.5,10.5).insert{name='wooden-chest',count=1} \
        local works={works=true,status='BUILT',owner=rec.id,surface=s.name,parts={}} local st=mod('autopilot_core').state(rec) st.works=works rec.built={} \
        local m=made('wooden-chest',0.5,0.5) mod('parts').bind(rec.id,works,m) storage.t_at=m.position mod('parts').died(m) m.destroy()").await?;
    wait_ticks(server, 180).await?;
    let got = ask(server, "local U=mod('autopilot_upkeep') local function now() local w=rec.auto.works return {ghosts=#s.find_entities_filtered{type='entity-ghost',position=storage.t_at}, \
        said=#said('robot'),robots=w.robots~=nil,lost=#mod('parts').lost(w),job=rec.job and rec.job.kind} end \
        local out={before=now()} storage.keep_busy={[rec.id]=true} out.answer=U.ammo_waits(rec) out.after=now() mod('autopilot_rebuild').rebuild(rec,{}) out.left=now() storage.keep_busy={} rcon.print(helpers.table_to_json(out))").await?;
    check!(
        "defense/robotsask",
        got["before"]["lost"] == 1 && got["before"]["ghosts"] == 0,
        "the scene: {got}"
    );
    read(case, "before", &got["before"]);
    read(case, "ammo_waits answered", &got["answer"]);
    read(case, "after", &got["after"]);
    read(case, "after putting back", &got["left"]);
    check!(
        "defense/robotsask",
        got["after"]["ghosts"] == 0 && got["after"]["said"] == 0 && got["after"]["robots"] == false,
        "a question changes nothing and tells nobody: {got}"
    );
    check!(
        "defense/robotsask",
        got["left"]["ghosts"] == 1 && got["left"]["said"] == 1 && got["left"]["robots"] == true,
        "putting back leaves it to them: one ghost, said once: {got}"
    );
    Ok(())
}

/// Autopilot off, a belt of its works lost, better rounds to be made from what it holds. (The best armor is worn, or the plates
/// go into armor first.)
pub(super) async fn ammo_back(server: &Server) -> R<()> {
    let case = "ammoback";
    let _feed = kitnext::world(server).await?;
    fresh(server, "local works={works=true,status='BUILT',owner=rec.id,surface=s.name,parts={}} mod('autopilot_core').state(rec).works=works rec.built={} \
        local m=made('transport-belt',0.5,8.5) mod('parts').bind(rec.id,works,m) mod('parts').died(m) m.destroy() \
        local t=made('gun-turret',4,0) t.insert{name='firearm-magazine',count=20} storage.t_turret=t \
        e.get_inventory(defines.inventory.character_armor).insert{name='mech-armor'} \
        for _,i in ipairs({{'iron-plate',200},{'copper-plate',200},{'steel-plate',50},{'firearm-magazine',100}}) do e.insert{name=i[1],count=i[2]} end").await?;
    let now = "local inv=storage.t_turret.get_inventory(defines.inventory.turret_ammo)[1] local queue={} for _,q in ipairs(e.crafting_queue or {}) do queue[#queue+1]=q.recipe end \
        local U=mod('autopilot_upkeep') rcon.print(helpers.table_to_json({turret=inv.valid_for_read and inv.name,piercing=e.get_item_count('piercing-rounds-magazine'),queue=queue, \
        lost=#mod('parts').lost(rec.auto.works),asked=U.ammo_waits(rec) or 'nothing',noted=rec.auto.ammo_waits or 'nothing',job=rec.job and rec.job.describe}))";
    let before = ask(server, now).await?;
    check!(
        "defense/ammoback",
        before["lost"] == 1,
        "the scene: {before}"
    );
    read(case, "before", &before);
    wait_ticks(server, 2400).await?;
    read(case, "after 40 s", &ask(server, now).await?);
    Ok(())
}

/// Keep-busy on, a part of its works lost that it leaves alone, better rounds to be made from what it holds: with a belt given up on
/// after three tries, or lying where a worm makes it deadly, they are made. With a steel chest where biters only roam, they wait.
pub(super) async fn owed_left(server: &Server) -> R<()> {
    let case = "owedleft";
    let _feed = kitnext::world(server).await?;
    let mut held = Vec::new();
    for (how, y, then) in [
        (
            "given up",
            8,
            "st.fails={['part:'..mod('parts').tile_key(at)]=3}",
        ),
        (
            "deadly",
            60,
            "local w=s.create_entity{name='big-worm-turret',position={0.5,95.5},force='enemy'} w.disabled_by_script=true",
        ),
    ] {
        fresh(server, &format!(
            "mod('crafts').stop(rec) mod('crafts').resume(rec) e.clear_items_inside() local works={{works=true,status='BUILT',owner=rec.id,surface=s.name,parts={{}}}} local st=mod('autopilot_core').state(rec) st.works=works rec.built={{}} \
             local m=made('transport-belt',0.5,{y}.5) mod('parts').bind(rec.id,works,m) local at=m.position mod('parts').died(m) m.destroy() {then} \
             local t=made('gun-turret',4,0) t.insert{{name='firearm-magazine',count=20}} \
             e.get_inventory(defines.inventory.character_armor).insert{{name='mech-armor'}} \
             storage.keep_busy={{[rec.id]=true}}"
        ))
        .await?;
        // (The materials come once it has noted what waits: that is every 5 s, and a craft already queued goes on.)
        wait_ticks(server, 600).await?;
        modl(server, "local e=storage.engineers[0].entity for _,i in ipairs({{'iron-plate',200},{'copper-plate',200},{'steel-plate',50},{'firearm-magazine',100}}) do e.insert{name=i[1],count=i[2]} end rcon.print(1)").await?;
        wait_ticks(server, 2400).await?;
        let after = ask(server, "local U=mod('autopilot_upkeep') local queue=0 for _,q in ipairs(e.crafting_queue or {}) do if q.recipe=='piercing-rounds-magazine' then queue=queue+q.count end end \
            local t=s.find_entities_filtered{name='gun-turret'}[1] local inv=t.get_inventory(defines.inventory.turret_ammo)[1] \
            rcon.print(helpers.table_to_json({piercing=queue+e.get_item_count('piercing-rounds-magazine')+((inv.valid_for_read and inv.name=='piercing-rounds-magazine') and inv.count or 0), \
            lost=#mod('parts').lost(rec.auto.works),asked=U.ammo_waits(rec) or 'nothing',job=rec.job and rec.job.describe}))").await?;
        read(case, &format!("{how}: after 40 s"), &after);
        if after["lost"] != 1 || after["piercing"].as_i64().unwrap_or(0) == 0 {
            held.push(format!("{how}: {after}"));
        }
        modl(server, "storage.keep_busy={} for _,w in pairs(game.surfaces[1].find_entities_filtered{force='enemy'}) do w.destroy() end rcon.print(1)").await?;
    }
    // Biters that only roam leave again: the part still counts as owed, so its steel isn't made into rounds meanwhile.
    fresh(server, "mod('crafts').stop(rec) mod('crafts').resume(rec) e.clear_items_inside() local works={works=true,status='BUILT',owner=rec.id,surface=s.name,parts={}} local st=mod('autopilot_core').state(rec) st.works=works rec.built={} \
        s.request_to_generate_chunks({0,128},1) s.force_generate_chunk_requests() local m=made('steel-chest',0.5,120.5) mod('parts').bind(rec.id,works,m) mod('parts').died(m) m.destroy() \
        for i=1,12 do local u=s.create_entity{name='medium-biter',position={i-6,130},force='enemy'} u.disabled_by_script=true end \
        local t=made('gun-turret',4,0) t.insert{name='firearm-magazine',count=20} \
        e.get_inventory(defines.inventory.character_armor).insert{name='mech-armor'} storage.keep_busy={[rec.id]=true}").await?;
    wait_ticks(server, 600).await?;
    modl(server, "local e=storage.engineers[0].entity for _,i in ipairs({{'iron-plate',200},{'copper-plate',200},{'steel-plate',50},{'firearm-magazine',100}}) do e.insert{name=i[1],count=i[2]} end rcon.print(1)").await?;
    wait_ticks(server, 2400).await?;
    let now = "local queue=0 for _,q in ipairs(e.crafting_queue or {}) do if q.recipe=='piercing-rounds-magazine' then queue=queue+q.count end end \
        local inv=s.find_entities_filtered{name='gun-turret'}[1].get_inventory(defines.inventory.turret_ammo)[1] \
        rcon.print(helpers.table_to_json({piercing=queue+e.get_item_count('piercing-rounds-magazine')+((inv.valid_for_read and inv.name=='piercing-rounds-magazine') and inv.count or 0),steel=e.get_item_count('steel-plate'),lost=#mod('parts').lost(rec.auto.works),job=rec.job and rec.job.describe}))";
    let roams = ask(server, now).await?;
    read(case, "roamed: after 40 s", &roams);
    modl(server, "for _,w in pairs(game.surfaces[1].find_entities_filtered{force='enemy'}) do w.destroy() end rcon.print(1)").await?;
    let back = server
        .until_every(
            "defense/owedleft",
            45.0,
            Duration::from_millis(500),
            async || Ok((ask(server, now).await?["lost"] == 0).then_some(())),
        )
        .await;
    read(case, "roamed: once they are gone", &ask(server, now).await?);
    if roams["piercing"] != 0 || roams["lost"] != 1 || back.is_err() {
        held.push(format!("roamed: {roams}, back: {back:?}"));
    }
    modl(server, "storage.keep_busy={} rcon.print(1)").await?;
    check!(
        "defense/owedleft",
        held.is_empty(),
        "what is left alone holds up no better rounds: {held:?}"
    );
    Ok(())
}

/// Every question about the robots, in one command, with a ghost left to them, a part nobody has asked about and a turret of a
/// guarded place down: nothing in `storage`, no ghost and no line in the chat is different after it.
pub(super) async fn ask_only(server: &Server) -> R<()> {
    let case = "askonly";
    let _feed = kitnext::world(server).await?;
    fresh(server, "local port=put('roboport',10,10) put('substation',14,10) put('electric-energy-interface',16,10) \
        port.get_inventory(defines.inventory.roboport_robot).insert{name='construction-robot',count=5} local c=put('storage-chest',6.5,10.5) \
        c.insert{name='wooden-chest',count=2} c.insert{name='gun-turret',count=1} \
        local works={works=true,status='BUILT',owner=rec.id,surface=s.name,parts={}} local st=mod('autopilot_core').state(rec) st.works=works rec.built={} \
        local function lose(x) local m=made('wooden-chest',x,0.5) mod('parts').bind(rec.id,works,m) mod('parts').died(m) m.destroy() end \
        lose(0.5) mod('autopilot_rebuild').rebuild(rec,{}) lose(2.5) \
        local t=made('gun-turret',5,5) st.home={x=0,y=0} mod('guards').lost(t) t.destroy()").await?;
    wait_ticks(server, 120).await?;
    let got = ask(server, "local parts=mod('parts') storage.keep_busy={[rec.id]=true} local works=rec.auto.works works.robots.at=game.tick-600 \
        local p for _,x in ipairs(P.list(s.index,e.force.index)) do if x.down then p=x end end \
        local function all() local out={} local function walk(v,at,seen) if type(v)=='table' and not (getmetatable(v)) then if seen[v] then return end seen[v]=true for k,x in pairs(v) do walk(x,at..'.'..tostring(k),seen) end else out[at]=tostring(v) end end walk(storage,'',{}) return out end \
        local function diff(a,b) local c={} for k,v in pairs(b) do if a[k]~=v then c[#c+1]=k..'='..v end end for k in pairs(a) do if b[k]==nil then c[#c+1]=k..' gone' end end table.sort(c) local n=#c for i=13,n do c[i]=nil end return n..': '..table.concat(c,' ') end \
        local J,G=mod('jobs'),mod('guards') local seen,answers={},{} local prev=all() \
        local function ask(name,f) f() local now=all() seen[#seen+1]=name..' -> '..diff(prev,now) prev=now end \
        ask('would',function() answers.would=table_size(J.robots_would(rec,works,parts.lost(works))) end) ask('owed',function() answers.owed=mod('autopilot_rebuild').owed(rec) end) \
        ask('waits',function() mod('autopilot_upkeep').ammo_waits(rec) end) ask('turrets',function() answers.turrets=p and G.robots_turrets(rec,p) end) \
        ask('status',function() mod('defense').status(rec) end) ask('waits again',function() mod('autopilot_upkeep').ammo_waits(rec) end) storage.keep_busy={} \
        answers.ghosts=s.count_entities_filtered{type='entity-ghost'} answers.seen=seen rcon.print(helpers.table_to_json(answers))").await?;
    read(case, "asked", &got);
    let seen: Vec<&str> = got["seen"]
        .as_array()
        .map(|a| a.iter().filter_map(Value::as_str).collect())
        .unwrap_or_default();
    // (The status keeps its own caches: the pack's reading, what was far, what can be had here. Nothing of the robots'.)
    let own = [".arm_far.", ".had_", ".engineers.0.defense.kit."];
    let quiet = seen.iter().all(|line| {
        if let Some(rest) = line.strip_prefix("status -> ") {
            rest.split_whitespace()
                .skip(1)
                .filter(|w| w.starts_with('.'))
                .all(|w| own.iter().any(|o| w.starts_with(o)))
        } else {
            line.ends_with("-> 0: ")
        }
    });
    check!(
        "defense/askonly",
        seen.len() == 6 && got["would"] == 2 && got["turrets"] == 1 && got["ghosts"] == 1 && quiet,
        "the robots would take what is down, and asking changes nothing: {got}"
    );
    Ok(())
}

/// Each way to stop, what came after, and what each who asks is told then: printed, one line each, without a tick between. Only calls
/// the mod had before there was one mark, so the same table comes from both sides of that change.
pub(super) async fn stop_table(server: &Server) -> R<()> {
    let case = "stoptable";
    let _feed = kitnext::world(server).await?;
    fresh(server, "for _,t in ipairs({'steam-power','electronics','automation-science-pack'}) do e.force.technologies[t].researched=true end local t=e.force.technologies['logistic-science-pack'] for _,p in pairs(t.prerequisites) do p.researched=true end t.researched=false e.force.add_research(t) assert(e.force.current_research,'no research') local lab=put('lab',6,6) local w=put('stone-wall',10.5,0.5) w.health=10 P.damaged(w) \
        e.insert{name='repair-pack',count=5} e.insert{name='automation-science-pack',count=50} \
        mod('tools').run(rec.id,'memory',{action='order',text='keep the labs fed',keep='labs',x=6,y=6,radius=10}) \
        local c=s.create_entity{name='character-corpse',position={30,30}} storage.t_corpse={entity=c,position={x=30,y=30},surface=s.name,tick=game.tick,items=0,gear={}}").await?;
    let rows = ask(server, "local J,chat,K=mod('jobs'),mod('bridge_chat'),mod('autopilot_keep') local memory=rec.memory \
        local function tool(a) mod('tools').run(rec.id,'stop',a) end \
        local function clear() chat.clear({index=0,print=function() end},rec.id) end \
        local ways={ \
          {'chat',function() say('stop') end}, \
          {'tool off',function() tool({}) end}, \
          {'tool off crafting',function() tool({crafting=true}) end}, \
          {'tool on',function() storage.keep_busy={[rec.id]=true} tool({}) storage.keep_busy={} end}, \
          {'tool on crafting',function() storage.keep_busy={[rec.id]=true} tool({crafting=true}) storage.keep_busy={} end}, \
          {'clear, a death',function() rec.corpses={storage.t_corpse} clear() end}, \
          {'clear',function() rec.corpses=nil clear() end}} \
        local after={{'nothing',function() end},{'message',function() say('carry on') end}, \
          {'autopilot on',function() chat.switch_busy(rec.id,true) chat.switch_busy(rec.id,false) end}, \
          {'recover_corpse',function() rec.corpses={storage.t_corpse} pcall(J.start,rec,'recover_corpse',{}) J.cancel(rec) end}} \
        for _,w in ipairs(ways) do after[#after+1]={'then '..w[1],w[2]} end \
        for _,w in ipairs(ways) do after[#after+1]={'recovered, then '..w[1],function() rec.corpses={storage.t_corpse} pcall(J.start,rec,'recover_corpse',{}) J.cancel(rec) w[2]() end} end \
        local function yes(x) return x and '1' or '0' end \
        local out={} for _,w in ipairs(ways) do for _,a in ipairs(after) do \
          rec.memory,rec.corpses=memory,nil storage.keep_busy={} say('carry on') J.cancel(rec) \
          w[2]() J.cancel(rec) a[2]() storage.ai_turn={} storage.keep_busy={} rec.defense.kit_on=true \
          local function may(why) return yes(J.may_break(rec,why)) end \
          rec.corpses={storage.t_corpse} local line='corpse='..may('corpse') \
          local listed=mod('tools').run(rec.id,'memory',{action='list'}).held or '' \
          rec.corpses=nil line=line..' replace='..may('replace')..' keep_fed='..may('keep_fed') rec.keep_at=0 line=line..' keeps='..yes(K.action(rec)) \
          rec.memory=nil line=line..' repairs='..may('repairs')..' pack='..may('pack')..' sally='..may('sally')..' crafts_held='..yes(mod('crafts').held(rec)) \
          line=line..' says:'..yes(listed:find('standing orders',1,true))..yes(listed:find('walk back',1,true))..yes(listed:find('mending',1,true)) \
          out[#out+1]=w[1]..' | '..a[1]..' | '..line end end \
        rec.memory=memory rcon.print(helpers.table_to_json(out))").await?;
    let rows: Vec<&str> = rows
        .as_array()
        .map(|a| a.iter().filter_map(Value::as_str).collect())
        .unwrap_or_default();
    for row in &rows {
        println!("{case}\t{row}");
    }
    check!(
        "defense/stoptable",
        rows.len() == 126,
        "rows: {}",
        rows.len()
    );
    Ok(())
}

/// A Stop the model passed on is over once it starts the next thing; the chat's isn't. What starts nothing (a list, a status, a call
/// refused, a craft) leaves it, and hand crafting stopped by name stays stopped.
pub(super) async fn stop_next(server: &Server) -> R<()> {
    let case = "stopnext";
    let _feed = kitnext::world(server).await?;
    let mut wrong = Vec::new();
    for (how, stop, mends, crafts) in [
        ("passed", "mod('tools').run(rec.id,'stop',{})", true, false),
        (
            "passed, crafting too",
            "mod('tools').run(rec.id,'stop',{crafting=true})",
            true,
            true,
        ),
        ("chat", "say('stop')", false, true),
    ] {
        fresh(server, "").await?;
        ask(
            server,
            &format!(
                "{WALLS} {stop} mod('tools').run(rec.id,'walk_to',{{x=-10,y=0}}) rcon.print('{{}}')"
            ),
        )
        .await?;
        wait_ticks(server, 1800).await?;
        let got = ask(server, STAND).await?;
        read(case, how, &got);
        let done = if mends {
            whole(&got)
        } else {
            got["health"] == serde_json::json!([10, 10, 10])
        };
        if !done || got["still"] == mends || got["crafts"] != crafts {
            wrong.push(format!("{how}: {got}"));
        }
    }
    fresh(server, "").await?;
    // (Ore for an order that builds its drills first: found by the mod before the order asks.)
    ask(server, "for _,n in ipairs({'iron-ore','coal','stone'}) do local x0=({['iron-ore']=30,coal=30,stone=50})[n] local y0=({['iron-ore']=30,coal=-30,stone=30})[n] for x=x0,x0+11 do for y=y0,y0+11 do s.create_entity{name=n,position={x,y},amount=5000} end end end rcon.print('{}')").await?;
    wait_ticks(server, 600).await?;
    let got = ask(server, "e.insert{name='iron-plate',count=10} e.insert{name='submachine-gun',count=1} local c=put('steel-chest',-8.5,8.5) c.insert{name='piercing-rounds-magazine',count=50} c.insert{name='heavy-armor',count=1} mod('memory').designate(rec,c,'kit') \
        local box=put('wooden-chest',6.5,6.5) local T=mod('tools') local out={} mod('tasks').act(rec.id,'clear') mod('tasks').act(rec.id,'resume') \
        local function after(name,tool,args) T.run(rec.id,'stop',{}) local ok=pcall(T.run,rec.id,tool,args) out[#out+1]=name..': '..(ok and 'ran' or 'refused')..(mod('stopped').holds(rec,'mending') and ', held' or ', let go') end \
        after('queue list','queue',{action='list'}) after('goal status','goal',{action='status'}) after('walk_to nowhere','walk_to',{}) \
        after('craft','craft',{recipe='iron-gear-wheel',count=1}) after('a note','memory',{action='note',text='x'}) after('arming','defense',{action='arm'}) after('a standing order','memory',{action='order',text='keep the labs fed',keep='labs',x=8,y=8,radius=10}) after('queue add','queue',{tool='walk_to',args={x=-10,y=0}}) after('goal add','goal',{item='iron-gear-wheel'}) mod('tasks').act(rec.id,'pause') after('queue add, paused','queue',{tool='walk_to',args={x=-10,y=0}}) mod('tasks').act(rec.id,'clear') mod('tasks').act(rec.id,'resume') \
        e.force.reset() storage.sources_seen=nil e.clear_items_inside() for _,i in ipairs({{'wood',20},{'stone',60},{'coal',50},{'burner-mining-drill',1},{'stone-furnace',1}}) do e.insert{name=i[1],count=i[2]} end \
        after('an order that builds first','insert',{item='iron-plate',count=300,x=6.5,y=6.5}) out[#out+1]='drills begun: '..tostring(rec.starter~=nil) \
        rcon.print(helpers.table_to_json(out))").await?;
    read(case, "calls", &got);
    let calls = serde_json::json!([
        "queue list: ran, held",
        "goal status: ran, held",
        "walk_to nowhere: refused, held",
        "craft: ran, held",
        "a note: ran, held",
        "arming: ran, held",
        "a standing order: ran, let go",
        "queue add: ran, let go",
        "goal add: ran, let go",
        "queue add, paused: ran, held",
        "an order that builds first: refused, let go",
        "drills begun: true"
    ]);
    if got != calls {
        wrong.push(format!("calls: {got}"));
    }
    check!(
        "defense/stopnext",
        wrong.is_empty(),
        "the next thing lets a passed stop go: {wrong:?}"
    );
    Ok(())
}

/// Labs kept fed, one of them empty, packs held: the model's `stop` holds the order as the chat's does, until a message.
pub(super) async fn stop_orders(server: &Server) -> R<()> {
    let case = "stoporders";
    let _feed = kitnext::world(server).await?;
    fresh(server, "local t=e.force.technologies['logistic-science-pack'] for _,p in pairs(t.prerequisites) do p.researched=true end t.researched=false e.force.add_research(t) \
        storage.t_lab=put('lab',8,8) e.insert{name='automation-science-pack',count=20} \
        mod('tools').run(rec.id,'memory',{action='order',text='keep the labs fed',keep='labs',x=8,y=8,radius=10}) rec.keep_at=game.tick+120 mod('tools').run(rec.id,'stop',{})").await?;
    let now = "rcon.print(helpers.table_to_json({x=math.floor(e.position.x+0.5),y=math.floor(e.position.y+0.5),packs=storage.t_lab.get_item_count('automation-science-pack')}))";
    wait_ticks(server, 1800).await?;
    let held = ask(server, now).await?;
    read(case, "30 s after the stop", &held);
    ask(server, "say('carry on') rcon.print('{}')").await?;
    server
        .until_every(
            "defense/stoporders",
            60.0,
            Duration::from_millis(200),
            async || Ok((ask(server, now).await?["packs"].as_i64().unwrap_or(0) > 0).then_some(())),
        )
        .await?;
    read(case, "after a message", &ask(server, now).await?);
    // "Stop, and from now on keep this one fed": the order given after the stop is the next thing.
    fresh(server, "local t=e.force.technologies['logistic-science-pack'] for _,p in pairs(t.prerequisites) do p.researched=true end t.researched=false e.force.add_research(t) \
        storage.t_lab=put('lab',8,8) e.insert{name='automation-science-pack',count=20} \
        mod('tools').run(rec.id,'stop',{}) mod('tools').run(rec.id,'memory',{action='order',text='keep the labs fed',keep='labs',x=8,y=8,radius=10})").await?;
    let after = server
        .until_every(
            "defense/stoporders",
            60.0,
            Duration::from_millis(200),
            async || Ok((ask(server, now).await?["packs"].as_i64().unwrap_or(0) > 0).then_some(())),
        )
        .await;
    read(
        case,
        "an order given after the stop",
        &ask(server, now).await?,
    );
    check!(
        "defense/stoporders",
        after.is_ok(),
        "an order given after the stop is seen to: {after:?}"
    );
    check!(
        "defense/stoporders",
        held == serde_json::json!({"x": 0, "y": 0, "packs": 0}),
        "stopped by the tool, it stays where it is: {held}"
    );
    Ok(())
}

/// The kit's walks, a chest 20 tiles off: what it lacks, the gear past its loadout, the pack it left there, the building items it put
/// away. After a Stop it goes on none of them; after a message it goes.
pub(super) async fn stop_kit(server: &Server) -> R<()> {
    let case = "stopkit";
    let _feed = kitnext::world(server).await?;
    let mut wrong = Vec::new();
    for (walk, stop, setup, gone) in [
        (
            "restock",
            "say('stop')",
            "c.insert{name='repair-pack',count=40} mod('memory').designate(rec,c,'storage')",
            "c.get_item_count('repair-pack')<40",
        ),
        (
            "restock, the model's stop",
            "mod('tools').run(rec.id,'stop',{})",
            "c.insert{name='repair-pack',count=40} mod('memory').designate(rec,c,'storage')",
            "c.get_item_count('repair-pack')<40",
        ),
        (
            "give back",
            "say('stop')",
            "mod('memory').designate(rec,c,'kit') e.insert{name='combat-shotgun',count=3} rec.defense.busy_at=-100000",
            "c.get_item_count('combat-shotgun')>0",
        ),
        (
            "its left pack",
            "say('stop')",
            "mod('memory').designate(rec,c,'kit') c.insert{name='repair-pack',count=40} mod('left_pack').add(rec,c,'repair-pack',40)",
            "c.get_item_count('repair-pack')<40",
        ),
        (
            "swap back",
            "say('stop')",
            "c.insert{name='stone',count=5} mod('memory').designate(rec,c,'build') rec.defense.swapped={tick=game.tick-2000,items={},from={{item='stone',count=5,x=c.position.x,y=c.position.y}}}",
            "c.get_item_count('stone')<5",
        ),
    ] {
        fresh(server, "").await?;
        ask(server, &format!("rec.defense={{kit_on=true}} local c=put('steel-chest',-19.5,0.5) storage.t_chest=c {setup} {stop} rcon.print('{{}}')")).await?;
        let now = format!(
            "local c=storage.t_chest rcon.print(helpers.table_to_json({{gone={gone},x=math.floor(e.position.x+0.5),job=rec.job and rec.job.describe}}))"
        );
        wait_ticks(server, 2400).await?;
        let held = ask(server, &now).await?;
        read(case, &format!("{walk}: 40 s after the stop"), &held);
        ask(server, "say('carry on') rcon.print('{}')").await?;
        let went = server
            .until_every(
                "defense/stopkit",
                90.0,
                Duration::from_millis(500),
                async || Ok((ask(server, &now).await?["gone"] == true).then_some(())),
            )
            .await;
        read(
            case,
            &format!("{walk}: after a message"),
            &ask(server, &now).await?,
        );
        if held["gone"] != false || went.is_err() {
            wrong.push(format!("{walk}: {held}, after a message: {went:?}"));
        }
    }
    check!(
        "defense/stopkit",
        wrong.is_empty(),
        "the kit's walks wait for a Stop: {wrong:?}"
    );
    Ok(())
}

//! The damaged buildings waiting for repair stay on their list however the repair job ends, and are repaired once packs are to be had.
use super::*;
use std::time::Duration;

mod bitten;
mod read;
mod stops;

/// The cases about mending that have a server of their own.
pub(super) async fn cases(session: &Session) -> R<()> {
    let options = || {
        let mut o = StartOptions::port(ports::DEFENSE_LOADOUT);
        o.space_age = true;
        o
    };
    // (With FACTORIO_MODS these two are played with the owner's modpack: what is heard is read from its prototypes.)
    let packed = || match std::env::var_os("FACTORIO_MODS") {
        Some(_) => super::super::combat_dump::combat_options("nauvis", ports::DEFENSE_LOADOUT),
        None => Ok(options()),
    };
    if wanted("mendheld") {
        session.server(options(), mend_held).await?;
    }
    if wanted("mendorder") {
        session.server(options(), read::mend_order).await?;
    }
    if wanted("ammoback") {
        session.server(options(), read::ammo_back).await?;
    }
    if wanted("askonly") {
        session.server(options(), read::ask_only).await?;
    }
    if wanted("owedleft") {
        session.server(options(), read::owed_left).await?;
    }
    if wanted("mendpack") {
        session.server(options(), mend_pack).await?;
        session.server(options(), mend_many).await?;
    }
    if wanted("ownpack") {
        session.server(options(), read::own_pack).await?;
    }
    if wanted("bittensilo") {
        let mut o = packed()?;
        o.fixture_mods = vec![read::loader_fixture_mod()];
        // (The filters are built from the prototypes: a second machine loading the save, as a player who joins does, has to
        // register the same ones.)
        let save = crate::suites::util::OwnSave::new("bittensilo-save")?;
        let first = std::cell::RefCell::new(String::new());
        session
            .server(o.clone(), async |server: &Server| {
                read::bitten_silo(server).await?;
                *first.borrow_mut() = modl(server, read::FILTERS).await?;
                server.keep_save(&save).await
            })
            .await?;
        o.save = Some(save.to_path_buf());
        session
            .server(o, async |server: &Server| {
                let joined = modl(server, read::FILTERS).await?;
                let first = first.borrow();
                check!(
                    "defense/bittensilo",
                    joined == *first
                        && joined.contains("fusion-reactor")
                        && joined.contains("loader"),
                    "a loading registers the same filters: {first} / {joined}"
                );
                println!("read\tbittensilo\tfilters after a loading, the same\t{joined}");
                Ok(())
            })
            .await?;
    }
    if wanted("stopmend") {
        session.server(packed()?, read::stop_mend).await?;
    }
    if wanted("stoporders") {
        session.server(options(), read::stop_orders).await?;
    }
    if wanted("stopkit") {
        session.server(options(), read::stop_kit).await?;
    }
    if wanted("stopcraft") {
        session.server(options(), stops::stop_craft).await?;
    }
    if wanted("stopgoal") {
        session.server(options(), stops::stop_goal).await?;
    }
    if wanted("stopclear") {
        session.server(options(), stops::stop_clear).await?;
    }
    if wanted("stopbitten") {
        session.server(options(), bitten::stop_bitten).await?;
    }
    if wanted("stoprounds") {
        session.server(options(), bitten::stop_rounds).await?;
    }
    if wanted("stopnext") {
        session.server(options(), read::stop_next).await?;
    }
    if wanted("stoptable") {
        session.server(packed()?, read::stop_table).await?;
    }
    if wanted("robotsask") {
        session.server(options(), read::robots_ask).await?;
    }
    Ok(())
}

/// `rec`, `e`, `s`, `d`, `P` (the places' record), flat ground with nothing of ours, a wall (`storage.t_wall`, 10 health) noted, `listed()`.
const PRELUDE: &str = "local rec = storage.engineers[0] local e = rec.entity local s = e.surface local d = rec.defense or {} rec.defense = d \
local P = mod('guard_places') local function listed() return P.damaged_unit(rec, storage.t_wall.unit_number) end ";

const SETUP: &str = "mod('jobs').cancel(rec) for _, x in pairs(s.find_entities_filtered{force = {e.force, 'enemy'}}) do if x.valid and x.type ~= 'character' then x.destroy() end end \
e.clear_items_inside() e.teleport({0, 0}) rec.memory = nil e.force.recipes['repair-pack'].enabled = false d.kit_on = false d.low = nil d.last_repair = nil d.next_repair = nil mod('stopped').let_go(rec) \
local w = s.create_entity{name = 'stone-wall', position = {6.5, 0.5}, force = e.force} w.health = 10 storage.t_wall = w storage.guard = nil P.damaged(w) ";

pub(super) async fn repair_list(server: &Server) -> R<()> {
    let case = "defense/repair-list";
    let ask = async |code: &str| modj(server, &format!("{PRELUDE} {code}")).await;
    // The last pack runs out on the way through it, and none can be made: the wall stays on the list.
    ask(&format!("{SETUP} e.insert{{name = 'repair-pack', count = 1}} e.get_main_inventory().find_item_stack('repair-pack').durability = 0.2 \
        mod('jobs').start(rec, 'repair', {{defense = 'repair'}}) rcon.print(1)")).await?;
    server.lua("game.speed=5 rcon.print(1)").await?;
    server
        .until_every(case, 60.0, Duration::from_millis(250), async || {
            let got = ask("rcon.print(helpers.table_to_json({over = d.last_repair ~= nil, listed = listed()}))").await?;
            if got["over"] == true {
                check!(case, got["listed"] == true, "failed for want of packs, the wall is still listed: {got}");
                return Ok(Some(()));
            }
            Ok(None)
        })
        .await?;
    // With none to be had it says so once, however often upkeep comes by.
    ask("d.next_repair, d.no_packs_till = nil, nil rcon.print(1)").await?;
    tokio::time::sleep(Duration::from_secs(8)).await;
    let said = ask("local lines = {} for _, x in ipairs(storage.chat_log[rec.id] or {}) do if x.text:find('damaged and I have no repair packs', 1, true) then lines[#lines + 1] = x.text end end \
        rcon.print(helpers.table_to_json({said = lines}))").await?;
    check_eq!(
        case,
        said["said"].as_array().map(Vec::len),
        Some(1),
        "said once, with what is short: {said}"
    );
    println!("repair list: said once: {}", said["said"][0]);
    // Packs put into a given chest: it is repaired without an order.
    ask("local c = s.create_entity{name = 'steel-chest', position = {-5.5, 0.5}, force = e.force} c.insert{name = 'repair-pack', count = 5} \
        mod('memory').designate(rec, c, 'storage') storage.t_chest = c d.next_repair = nil rcon.print(1)").await?;
    server
        .until_every(case, 120.0, Duration::from_millis(250), async || {
            let got = ask("local w = storage.t_wall rcon.print(helpers.table_to_json({health = w.health, max = w.max_health, on = P.broken(rec, true)[1] ~= nil}))").await?;
            Ok((got["health"] == got["max"] && got["on"] == false).then_some(()))
        })
        .await?;
    println!("repair list: the wall is mended once a given chest has packs");
    // Stopped by a player, with a pack makeable from what it holds: no job that could only wait, and it says it was stopped.
    ask(&format!("storage.t_chest.destroy() {SETUP} e.force.recipes['repair-pack'].enabled = true e.insert{{name = 'iron-plate', count = 100}} e.insert{{name = 'iron-gear-wheel', count = 20}} \
        e.insert{{name = 'electronic-circuit', count = 20}} storage.chat_log[rec.id] = {{}} d.no_packs_told = nil mod('crafts').stop(rec) rcon.print(1)")).await?;
    tokio::time::sleep(Duration::from_secs(8)).await;
    let got = ask("local said = false for _, x in ipairs(storage.chat_log[rec.id] or {}) do if x.text:find('I was stopped', 1, true) then said = true end end \
        rcon.print(helpers.table_to_json({said = said, job = rec.job and rec.job.kind, listed = listed()}))").await?;
    check!(
        case,
        got["said"] == true && got["job"].is_null() && got["listed"] == true,
        "stopped: no repair job, and it says why: {got}"
    );
    ask("mod('crafts').resume(rec) d.next_repair, d.no_packs_till = nil, nil storage.t_chest = s.create_entity{name = 'steel-chest', position = {-5.5, 0.5}, force = e.force} rcon.print(1)").await?;
    server
        .until_every(case, 120.0, Duration::from_millis(250), async || {
            let got = ask("local w = storage.t_wall rcon.print(helpers.table_to_json({health = w.health, max = w.max_health}))").await?;
            Ok((got["health"] == got["max"]).then_some(()))
        })
        .await?;
    // Called off, and the engineer's body gone: still listed.
    for (how, end) in [
        ("called off", "mod('jobs').cancel(rec)"),
        ("body gone", "mod('jobs').lost(rec)"),
    ] {
        let got = ask(&format!("storage.t_chest.destroy() {SETUP} e.insert{{name = 'repair-pack', count = 5}} mod('jobs').start(rec, 'repair', {{defense = 'repair'}}) \
            {end} storage.t_chest = s.create_entity{{name = 'steel-chest', position = {{-9.5, 0.5}}, force = e.force}} rcon.print(helpers.table_to_json({{listed = listed()}}))")).await?;
        check!(
            case,
            got["listed"] == true,
            "{how}: the wall is still listed: {got}"
        );
    }
    // No way to the first: the one after it is repaired, the first stays.
    ask(&format!("{SETUP} local water = {{}} for x = 16, 26 do for y = -5, 5 do if math.max(math.abs(x - 21), math.abs(y)) > 1 then water[#water + 1] = {{name = 'water', position = {{x, y}}}} end end end \
        s.set_tiles(water) local far = s.create_entity{{name = 'stone-wall', position = {{21.5, 0.5}}, force = e.force}} far.health = 10 \
        local near = s.create_entity{{name = 'stone-wall', position = {{6.5, 3.5}}, force = e.force}} near.health = 10 \
        storage.t_wall.destroy() storage.t_wall = far storage.t_near = near storage.guard = nil P.damaged(far) P.damaged(near) \
        e.insert{{name = 'repair-pack', count = 5}} mod('jobs').start(rec, 'repair', {{defense = 'repair'}}) rcon.print(1)")).await?;
    server
        .until_every(case, 120.0, Duration::from_millis(250), async || {
            let got = ask("local n = storage.t_near rcon.print(helpers.table_to_json({near = n.health == n.max_health, listed = listed(), over = d.last_repair ~= nil, waits = (d.next_repair or 0) > game.tick}))").await?;
            if got["over"] != true {
                return Ok(None);
            }
            check!(case, got["near"] == true && got["listed"] == true && got["waits"] == true, "the near one repaired, the far one kept for later: {got}");
            Ok(Some(()))
        })
        .await?;
    println!("repair list: kept however the job ends");
    server.lua("game.speed=1 rcon.print(1)").await?;
    ask("mod('jobs').cancel(rec) storage.t_wall.destroy() storage.t_near.destroy() storage.t_chest.destroy() storage.t_wall, storage.t_near, storage.t_chest = nil, nil, nil \
        storage.guard, d.next_repair, d.last_repair = nil, nil, nil rec.memory = nil e.clear_items_inside() e.force.recipes['repair-pack'].enabled = true rcon.print(1)").await?;
    Ok(())
}

/// A gun it can't load holds no mending: an own artillery piece with no shells to be had, and an empty turret among worms it won't
/// walk to with magazines in the pack.
async fn mend_held(server: &Server) -> R<()> {
    let case = "defense/mendheld";
    let _feed = kitnext::world(server).await?;
    let ask = async |code: &str| modj(server, &format!("{PRELUDE} {code}")).await;
    let mut seen = Vec::new();
    for (what, gun) in [
        (
            "artillery with no shells",
            "local a = s.create_entity{name = 'artillery-turret', position = {-12, 12}, force = e.force} mod('core.built').add(rec, a)",
        ),
        (
            "a turret among worms",
            "e.insert{name = 'firearm-magazine', count = 50} local t = s.create_entity{name = 'gun-turret', position = {90, 0}, force = e.force} mod('core.built').add(rec, t) \
             for _, p in pairs({{116, 0}, {90, 26}, {64, 0}, {90, -26}}) do s.create_entity{name = 'small-worm-turret', position = p, force = 'enemy'} end",
        ),
    ] {
        ask(&format!(
            "{SETUP} e.insert{{name = 'repair-pack', count = 5}} d.short, d.reload_waits, d.held, d.next_upkeep = nil {gun} rcon.print(1)"
        ))
        .await?;
        server.lua("game.speed=5 rcon.print(1)").await?;
        // (10 s of game at speed 5 is 2 s: many looks of the upkeep and of the mending.)
        tokio::time::sleep(Duration::from_secs(12)).await;
        let got = ask("local w = storage.t_wall rcon.print(helpers.table_to_json({health = w.health, max = w.max_health, \
            low = d.low, short = d.short and mod('words.init').say(d.short.why), waits = d.reload_waits, job = rec.job and rec.job.describe}))").await?;
        println!("mendheld, {what}: {got}");
        seen.push((what, got));
    }
    // Nor does it keep the plates from the first armor: artillery with no shells and none to be made, plates for one in the pack.
    ask(&format!(
        "{SETUP} e.get_inventory(defines.inventory.character_armor).clear() e.insert{{name = 'iron-plate', count = 40}} rec.armor_again = nil \
         d.short, d.reload_waits, d.held, d.next_upkeep = nil local a = s.create_entity{{name = 'artillery-turret', position = {{-12, 12}}, force = e.force}} \
         mod('core.built').add(rec, a) rcon.print(1)"
    ))
    .await?;
    tokio::time::sleep(Duration::from_secs(12)).await;
    let armor = ask("local worn = e.get_inventory(defines.inventory.character_armor)[1] rcon.print(helpers.table_to_json({worn = worn.valid_for_read and worn.name, \
        held = e.get_item_count('light-armor'), plates = e.get_item_count('iron-plate'), low = d.low, short = d.short and d.short.make}))").await?;
    println!("mendheld, armor beside artillery with no shells: {armor}");
    check!(
        case,
        armor["low"] == true && armor["held"] == 1,
        "the armor is made while the piece stays without shells: {armor}"
    );
    for (what, got) in seen {
        check!(
            case,
            got["low"] == true && got["health"] == got["max"],
            "{what}: the gun stays low and the wall is mended: {got}"
        );
    }
    Ok(())
}

/// A trip for a repair pack never keeps it from defending: a bite at home gets it before it sets off, early on the way and far out
/// (past the 100 tiles sally comes from), and the mend goes on by itself after. (The wall is past its gun from where it starts: else
/// it shoots them from where it stands and nobody is asked to go.)
async fn mend_pack(server: &Server) -> R<()> {
    let case = "defense/mendpack";
    let _feed = super::kitnext::world(server).await?;
    server.lua(&flat(340, true)).await?;
    const JOB: &str = "local j=storage.engineers[0].job rcon.print(j and (j.sally and 'sally' or j.kind) or 'none')";
    const STATE: &str = "local r=storage.engineers[0] local j=r.job local u=game.surfaces[1].count_entities_filtered{force='enemy',type='unit'} \
        rcon.print(helpers.table_to_json({job=j and (j.sally and 'sally' or j.kind) or 'none',x=r.entity.position.x,units=u, \
        mended=storage.t_wall.health==storage.t_wall.max_health,why=r.defense.last_repair and r.defense.last_repair.why}))";
    for (what, out) in [
        ("before it sets off", None),
        ("early on the way", Some(40.0)),
        ("far out", Some(160.0)),
    ] {
        super::holds::field(server, "").await?;
        modl(server, "local r=storage.engineers[0] local e=r.entity local s=e.surface storage.sally=nil storage.sally_weighed=nil \
            r.memory=nil r.defense={kit_on=true} e.destructible=true e.force.recipes['repair-pack'].enabled=false \
            e.get_inventory(defines.inventory.character_guns)[1].set_stack{name='submachine-gun'} \
            e.get_inventory(defines.inventory.character_ammo)[1].set_stack{name='firearm-magazine',count=200} \
            local c=s.create_entity{name='steel-chest',position={300.5,0.5},force=e.force} c.insert{name='repair-pack',count=20} mod('core.built').add(r,c) \
            local w=s.create_entity{name='stone-wall',position={-39.5,0.5},force=e.force} mod('core.built').add(r,w) storage.t_wall=w rcon.print(1)").await?;
        const BITE: &str = "local s=game.surfaces[1] local first for i=1,3 do local u=s.create_entity{name='small-biter',position={-43,i-1},force='enemy'} \
            u.disabled_by_script=true first=first or u end storage.t_wall.damage(60,game.forces.enemy,'physical',first) rcon.print(1)";
        if let Some(out) = out {
            // (Hurt long ago, so nobody is called: only the mend's own errand takes it out.)
            modl(server, "storage.t_wall.health=100 mod('guard_places').damaged(storage.t_wall) rcon.print(1)").await?;
            server
                .until(
                    &format!("{case}: {what}: it is on the way"),
                    60.0,
                    async || {
                        let now = modj(server, STATE).await?;
                        Ok(
                            (now["job"] == "repair" && now["x"].as_f64().unwrap_or(0.0) > out)
                                .then_some(()),
                        )
                    },
                )
                .await?;
        }
        modl(server, BITE).await?;
        server
            .until(
                &format!("{case}: {what}: it goes for them"),
                30.0,
                async || Ok((server.mod_lua(JOB).await?.trim() == "sally").then_some(())),
            )
            .await?;
        let done = server
            .until(
                &format!("{case}: {what}: they are dead and the wall is mended"),
                180.0,
                async || {
                    let now = modj(server, STATE).await?;
                    Ok((now["units"] == 0 && now["mended"] == true).then_some(now))
                },
            )
            .await?;
        println!("mendpack, {what}: {done}");
    }
    Ok(())
}

/// Twelve walls near gone and forty packs in its own chest 60 tiles off: one trip brings what they all take. And a car with an empty tank, the
/// base not looked through yet: it says so (it raised: the file's own `supply` hid the engine's).
async fn mend_many(server: &Server) -> R<()> {
    let case = "defense/mendpack";
    let _feed = super::kitnext::world(server).await?;
    server.lua(&flat(120, true)).await?;
    super::holds::field(server, "").await?;
    modl(server, "local r=storage.engineers[0] local e=r.entity local s=e.surface r.memory=nil r.defense={kit_on=false} \
        e.force.recipes['repair-pack'].enabled=false storage.t_walls={} \
        local c=s.create_entity{name='steel-chest',position={60.5,0.5},force=e.force} c.insert{name='repair-pack',count=40} mod('core.built').add(r,c) \
        storage.t_packs=c for i=1,12 do local w=s.create_entity{name='stone-wall',position={-12.5+i,6.5},force=e.force} mod('core.built').add(r,w) \
        w.health=10 storage.t_walls[i]=w mod('guard_places').damaged(w) end rcon.print(1)").await?;
    let first = server
        .until(&format!("{case}: many: the first take"), 60.0, async || {
            let left = modl(
                server,
                "rcon.print(storage.t_packs.get_item_count('repair-pack'))",
            )
            .await?;
            Ok((left.trim() != "40").then(|| left.trim().to_string()))
        })
        .await?;
    let whole = server
        .until(&format!("{case}: many: all are mended"), 90.0, async || {
            let now = modl(server, "local n=0 for _,w in ipairs(storage.t_walls) do if w.health<w.max_health then n=n+1 end end \
                rcon.print(n..' '..storage.t_packs.get_item_count('repair-pack'))").await?;
            Ok(now.trim().strip_prefix("0 ").map(str::to_string))
        })
        .await?;
    check!(
        case,
        first == whole,
        "one trip brings them all: {first} left after the first take, {whole} at the end"
    );
    // (A base too big to be read in the call that asks: else it counts as read at once.)
    modl(server, "settings.global['ai-engineer-use-force-production']={value=true} local e=storage.engineers[0].entity for x=0,49 do for y=0,29 do local c=e.surface.create_entity{name='wooden-chest',position={20+x*1.5,20+y*1.5},force=e.force} \
        c.insert{name='iron-plate',count=1} end end rcon.print(1)").await?;
    let said = modl(server, "local r=storage.engineers[0] local e=r.entity r.job=nil e.surface.create_entity{name='car',position={e.position.x+4,e.position.y+4},force=e.force} \
        storage.base_supply=nil local ok,x=pcall(mod('tools').run,0,'drive',{x=0,y=40}) rcon.print(tostring(ok)..' '..(type(x)=='table' and x.message or tostring(x)))").await?;
    println!(
        "mendpack, many: {first} left; a dry car, unread: {}",
        said.trim()
    );
    check!(
        case,
        said.contains("still looking"),
        "a dry car while the base is unread: {}",
        said.trim()
    );
    // Told to drive a fuelled car with an empty gun, the only rounds far off in its own chest: it drives, and doesn't run for them.
    server.lua(&flat(320, true)).await?;
    modl(server, "local r=storage.engineers[0] local e=r.entity local s=e.surface r.job=nil \
        for _,x in pairs(s.find_entities_filtered{name={'car','steel-chest','stone-wall','wooden-chest'}}) do x.destroy() end e.clear_items_inside() e.teleport({0,0}) \
        local v=s.create_entity{name='car',position={4,4},force=e.force} v.get_fuel_inventory().insert{name='coal',count=20} \
        local c=s.create_entity{name='steel-chest',position={280.5,0.5},force=e.force} c.insert{name='firearm-magazine',count=400} mod('core.built').add(r,c) rcon.print(1)").await?;
    server
        .until(
            &format!("{case}: many: the base is read"),
            60.0,
            async || {
                let got = modl(
                    server,
                    "rcon.print(tostring(mod('base_supply').look_over(storage.engineers[0])))",
                )
                .await?;
                Ok((got.trim() == "true").then_some(()))
            },
        )
        .await?;
    let drive = server
        .until(&format!("{case}: many: it answers"), 60.0, async || {
            let got = modl(server, "local ok,x=pcall(mod('tools').run,0,'drive',{x=0,y=40}) rcon.print(tostring(ok)..' '..serpent.line(x))").await?;
            Ok((!got.contains("still looking")).then(|| got.trim().to_string()))
        })
        .await?;
    println!("mendpack, many: a fuelled car, rounds 280 off: {drive}");
    check!(
        case,
        drive.starts_with("true") && !drive.contains("fetching"),
        "it drives without going 280 tiles for rounds: {drive}"
    );
    Ok(())
}

//! `diag supply`: what finding items costs on a save, timed with the game's profiler where the engineer stands and with nothing near.
//! It changes the copy it runs on: the engineer's job is dropped, it can't be hurt, and "Take from the force's production" is on,
//! the dearer case (what the save had is printed).
use crate::R;
use crate::server::Server;
use crate::suites::util::wait_ticks;

/// How often each thing is timed.
const TIMES: usize = 50;
/// How far the engineer is put for the measures with nothing near (tiles, each way).
const AWAY: i32 = 4000;

const REC: &str = "local rec for _,id in ipairs(mod('util').engineer_order()) do local r=storage.engineers[id] if not rec and r.entity and r.entity.valid then rec=r end end \
    assert(rec,'no engineer in the save') local e,s,f=rec.entity,rec.entity.surface,rec.entity.force local S,B=mod('production/supply'),mod('base_supply') ";

const HOLD: &str = "mod('jobs').cancel(rec) storage.keep_busy={} e.destructible=false \
    local was=settings.global['ai-engineer-use-force-production'].value settings.global['ai-engineer-use-force-production']={value=true} \
    rcon.print('engineer '..rec.id..' on '..s.name..' at '..math.floor(e.position.x)..', '..math.floor(e.position.y)..'; the force\\'s production was '..(was and 'on' or 'off')..' in the save')";

const COUNTS: &str = "rcon.print('the force there: '..s.count_entities_filtered{force=f,type={'container','logistic-container'}}..' chests, '..\
    s.count_entities_filtered{force=f,type={'furnace','assembling-machine'}}..' machines, '..s.count_entities_filtered{force=f}..' entities in all; its own of them '..table_size(rec.built or {}))";

const READY: &str = "rcon.print(tostring(B.ready(rec) and mod('production/index').get(s,f)~=nil))";

/// Times `$f` TIMES times in one tick, each after `$before`; a line each.
fn timed(name: &str, set: &str, before: &str, f: &str) -> String {
    format!(
        "{REC}{set} for _=1,{TIMES} do {before} local p=helpers.create_profiler() {f} p.stop() rcon.print({{'','{name}\\t',p}}) end"
    )
}

/// The milliseconds in the profiler's text.
fn millis(text: &str) -> Option<f64> {
    let t = text.trim().strip_suffix("ms")?;
    t.rsplit(' ').next()?.parse().ok()
}

async fn measure(server: &Server, where_: &str, name: &str, lua: String) -> R<()> {
    let out = server.mod_lua(&lua).await?;
    let times: Vec<f64> = out
        .lines()
        .filter_map(|l| millis(l.split('\t').nth(1)?))
        .collect();
    if times.len() != TIMES {
        return Err(format!(
            "{where_} {name}: {} times read of {TIMES}: {out}",
            times.len()
        ));
    }
    let mean = times.iter().sum::<f64>() / TIMES as f64;
    let worst = times.iter().fold(0.0_f64, |a, b| a.max(*b));
    println!("{where_}\t{name}\tmean {mean:.3} ms\tworst {worst:.3} ms");
    Ok(())
}

async fn ready(server: &Server) -> R<()> {
    server.lua("game.tick_paused=false rcon.print(1)").await?;
    for _ in 0..600 {
        wait_ticks(server, 30).await?;
        if server.mod_lua(&format!("{REC}{READY}")).await?.trim() == "true" {
            return Ok(());
        }
    }
    Err("the look at the base and the index weren't ready after 18000 ticks".into())
}

async fn round(server: &Server, where_: &str) -> R<()> {
    // (The caches of one tick and of the far look, dropped before each call of `cold`.)
    const COLD: &str = "if storage.base_supply then storage.base_supply.far_look=nil end rec.own_view=nil rec.given_view=nil";
    for (label, item, need) in [
        ("a plate", "iron-plate", 50),
        ("a gear", "iron-gear-wheel", 50),
        ("a made part", "electronic-circuit", 20),
    ] {
        let found = server
            .mod_lua(&format!(
                "{REC}local stops,covers=S.plan(rec,'{item}','normal',{need}) local n=0 for _,c in ipairs(stops) do n=n+c.avail end rcon.print(#stops..' places, '..n..' there, all of it '..tostring(covers))"
            ))
            .await?;
        println!("{where_}\tplan {label} ({need} {item}): {}", found.trim());
        let call = format!("S.plan(rec,'{item}','normal',{need})");
        for (kind, before) in [("as called", ""), ("cold", COLD)] {
            let name = format!("plan {label}, {kind}");
            measure(server, where_, &name, timed(&name, "", before, &call)).await?;
        }
    }
    // (Twenty items of what the force's chests and machines hold, spread over the list.)
    const ITEMS: &str = "local held=mod('production/index').get(s,f) local all={} for k in pairs(held and held.stores or {}) do all[#all+1]=k end table.sort(all) \
        local items={} local step=math.max(1,math.floor(#all/20)) for i=1,#all,step do if #items<20 then items[#items+1]=all[i] end end";
    let items = server
        .mod_lua(&format!(
            "{REC}{ITEMS} rcon.print(#items..' of '..#all..': '..table.concat(items,', '))"
        ))
        .await?;
    println!("{where_}\tthe items asked: {}", items.trim());
    for (kind, before) in [("as called", ""), ("cold", COLD)] {
        for (name, set, call) in [
            (
                "stock and 20 items",
                ITEMS,
                "local st=S.stock(rec,{}) for _,it in ipairs(items) do st(it) end",
            ),
            ("left, a plate", "", "S.left(rec,'iron-plate',50)"),
            (
                "to_hand, a plate",
                "",
                "mod('autopilot').to_hand(rec)('iron-plate')",
            ),
            (
                "to_hand and 20 items",
                ITEMS,
                "local h=mod('autopilot').to_hand(rec) for _,it in ipairs(items) do h(it) end",
            ),
        ] {
            let name = format!("{name}, {kind}");
            measure(server, where_, &name, timed(&name, set, before, call)).await?;
        }
    }
    Ok(())
}

pub(super) async fn run(server: &Server) -> R<()> {
    println!("{}", server.mod_lua(&format!("{REC}{HOLD}")).await?.trim());
    println!(
        "{}",
        server.mod_lua(&format!("{REC}{COUNTS}")).await?.trim()
    );
    ready(server).await?;
    round(server, "near").await?;
    server
        .mod_lua(&format!(
            "{REC}local p={{x=e.position.x+{AWAY},y=e.position.y+{AWAY}}} s.request_to_generate_chunks(p,4) s.force_generate_chunk_requests() \
             local q=s.find_non_colliding_position(e.name,p,100,1) or p assert(e.teleport(q),'no way there') rcon.print(1)"
        ))
        .await?;
    ready(server).await?;
    round(server, "nothing near").await
}

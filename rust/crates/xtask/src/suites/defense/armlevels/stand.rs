//! Gear first: an arming that stands at its own machine for what it is making. It dresses before it stands, waits 60 s from its plan at
//! most, and nothing and nobody behind it waits longer (`.local/clean-030/eval-gear.md`, section 1). `CASE=armstand`.
use super::*;
use std::time::Duration;

/// An empty stage: the engineer alone with `pack`, its kit chest at (-6.5, 0.5) with `chest`, and a powered assembler at (6.5, 0.5)
/// making `recipe` (`storage.stand`), both built by it. `power`: whether the pole has anything to draw from.
async fn stage(
    server: &Server,
    feed: &mut Feed,
    pack: &str,
    chest: &str,
    recipe: &str,
    power: bool,
) -> R<()> {
    reset(server, feed).await?;
    modl(
        server,
        &format!(
            "local r=storage.engineers[0] local e=r.entity local s=e.surface storage.tasks=nil r.held_order=nil r.starter=nil r.built={{}} r.own_view=nil \
             for _,x in pairs(s.find_entities_filtered{{}}) do if x.valid and x.type~='character' then x.destroy() end end \
             local function put(n,x,y,t) t=t or {{}} t.name,t.position,t.force=n,{{x,y}},e.force local m=assert(s.create_entity(t),n) r.built[m.unit_number]=m return m end \
             put('medium-electric-pole',6.5,3.5) if {power} then put('electric-energy-interface',9,5) end \
             local m=put('assembling-machine-2',6.5,0.5) m.set_recipe('{recipe}') storage.stand=m \
             for _,i in ipairs(m.get_recipe().ingredients) do m.insert{{name=i.name,count=i.amount*(i.amount>5 and 2 or 200)}} end \
             local c=put('steel-chest',-6.5,0.5) for _,i in ipairs({chest}) do c.insert{{name=i[1],count=i[2]}} end mod('memory').designate(r,c,'kit') \
             for _,i in ipairs({pack}) do e.insert{{name=i[1],count=i[2]}} end rcon.print(1)"
        ),
    )
    .await?;
    wait_ticks(server, 60).await?;
    Ok(())
}

/// What the arming waits for in words, or what it is at.
const AT: &str = "local r=storage.engineers[0] local j=r.job local c=j and j.current \
    rcon.print(c and c.collect and not c.no_wait and c.said and c.describe or j and (j.defense or j.kind) or 'idle')";
/// What is worn and in the gun slots.
const WORN: &str = "local e=storage.engineers[0].entity local a=e.get_inventory(defines.inventory.character_armor)[1] \
    local g,m=e.get_inventory(defines.inventory.character_guns),e.get_inventory(defines.inventory.character_ammo) local t={a.valid_for_read and a.name or 'no armor'} \
    for i=1,#g do if g[i].valid_for_read then t[#t+1]=g[i].name..(m[i].valid_for_read and ' loaded' or ' empty') end end rcon.print(table.concat(t,', '))";

/// Arms, and waits until it stands at the machine.
async fn waiting(server: &Server, feed: &mut Feed) -> R<bool> {
    tool(feed, "defense", json!({"action": "arm"})).await?;
    Ok(until(server, "standing at the machine", 30, AT, |at| {
        at.starts_with("waiting at")
    })
    .await?
    .is_ok())
}

/// `code`'s answer once `done` likes it, within `secs`; else the last one, as an error.
async fn until(
    server: &Server,
    what: &str,
    secs: u64,
    code: &str,
    done: impl Fn(&str) -> bool,
) -> R<Result<String, String>> {
    let start = std::time::Instant::now();
    loop {
        let got = modl(server, code).await?.trim().to_string();
        if done(&got) {
            return Ok(Ok(got));
        }
        if start.elapsed() > Duration::from_secs(secs) {
            println!("read\tarmstand\t{what}: still {got}");
            return Ok(Err(got));
        }
        tokio::time::sleep(Duration::from_millis(250)).await;
    }
}

const GUN: &str = "{{'submachine-gun',1},{'firearm-magazine',20}}";

/// "Walk there" while it waits: what it had fetched by then is on it.
async fn walk(server: &Server, feed: &mut Feed, bad: &mut Vec<String>) -> R<()> {
    stage(server, feed, "{}", GUN, "firearm-magazine", true).await?;
    if !waiting(server, feed).await? {
        bad.push("armstand walk: it never waited".into());
        return Ok(());
    }
    tool(feed, "walk_to", json!({"x": 40, "y": 0})).await?;
    let worn = modl(server, WORN).await?.trim().to_string();
    println!("read\tarmstand\twalk: {worn}");
    if !worn.contains("submachine-gun loaded") {
        bad.push(format!("armstand walk: it left with {worn}"));
    }
    Ok(())
}

/// Something behind the arming - a queued order, a job that waits for it (follow, come, a corpse) - and it waits no longer.
async fn behind(server: &Server, feed: &mut Feed, bad: &mut Vec<String>) -> R<()> {
    for how in ["a queued order", "a job behind it"] {
        stage(server, feed, "{}", GUN, "firearm-magazine", true).await?;
        if !waiting(server, feed).await? {
            bad.push(format!("armstand {how}: it never waited"));
            continue;
        }
        if how == "a queued order" {
            tool(
                feed,
                "queue",
                json!({"action": "add", "tool": "walk_to", "args": {"x": 40, "y": 0}}),
            )
            .await?;
        } else {
            modl(
                server,
                "mod('jobs').start_after(storage.engineers[0],'walk',{x=40,y=0}) rcon.print(1)",
            )
            .await?;
        }
        let at = until(server, how, 15, AT, |at| {
            !at.starts_with("waiting at") && at != "arm"
        })
        .await?;
        println!("read\tarmstand\t{how}: {at:?}");
        if at.is_err() {
            bad.push(format!("armstand {how}: it goes on waiting"));
        }
    }
    Ok(())
}

/// Two turrets far off, nearly dry, with biters at them: it goes to them and doesn't stand out its wait.
async fn raided(server: &Server, feed: &mut Feed, bad: &mut Vec<String>) -> R<()> {
    // (Magazines for its gun and both turrets are held; what it stands and waits for is the better kind.)
    stage(
        server,
        feed,
        "{{'firearm-magazine',200}}",
        GUN,
        "piercing-rounds-magazine",
        true,
    )
    .await?;
    modl(
        server,
        "local r=storage.engineers[0] local e=r.entity storage.turrets={} for _,y in ipairs({-25,25}) do \
         local t=assert(e.surface.create_entity{name='gun-turret',position={60,y},force=e.force}) r.built[t.unit_number]=t \
         t.insert{name='firearm-magazine',count=1} storage.turrets[#storage.turrets+1]=t end rcon.print(1)",
    )
    .await?;
    if !waiting(server, feed).await? {
        bad.push("armstand raid: it never waited".into());
        return Ok(());
    }
    modl(
        server,
        "local s=game.surfaces[1] for _,y in ipairs({-25,25}) do for i=1,4 do local u=assert(s.create_entity{name='medium-biter',position={68,y+i-2},force='enemy'}) \
         u.commandable.set_command{type=defines.command.stop,distraction=defines.distraction.none} end end rcon.print(1)",
    )
    .await?;
    let got = until(
        server,
        "the turrets loaded",
        40,
        "local n={} for i,t in ipairs(storage.turrets) do n[i]=t.valid and t.get_item_count('firearm-magazine') or -1 end rcon.print(table.concat(n,' '))",
        |n| n.split(' ').all(|n| n.parse::<i32>().is_ok_and(|n| n > 1)),
    )
    .await?;
    println!("read\tarmstand\traid: turrets hold {got:?}");
    if got.is_err() {
        bad.push(format!("armstand raid: the turrets hold {got:?}"));
    }
    Ok(())
}

/// Power armor in a machine without power, heavy armor in the chest: the heavy one is put on, and at once.
async fn powerless(server: &Server, feed: &mut Feed, bad: &mut Vec<String>) -> R<()> {
    stage(
        server,
        feed,
        "{}",
        "{{'heavy-armor',1}}",
        "power-armor",
        true,
    )
    .await?;
    modl(server, "for _,x in pairs(game.surfaces[1].find_entities_filtered{name='electric-energy-interface'}) do x.destroy() end rcon.print(1)").await?;
    wait_ticks(server, 60).await?;
    let craft = modl(server, "rcon.print(tostring(storage.stand.is_crafting()))").await?;
    tool(feed, "defense", json!({"action": "arm"})).await?;
    let got = until(server, "no power", 20, AT, |at| at == "idle").await?;
    let worn = modl(server, WORN).await?.trim().to_string();
    println!(
        "read\tarmstand\tno power (crafting {}): {got:?}, {worn}",
        craft.trim()
    );
    if craft.trim() != "true" || got.is_err() || !worn.starts_with("heavy-armor") {
        bad.push(format!("armstand no power: {got:?}, {worn}"));
    }
    Ok(())
}

/// An arm takes what the machine makes: nothing to wait for.
async fn emptied(server: &Server, feed: &mut Feed, bad: &mut Vec<String>) -> R<()> {
    stage(server, feed, "{}", GUN, "firearm-magazine", true).await?;
    modl(
        server,
        "local e=storage.engineers[0].entity local s=e.surface s.create_entity{name='steel-chest',position={9.5,0.5},force=e.force} \
         assert(s.create_entity{name='inserter',position={8.5,0.5},direction=defines.direction.west,force=e.force}) rcon.print(1)",
    )
    .await?;
    wait_ticks(server, 60).await?;
    tool(feed, "defense", json!({"action": "arm"})).await?;
    let got = until(server, "an arm empties it", 20, AT, |at| at == "idle").await?;
    let taken = modl(
        server,
        "rcon.print(tostring(mod('feeders').emptied(storage.stand)))",
    )
    .await?;
    println!("read\tarmstand\temptied ({}): {got:?}", taken.trim());
    if got.is_err() || taken.trim() != "true" {
        bad.push(format!("armstand emptied ({}): {got:?}", taken.trim()));
    }
    Ok(())
}

/// A clear somebody asked for arms from the chest and stands at no machine.
async fn clearing(server: &Server, feed: &mut Feed, bad: &mut Vec<String>) -> R<()> {
    stage(server, feed, "{}", GUN, "firearm-magazine", true).await?;
    server
        .lua("assert(game.surfaces[1].create_entity{name='biter-spawner',position={0,120},force='enemy'}) rcon.print(1)")
        .await?;
    let started = tool(feed, "clear", json!({"x": 0, "y": 120})).await?;
    let got = modl(
        server,
        "local j=storage.engineers[0].job local n=0 for _,st in ipairs(j and j.defense=='arm' and j.steps or {}) do if st.action=='collect' then n=n+1 end end \
         rcon.print((j and j.defense or 'no arming')..' '..n)",
    )
    .await?;
    println!("read\tarmstand\tclear: {}", got.trim());
    if got.trim() != "arm 0" {
        bad.push(format!("armstand clear: {}: {started}", got.trim()));
    }
    feed.game.tool("stop", json!({})).await?;
    Ok(())
}

/// A chest of its own that keeps what a machine is fed from it: the wait goes round the machines, not through that.
async fn keeps(server: &Server, feed: &mut Feed, bad: &mut Vec<String>) -> R<()> {
    stage(server, feed, "{}", GUN, "firearm-magazine", true).await?;
    modl(
        server,
        "local r=storage.engineers[0] local e=r.entity local s=e.surface \
         local function put(n,x,y,d) local m=assert(s.create_entity{name=n,position={x,y},direction=d,force=e.force},n) r.built[m.unit_number]=m return m end \
         local c=put('steel-chest',0.5,6.5) c.insert{name='firearm-magazine',count=100} storage.kept=c \
         put('inserter',0.5,7.5,defines.direction.north) put('assembling-machine-2',0.5,9.5).set_recipe('piercing-rounds-magazine') r.own_view=nil rcon.print(1)",
    )
    .await?;
    wait_ticks(server, 60).await?;
    if !waiting(server, feed).await? {
        bad.push("armstand keeps: it never waited".into());
        return Ok(());
    }
    // (What it fetches of the machine's is ready in seconds; the whole wait is a minute.)
    let got = until(server, "the wait over", 90, AT, |at| at == "idle").await?;
    let left = modl(
        server,
        "rcon.print(storage.kept.get_item_count('firearm-magazine'))",
    )
    .await?;
    println!("read\tarmstand\tkeeps: {} left, {got:?}", left.trim());
    if left.trim() != "100" {
        bad.push(format!("armstand keeps: {} of 100 left", left.trim()));
    }
    Ok(())
}

pub(super) async fn scenes(server: &Server, feed: &mut Feed, bad: &mut Vec<String>) -> R<()> {
    walk(server, feed, bad).await?;
    behind(server, feed, bad).await?;
    raided(server, feed, bad).await?;
    powerless(server, feed, bad).await?;
    emptied(server, feed, bad).await?;
    clearing(server, feed, bad).await?;
    keeps(server, feed, bad).await?;
    // (The next case's world is arming's bare one again.)
    modl(server, "storage.tasks=nil storage.engineers[0].built={} for _,x in pairs(game.surfaces[1].find_entities_filtered{}) do if x.valid and x.type~='character' then x.destroy() end end rcon.print(1)").await?;
    Ok(())
}

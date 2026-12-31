use super::siege_guns::laid_over;
use super::*;

/// A worm's splash laid under the body in the middle of a siege, the turrets loaded, no unit about and the nest held still (it
/// can't die meanwhile): watched every tick for seven seconds, then the nest is let die (still disabled, a worm at no health is never removed), with the rockets spent on it given back. `then`: what else is done as it is laid.
async fn laid(server: &Server, case: &str, then: &str) -> R<Value> {
    let set = format!(
        "local r=storage.engineers[0] local e=r.entity local j=r.job if not (j and j.stage=='siege_fire') then rcon.print('') return end \
        local s=e.surface for _,u in pairs(s.find_entities_filtered{{type='unit',force='enemy'}}) do u.destroy() end \
        local held=s.find_entities_filtered{{type={{'unit-spawner','turret'}},force='enemy'}} for _,n in ipairs(held) do n.disabled_by_script=true n.destructible=false end \
        storage.last=j.group[1] e.health=e.max_health local p={{x=e.position.x,y=e.position.y}} {then} \
        for dx=-1,1 do for dy=-1,1 do s.create_entity{{name='acid-splash-fire-worm-big',position={{p.x+dx,p.y+dy}},force='enemy'}} end end \
        local function d(a,b) return math.sqrt((a.x-b.x)^2+(a.y-b.y)^2) end \
        local function worm() local n=1e9 for _,w in ipairs(held) do if w.valid and w.type=='turret' then n=math.min(n,d(e.position,w.position)) end end return n end \
        local a={{t=0,inside=0,out=-1,low=e.health,walked=0,turret=1e9,worm_then=worm(),worm=0,stage='',shot=0}} storage.acid=a \
        script.on_nth_tick(1,function() a.t=a.t+1 if e.valid then a.low=math.min(a.low,e.health) \
          if s.count_entities_filtered{{type='fire',position=e.position,radius=1.6}}>0 then a.inside=a.inside+1 \
          elseif a.out<0 then a.out=a.t a.walked=d(p,e.position) a.worm=worm() a.stage=r.job and r.job.stage or '' \
            for _,t in ipairs(s.find_entities_filtered{{name='gun-turret'}}) do a.turret=math.min(a.turret,d(e.position,t.position)) end \
          elseif e.shooting_state.state~=defines.shooting.not_shooting then a.shot=a.shot+1 end end \
          if a.t>=420 then for _,n in ipairs(held) do if n.valid then n.destructible=true n.disabled_by_script=false end end e.insert{{name='rocket',count=60}} script.on_nth_tick(1,nil) end end) rcon.print('laid')"
    );
    let (done, _, last, ended) = laid_over(server, case, &set).await?;
    let got = server
        .mod_lua("rcon.print(helpers.table_to_json(storage.acid))")
        .await?;
    let a: Value = serde_json::from_str(got.trim()).unwrap_or_default();
    println!("{case}: {}", got.trim());
    check!(
        case,
        done && last == "0",
        "the siege goes on to its end: nest left {last}, {ended}"
    );
    Ok(a)
}

/// In the fire of its siege it steps off the splash, by its turrets and no nearer the worm than the stand's rule, and fires on.
pub(super) async fn siege_acid(server: &Server) -> R<()> {
    let case = "defense/siegeacid";
    let a = laid(server, case, "").await?;
    let n = |k: &str| a[k].as_f64().unwrap_or(-1.0);
    check!(
        case,
        n("inside") <= 90.0 && n("out") >= 0.0 && n("walked") <= 6.0 && a["stage"] == "siege_fire",
        "off the splash by a short way, the siege still on: {a}"
    );
    check!(
        case,
        n("turret") <= 10.0 && n("worm") >= n("worm_then").min(30.0) && n("shot") > 0.0,
        "by its turrets, out of the worm's reach, still firing: {a}"
    );
    Ok(())
}

/// The same where only biters are waited for after the shells, with no safe spot set and none near: it steps out and waits on.
pub(super) async fn guard_acid(server: &Server) -> R<()> {
    let case = "defense/guardacid";
    let a = laid(
        server,
        case,
        "j.stage='guard' j.guard_since,j.quiet_since,j.safe=game.tick,game.tick,nil",
    )
    .await?;
    check!(
        case,
        a["inside"].as_f64().unwrap_or(1e9) <= 90.0 && a["stage"] == "guard",
        "out of the splash, still on guard: {a}"
    );
    Ok(())
}

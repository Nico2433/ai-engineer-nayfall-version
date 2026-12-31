//! Fighting from a vehicle.
use super::*;

pub(super) struct Fight {
    pub(super) ended: Value,
    pub(super) refused: String,
    pub(super) left: f64,
    pub(super) low: f64,
    pub(super) mind: f64,
    pub(super) hull_ticks: f64,
    pub(super) home: f64,
    pub(super) seated: f64,
    pub(super) beside: f64,
    pub(super) before: Value,
    pub(super) after: Value,
}

impl Fight {
    /// How many of `name` were spent (slots, trunk and pack together).
    pub(super) fn used(&self, name: &str) -> f64 {
        self.before[name].as_f64().unwrap_or(0.0) - self.after[name].as_f64().unwrap_or(0.0)
    }
}

/// Buildings of ours on the way to a wide group, out of every worm's reach (only the vehicle can hurt them): walls, a chest, a turret. What a vehicle takes of their health is measured.
pub(super) const OWN: &str = "storage.own={} for _,n in ipairs({{'stone-wall',14,-9},{'stone-wall',14,9},{'stone-wall',20,0},{'wooden-chest',10,-14},{'gun-turret',8,14},{'stone-wall',24,10}}) do storage.own[#storage.own+1]=s.create_entity{name=n[1],position={n[2],n[3]},force='player'} end";
/// Forty spawners in a grid (14 tiles apart) and three medium worms: a group nobody finishes quickly.
pub(super) const HUGE: &str = "(function() local t={} for i=0,5 do for j=0,6 do if (i+j)%7~=3 or j==0 then t[#t+1]={'biter-spawner',60+i*14,-42+j*14} end end end t[#t+1]={'medium-worm-turret',54,0} t[#t+1]={'medium-worm-turret',100,-30} t[#t+1]={'medium-worm-turret',100,30} return t end)()";
pub(super) const BIG: &str = "{{'biter-spawner',60,-8},{'biter-spawner',60,8},{'biter-spawner',68,0},{'spitter-spawner',52,0},{'medium-worm-turret',56,-12},{'medium-worm-turret',56,12},{'medium-worm-turret',72,6}}";
/// Nine spawners and six medium worms over 45 tiles by 45.
pub(super) const WIDE: &str = "{{'biter-spawner',62,-18},{'biter-spawner',62,-6},{'biter-spawner',62,6},{'biter-spawner',62,18},{'biter-spawner',78,-12},{'biter-spawner',78,0},{'biter-spawner',78,12},{'spitter-spawner',94,-6},{'biter-spawner',94,6},\
    {'medium-worm-turret',56,-22},{'medium-worm-turret',56,0},{'medium-worm-turret',56,22},{'medium-worm-turret',86,-20},{'medium-worm-turret',86,20},{'medium-worm-turret',100,0}}";

/// What the engineer and its vehicle hold of each ammo: slots, trunk and pack.
pub(super) const HELD: &str = "local e=game.surfaces[1].find_entities_filtered{type='character'}[1] local v=game.surfaces[1].find_entities_filtered{type={'car','spider-vehicle'}}[1] \
    local t={} for _,n in ipairs{'rocket','explosive-rocket','cannon-shell','explosive-cannon-shell'} do t[n]=e.get_item_count(n)+(v and v.get_item_count(n) or 0) end \
    for k,vv in pairs(t) do if vv==0 then t[k]=nil end end rcon.print(helpers.table_to_json(t))";

/// What a fight is set up with: what isn't said is left out.
#[derive(Default)]
pub(super) struct Scene<'a> {
    pub vehicle: &'a str,
    /// In the vehicle's ammo slots.
    pub items: &'a [(&'a str, u32)],
    /// A wall of ours here (`BESIDE` the vehicle, or `BY_NEST`).
    pub wall: Option<(i32, i32)>,
    pub trunk: &'a [(&'a str, u32)],
    /// The nest of `WIDE`, or of `HUGE`, not the big one.
    pub wide: bool,
    pub huge: bool,
    pub drain: bool,
    /// Once the nests are dead the vehicle is put 19 tiles from where it started, heading away at full speed.
    pub passing: bool,
}

/// Within an explosive round's blast of the vehicle as it starts; and of the nearest spawner of `BIG`, 60 tiles off.
pub(super) const BESIDE: (i32, i32) = (8, 8);
pub(super) const BY_NEST: (i32, i32) = (56, 0);

/// A big nest 60 tiles off (four spawners, three medium worms), the engineer with `vehicle` beside it and `items`, `clear` to the end.
pub(super) async fn fight(server: &Server, feed: &mut Feed, scene: Scene<'_>) -> R<Fight> {
    let Scene {
        vehicle,
        items,
        wall,
        trunk,
        wide,
        huge,
        drain,
        passing,
    } = scene;
    let give: String = items
        .iter()
        .map(|(n, c)| format!("{{'{n}',{c}}}"))
        .collect::<Vec<_>>()
        .join(",");
    let owner = OWNER_NEST.load(std::sync::atomic::Ordering::SeqCst);
    println!("== {vehicle} with {items:?}");
    server.lua("game.speed=1 rcon.print(1)").await?;
    let setup = server
        .lua(&format!(
            "local s=game.surfaces[1] local e={E} for _,x in pairs(s.find_entities_filtered{{force='enemy'}}) do x.destroy() end \
             for _,x in pairs(s.find_entities_filtered{{force='player'}}) do if x.valid and x.type~='character' then x.destroy() end end \
             storage.own=nil game.forces.enemy.set_evolution_factor(0.4,s) e.clear_items_inside() e.teleport({{0,0}}) e.health=e.max_health \
             e.get_inventory(defines.inventory.character_armor).insert{{name='heavy-armor'}} e.insert{{name='coal',count=50}} for _,i in ipairs({{{give}}}) do e.insert{{name=i[1],count=i[2]}} end \
             s.create_entity{{name='{vehicle}',position={{4,6}},force='player'}} {wall} {own} \
             storage.nest={{}} for _,n in ipairs({layout}) do \
             storage.nest[#storage.nest+1]=s.create_entity{{name=n[1],position={{n[2],n[3]}},force='enemy'}} end \
             for i=1,12 do s.create_entity{{name=(i%2==0) and 'medium-biter' or 'small-biter',position={{58+i%4*3,-10+i*2}},force='enemy'}} end rcon.print(#storage.nest)",
            layout = if owner { OWNER_LAYOUT } else if huge { HUGE } else if wide { WIDE } else { BIG },
            own = if wide { OWN } else { "" },
            wall = if owner { OWNER_CHEST.to_string() } else { wall.map_or_else(String::new, |(x, y)| format!("storage.wall=s.create_entity{{name='stone-wall',position={{{x},{y}}},force='player'}}")) }
        ))
        .await?;
    if owner {
        println!("setup: {setup}");
        check_eq!(
            "defense/vehammo",
            setup.trim(),
            "128",
            "the owner's nest was made (119 spawners and 9 worms): {setup}"
        );
        let chest = server.mod_lua("local c=game.surfaces[1].find_entities_filtered{name='steel-chest'}[1] mod('memory').designate(storage.engineers[0], c, 'kit') rcon.print(c.get_item_count('exoskeleton-equipment'))").await?;
        check_eq!(
            "defense/vehammo",
            chest.trim(),
            "19",
            "the equipment is in the kit chest: {chest}"
        );
        // A spawner made by script has no defenders; a real one holds up to 7 (119 x 7 = the 833 units the estimate counts): put them round each.
        let units = server
            .lua("local s=game.surfaces[1] local n=0 for _,t in ipairs(storage.nest) do if t.valid and t.type=='unit-spawner' then for k=1,7 do if s.create_entity{name='medium-biter',position={t.position.x+3+(k%3),t.position.y+3+math.floor(k/3)},force='enemy'} then n=n+1 end end end end rcon.print(n)")
            .await?;
        println!("owner units: {units}");
        check_eq!(
            "defense/vehammo",
            units.trim(),
            "833",
            "the spawners' defenders were put round them: {units}"
        );
    }
    for (n, c) in trunk {
        server.lua(&format!("game.surfaces[1].find_entities_filtered{{type={{'car','spider-vehicle'}}}}[1].insert{{name='{n}',count={c}}} rcon.print(1)")).await?;
    }
    if owner {
        // The grid is fitted by arm itself from the chest (equipment, 19 of each kind), as in the game; what it ended with is printed.
        let done = feed.count("job_done");
        let arm = feed.game.tool("defense", json!({"action": "arm"})).await?;
        println!("owner arm: {} {}", arm.ok, arm.error);
        feed.until(server, "the arm", 300.0, |f| f.count("job_done") > done)
            .await
            .ok();
        let grid = server.lua("local v=game.surfaces[1].find_entities_filtered{type='spider-vehicle'}[1] local t={} for _,q in ipairs(v.grid.equipment) do t[q.name]=(t[q.name] or 0)+1 end local o={} for k,n in pairs(t) do o[#o+1]=k..' x'..n end table.sort(o) rcon.print(table.concat(o,', '))").await?;
        println!("owner grid: {grid}");
        check!(
            "defense/vehammo",
            !grid.trim().is_empty(),
            "arm fitted the spidertron's grid from the chest: {grid}"
        );
    }
    let before = server.lua_json(HELD).await?;
    server
        .lua(
            "storage.low=1 storage.mind=1e9 storage.hull_ticks=0 storage.fight_ticks=0 storage.hull=nil storage.slow=0 storage.stops=0 storage.was_stopped=false \
             local function cross(o,a,b) return (a.x-o.x)*(b.y-o.y)-(a.y-o.y)*(b.x-o.x) end \
             local function hull(pts) table.sort(pts,function(a,b) if a.x~=b.x then return a.x<b.x end return a.y<b.y end) local h={} \
             for _,p in ipairs(pts) do while #h>=2 and cross(h[#h-1],h[#h],p)<=0 do h[#h]=nil end h[#h+1]=p end local t=#h+1 \
             for i=#pts-1,1,-1 do local p=pts[i] while #h>=t and cross(h[#h-1],h[#h],p)<=0 do h[#h]=nil end h[#h+1]=p end h[#h]=nil return h end \
             script.on_nth_tick(1,function() local v=game.surfaces[1].find_entities_filtered{type={'car','spider-vehicle'}}[1] if not (v and v.valid and v.get_driver()) then return end \
             storage.low=math.min(storage.low,v.health/v.max_health) local p=v.position local pts={} local near=1e9 \
             for _,t in ipairs(storage.nest) do if t.valid then pts[#pts+1]={x=t.position.x,y=t.position.y} local d=math.sqrt((t.position.x-p.x)^2+(t.position.y-p.y)^2) if d<near then near=d end end end \
             if game.tick%90==0 and #pts==0 then storage.path=storage.path or {} storage.path[#storage.path+1]=string.format('%d (%d,%d) home sp %.2f',game.tick,p.x,p.y,v.speed) end if #pts==0 then return end storage.fight_ticks=storage.fight_ticks+1 local sp=math.abs(v.speed) if sp<0.07 then storage.slow=storage.slow+1 end if sp<0.02 and not storage.was_stopped then storage.stops=storage.stops+1 storage.was_stopped=true elseif sp>=0.04 then storage.was_stopped=false end if near<storage.mind then storage.mind=near end if near<8 and game.tick%20==0 then storage.close=storage.close or {} if #storage.close<30 then storage.close[#storage.close+1]=string.format('%d (%d,%d) %.1f sp %.2f n=%d',game.tick,p.x,p.y,near,v.speed,#pts) end end if game.tick%90==0 then storage.path=storage.path or {} storage.path[#storage.path+1]=string.format('%d (%d,%d) %.1f sp %.2f',game.tick,p.x,p.y,near,v.speed) end \
             if game.tick%30==0 or not storage.hull then storage.hull=#pts>=3 and hull(pts) or {} end local h=storage.hull local inside=#h>=3 \
             for i=1,#h do local a,b=h[i],h[i%#h+1] if cross(a,b,p)<0 then inside=false break end end if inside then storage.hull_ticks=storage.hull_ticks+1 end end) rcon.print(1)",
        )
        .await?;
    if drain {
        server
            .lua("storage.drain_at=game.tick+900 script.on_nth_tick(60,function() if game.tick>=storage.drain_at then script.on_nth_tick(60,nil) \
                  local v=game.surfaces[1].find_entities_filtered{type={'car','spider-vehicle'}}[1] local c=v.get_driver() if c and c.object_name=='LuaPlayer' then c=c.character end if not c then local ch=game.surfaces[1].find_entities_filtered{type='character'}[1] c=ch end \
                  for _,n in ipairs{'cannon-shell','explosive-cannon-shell'} do if c then c.remove_item{name=n,count=1000} end v.remove_item{name=n,count=1000} end end end) rcon.print(1)")
            .await?;
    }
    if passing {
        server
            .lua("script.on_nth_tick(2,function() for _,t in ipairs(storage.nest) do if t.valid then return end end \
                  local s=game.surfaces[1] local v=s.find_entities_filtered{type='car'}[1] if not v.get_driver() then return end script.on_nth_tick(2,nil) \
                  for _,u in pairs(s.find_entities_filtered{force='enemy',type='unit'}) do u.destroy() end v.teleport({23,6}) v.orientation=0.25 v.speed=0.23 storage.passed=true end) storage.passed=nil rcon.print(1)")
            .await?;
    }
    if wide {
        // Who hurts our buildings: the hook for a vehicle's impacts is wrapped (calls and damage), and each building's health drop is put
        // to the vehicle when it is within 7 tiles of it, else to the enemies.
        modl(server, "local D=mod('defense') storage.vh={list={}} if not D.vh_wrapped then D.vh_wrapped=true local f=D.vehicle_hit D.vehicle_hit=function(en,ev) local l=storage.vh.list l[#l+1]='tank-impact '..en.name..' '..math.floor(ev.final_damage_amount or 0) return f(en,ev) end \
            local g=D.note_attack D.note_attack=function(en,...) local l=storage.vh.list if #l<80 then l[#l+1]='enemy-attack '..en.name end return g(en,...) end end rcon.print(1)").await?;
    }
    let (done, failed) = (feed.count("job_done"), feed.count("job_failed"));
    let started = feed
        .game
        .tool("clear", json!({"x": if owner { 175 } else { 75 }, "y": 0, "radius": if owner { 100 } else { 60 }}))
        .await?;
    println!(
        "clear: ok {} {} {}",
        started.ok, started.error, started.result
    );
    let mut ended = Value::Null;
    if started.ok {
        server.lua("game.speed=5 rcon.print(1)").await?;
        let waited = feed
            .until(server, "the clear job", 500.0, |f| {
                f.count("job_done") > done || f.count("job_failed") > failed
            })
            .await;
        server.lua("game.speed=1 rcon.print(1)").await?;
        if waited.is_err() {
            println!(
                "the job at the timeout: {}",
                server
                    .mod_lua("local r=storage.engineers[0] local j=r.job rcon.print(j and (j.kind..' stage '..tostring(j.stage)..' since '..tostring(j.since)..' now '..game.tick..' alive '..#(j.group or {})..' desc '..tostring(j.describe)) or 'no job')")
                    .await?
            );
        }
        waited?;
        ended = if feed.count("job_failed") > failed {
            feed.of("job_failed")
                .last()
                .map(|e| e["data"].clone())
                .unwrap_or_default()
        } else {
            feed.of("job_done")
                .last()
                .map(|e| e["data"].clone())
                .unwrap_or_default()
        };
    }
    println!("ended: {ended}");
    server
        .lua("script.on_nth_tick(1,nil) rcon.print(1)")
        .await?;
    let after = server.lua_json(HELD).await?;
    let left = num(
        server,
        "local n=0 for _,t in ipairs(storage.nest) do if t.valid then n=n+1 end end rcon.print(n)",
    )
    .await?;
    let low = num(server, "rcon.print(storage.low)").await?;
    let trace = server.lua("local lost=0 for _,t in ipairs(storage.own or {}) do lost=lost+(t.valid and (t.max_health-t.health) or 1e4) end local gone={} for i,t in ipairs(storage.own or {}) do if not t.valid then gone[#gone+1]=i end end print('destroyed own #'..table.concat(gone,',')) rcon.print(math.floor(storage.mind*10)/10 ..' '..storage.hull_ticks..' '..storage.fight_ticks..' '..storage.slow..' '..storage.stops..' '..math.floor(lost))").await?;
    if crate::case::selector("VA_TRACE").is_some() {
        println!(
            "close: {}",
            server
                .lua("rcon.print(table.concat(storage.close or {},' | ')) storage.close=nil")
                .await?
        );
        println!(
            "path: {}",
            server
                .lua("rcon.print(table.concat(storage.path or {},' | ')) storage.path=nil")
                .await?
        );
    }
    if wide {
        println!("blame: {}", modl(server, "local t={} for _,x in ipairs(storage.vh.list) do t[x]=(t[x] or 0)+1 end local o={} for k,n in pairs(t) do o[#o+1]=k..' x'..n end table.sort(o) local gone={} for i,t in ipairs(storage.own or {}) do if not t.valid then gone[#gone+1]=i end end rcon.print(table.concat(o,'; ')..' | destroyed own #'..table.concat(gone,','))").await?);
    }
    let homed: Vec<f64> = server
        .lua("local s=game.surfaces[1] local v=s.find_entities_filtered{type={'car','spider-vehicle'}}[1] local c=s.find_entities_filtered{type='character'}[1] \
              if not (v and c) then rcon.print('1e9 1 1e9') return end local function d(a,b) return math.sqrt((a.x-b.x)^2+(a.y-b.y)^2) end \
              rcon.print(d(v.position,{x=4,y=6})..' '..(c.vehicle and 1 or 0)..' '..d(c.position,v.position))")
        .await?
        .split_whitespace()
        .filter_map(|v| v.parse().ok())
        .collect();
    println!("own: {}", server.lua("local gone={} for i,t in ipairs(storage.own or {}) do gone[#gone+1]=i..(t.valid and ('=ok '..math.floor(t.health)) or '=destroyed') end rcon.print(table.concat(gone,' '))").await?);
    let nums: Vec<f64> = trace
        .split_whitespace()
        .filter_map(|v| v.parse().ok())
        .collect();
    println!(
        "left {left}, lowest vehicle health {low:.2}, closest to a living nest or worm / ticks inside the hull / ticks fighting / ticks under 30% of top speed / stops / own structure health lost: {trace}, held before {before}, after {after}"
    );
    Ok(Fight {
        ended,
        refused: if started.ok {
            String::new()
        } else {
            started.error
        },
        left,
        low,
        mind: nums.first().copied().unwrap_or(0.0),
        hull_ticks: nums.get(1).copied().unwrap_or(0.0),
        home: homed.first().copied().unwrap_or(1e9),
        seated: homed.get(1).copied().unwrap_or(1.0),
        beside: homed.get(2).copied().unwrap_or(1e9),
        before,
        after,
    })
}

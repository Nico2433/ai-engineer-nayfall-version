use super::*;

/// What a vehicle's guns do with the several ammos the engineer holds (0.2.79): a big nest against a spidertron with a few plain
/// rockets and many explosive ones (and the reverse), ammo that can't be used (the refusal names it and why), and a tank with mixed
/// shells. `CASE=vehammo`, `VA=<name,name>` runs some.
pub(super) async fn vehammo(server: &Server) -> R<()> {
    let mut feed = Feed::new(server.game("defense-vehammo"));
    server.lua("rcon.print(1)").await?;
    server.lua("rcon.print(1)").await?;
    server.lua(&flat(200, true)).await?;
    server
        .lua("local f=game.forces.player f.research_all_technologies() rcon.print(1)")
        .await?;
    feed.game.test_spawn(Some((0.0, 0.0)), None, None).await?;
    feed.poll().await?;
    set_kit(server, false).await?;
    let only = std::env::var("VA").ok();
    let want = |n: &str| only.as_deref().is_none_or(|v| v.split(',').any(|c| c == n));
    // (arms.pick judges the plain rocket the better one against this nest, so it goes first; the explosive ones carry on when it is
    // spent. In the reverse stock the few explosive ones stay: the best kind at each refill is what is fired.)
    for (name, items, must) in [
        (
            "spider-few-plain",
            [("rocket", 12), ("explosive-rocket", 200)],
            vec!["rocket", "explosive-rocket"],
        ),
        (
            "spider-few-explosive",
            [("explosive-rocket", 12), ("rocket", 200)],
            vec!["rocket"],
        ),
    ] {
        if !want(name) {
            continue;
        }
        let f = fight(server, &mut feed, "spidertron", &items, false, &[]).await?;
        check!(
            "defense/vehammo",
            f.left == 0.0,
            "{name}: the nest falls ({} left): {}",
            f.left,
            f.ended
        );
        for kind in must {
            check!(
                "defense/vehammo",
                f.used(kind) > 0.0,
                "{name}: {kind} is fired ({})",
                f.used(kind)
            );
        }
        check!(
            "defense/vehammo",
            f.low > 0.4,
            "{name}: it comes out with health ({:.0}% at the lowest)",
            f.low * 100.0
        );
    }
    if want("spider-trunk") {
        // Rockets put into the spidertron itself (its trunk), none left in the pack: the guns are fed from there.
        let f = fight(
            server,
            &mut feed,
            "spidertron",
            &[("rocket", 5)],
            false,
            &[("explosive-rocket", 200)],
        )
        .await?;
        check!(
            "defense/vehammo",
            f.left == 0.0,
            "trunk: the nest falls ({} left): {}",
            f.left,
            f.ended
        );
        check!(
            "defense/vehammo",
            f.used("explosive-rocket") > 0.0,
            "trunk: its explosive rockets are fired ({})",
            f.used("explosive-rocket")
        );
    }
    if want("spider-unusable") {
        // Only explosive rockets, and a wall of ours beside the spidertron: nothing it may fire. It says what it holds and why not.
        let f = fight(
            server,
            &mut feed,
            "spidertron",
            &[("explosive-rocket", 60)],
            true,
            &[],
        )
        .await?;
        check!(
            "defense/vehammo",
            f.refused.contains("explosive-rocket") && f.refused.contains("stone-wall"),
            "only unusable ammo: the refusal names what it holds and what it would hit: {}",
            f.refused
        );
    }
    if want("tank-mixed") {
        let f = fight(
            server,
            &mut feed,
            "tank",
            &[("cannon-shell", 10), ("explosive-cannon-shell", 80)],
            false,
            &[],
        )
        .await?;
        check!(
            "defense/vehammo",
            f.left == 0.0,
            "tank: the nest falls ({} left): {}",
            f.left,
            f.ended
        );
        check!(
            "defense/vehammo",
            f.used("cannon-shell") + f.used("explosive-cannon-shell") > 10.0,
            "tank: it goes on with the other shells ({} {})",
            f.used("cannon-shell"),
            f.used("explosive-cannon-shell")
        );
    }
    Ok(())
}

struct Fight {
    ended: Value,
    refused: String,
    left: f64,
    low: f64,
    before: Value,
    after: Value,
}

impl Fight {
    /// How many of `name` were spent (slots, trunk and pack together).
    fn used(&self, name: &str) -> f64 {
        self.before[name].as_f64().unwrap_or(0.0) - self.after[name].as_f64().unwrap_or(0.0)
    }
}

/// What the engineer and its vehicle hold of each ammo: slots, trunk and pack.
const HELD: &str = "local e=game.surfaces[1].find_entities_filtered{type='character'}[1] local v=game.surfaces[1].find_entities_filtered{type={'car','spider-vehicle'}}[1] \
    local t={} for _,n in ipairs{'rocket','explosive-rocket','cannon-shell','explosive-cannon-shell'} do t[n]=e.get_item_count(n)+(v and v.get_item_count(n) or 0) end \
    for k,vv in pairs(t) do if vv==0 then t[k]=nil end end rcon.print(helpers.table_to_json(t))";

/// A big nest 60 tiles off (four spawners, three medium worms), the engineer with `vehicle` beside it and `items`, `clear` to the end.
/// `wall`: a wall of ours beside the vehicle, within an explosive round's blast.
async fn fight(
    server: &Server,
    feed: &mut Feed,
    vehicle: &str,
    items: &[(&str, u32)],
    wall: bool,
    trunk: &[(&str, u32)],
) -> R<Fight> {
    let give: String = items
        .iter()
        .map(|(n, c)| format!("{{'{n}',{c}}}"))
        .collect::<Vec<_>>()
        .join(",");
    println!("== {vehicle} with {items:?}");
    server.lua("game.speed=1 rcon.print(1)").await?;
    server
        .lua(&format!(
            "local s=game.surfaces[1] local e={E} for _,x in pairs(s.find_entities_filtered{{force='enemy'}}) do x.destroy() end \
             for _,x in pairs(s.find_entities_filtered{{force='player'}}) do if x.valid and x.type~='character' then x.destroy() end end \
             game.forces.enemy.set_evolution_factor(0.4,s) e.clear_items_inside() e.teleport({{0,0}}) e.health=e.max_health \
             e.get_inventory(defines.inventory.character_armor).insert{{name='heavy-armor'}} e.insert{{name='coal',count=50}} for _,i in ipairs({{{give}}}) do e.insert{{name=i[1],count=i[2]}} end \
             s.create_entity{{name='{vehicle}',position={{4,6}},force='player'}} {wall} \
             storage.nest={{}} for _,n in ipairs({{{{'biter-spawner',60,-8}},{{'biter-spawner',60,8}},{{'biter-spawner',68,0}},{{'spitter-spawner',52,0}},\
             {{'medium-worm-turret',56,-12}},{{'medium-worm-turret',56,12}},{{'medium-worm-turret',72,6}}}}) do \
             storage.nest[#storage.nest+1]=s.create_entity{{name=n[1],position={{n[2],n[3]}},force='enemy'}} end \
             for i=1,12 do s.create_entity{{name=(i%2==0) and 'medium-biter' or 'small-biter',position={{58+i%4*3,-10+i*2}},force='enemy'}} end rcon.print(#storage.nest)",
            wall = if wall { "s.create_entity{name='stone-wall',position={8,8},force='player'}" } else { "" }
        ))
        .await?;
    for (n, c) in trunk {
        server.lua(&format!("game.surfaces[1].find_entities_filtered{{type={{'car','spider-vehicle'}}}}[1].insert{{name='{n}',count={c}}} rcon.print(1)")).await?;
    }
    let before = server.lua_json(HELD).await?;
    server
        .lua(
            "storage.low=1 script.on_nth_tick(1,function() local v=game.surfaces[1].find_entities_filtered{type={'car','spider-vehicle'}}[1] if v and v.valid and v.get_driver() then storage.low=math.min(storage.low,v.health/v.max_health) end end) rcon.print(1)",
        )
        .await?;
    let (done, failed) = (feed.count("job_done"), feed.count("job_failed"));
    let started = feed.game.tool("clear", json!({"x": 62, "y": 0})).await?;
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
    println!("left {left}, lowest vehicle health {low:.2}, held before {before}, after {after}");
    Ok(Fight {
        ended,
        refused: if started.ok {
            String::new()
        } else {
            started.error
        },
        left,
        low,
        before,
        after,
    })
}

//! With "Take from the force's production" on nobody is asked about the base's works: a chest an arm or a loader empties gives half of what
//! it holds, never its last stack, and none of the ammo or fuel an arm brings from it to a turret or a boiler. A chest nothing fills
//! and nothing empties is somebody's storage. With the setting off all of them are left alone.
use super::super::util::wait_ticks;
use super::scenes::{CLEAN, PRE, Scene, run};
use crate::server::Server;
use crate::{R, check};

const CRAFT: &str = "tool('craft',{recipe='iron-chest',count=5})";
const MANY: &str = "J.start(rec,'supply',{item='iron-plate',count=320})";

// (An arm that takes from the chest at 20.5,8.5: held still, so what lies there stays what it was. The loader moves
// what fits on itself.)
macro_rules! arm {
    ($n:literal) => {
        concat!(
            "chest(20.5,8.5,'iron-plate',",
            $n,
            ") put('burner-inserter',21.5,8.5,defines.direction.west).disabled_by_script=true put('transport-belt',22.5,8.5)"
        )
    };
}
const LOADER: &str = "chest(20.5,8.5,'iron-plate',400) assert(s.create_entity{name='loader-1x1',position={21.5,8.5},direction=defines.direction.east,type='output',force=f})";
const TURRET: &str = "chest(20.5,8.5,'firearm-magazine',150) put('burner-inserter',21.5,8.5,defines.direction.west).disabled_by_script=true put('gun-turret',23,8) own(rec,put('wooden-chest',5.5,10.5))";
const BOILER: &str = "chest(20.5,8.5,'coal',150) put('burner-inserter',21.5,8.5,defines.direction.west).disabled_by_script=true put('boiler',23.5,8) own(rec,put('wooden-chest',5.5,10.5))";

fn scenes() -> Vec<Scene> {
    let scene = |name, on, setup, act, want| Scene {
        name,
        on,
        setup,
        act,
        meanwhile: "",
        want,
    };
    vec![
        scene(
            "a chest an arm empties",
            true,
            arm!(400),
            CRAFT,
            &[
                "at(20.5,8.5)<400 and at(20.5,8.5)>=200",
                "e.get_item_count('iron-chest')==5",
            ],
        ),
        scene(
            "a chest a loader empties",
            true,
            LOADER,
            CRAFT,
            &[
                "at(20.5,8.5)<390 and at(20.5,8.5)>=190",
                "e.get_item_count('iron-chest')==5",
            ],
        ),
        scene(
            "more than its half",
            true,
            arm!(400),
            MANY,
            &[
                "at(20.5,8.5)==200",
                "said:find('Took 200 iron-plate',1,true)~=nil",
            ],
        ),
        scene(
            "a craft of more than its half",
            true,
            arm!(400),
            "tool('craft',{recipe='iron-chest',count=40})",
            &[
                "said:find('There is enough to be had for 25: ask for 25.',1,true)~=nil",
                "said:find('200 iron-plate in the chest at (20.5,8.5): the rest stays for what draws on it',1,true)~=nil",
                "said:find('ping it',1,true)==nil",
            ],
        ),
        scene(
            "its last stack",
            true,
            arm!(130),
            MANY,
            &["at(20.5,8.5)==100"],
        ),
        // (What the first took counts: no half of the half.)
        Scene {
            name: "a second order right after",
            on: true,
            setup: arm!(400),
            act: MANY,
            meanwhile: "if rec.job==nil and not T.two then T.two=true e.clear_items_inside() J.start(rec,'supply',{item='iron-plate',count=320}) end",
            want: &["T.two", "at(20.5,8.5)==200"],
        },
        scene(
            "a turret's chest",
            true,
            TURRET,
            "tool('insert',{item='firearm-magazine',count=10,x=5.5,y=10.5})",
            &[
                "at(20.5,8.5,'firearm-magazine')==150",
                "S.find(rec,'firearm-magazine','normal',10)==nil",
            ],
        ),
        scene(
            "a boiler's chest",
            true,
            BOILER,
            "tool('insert',{item='coal',count=10,x=5.5,y=10.5})",
            &[
                "at(20.5,8.5,'coal')==150",
                "said:find('it feeds a turret or a burner with it',1,true)~=nil",
            ],
        ),
        scene(
            "somebody's storage",
            true,
            "chest(20.5,8.5,'iron-plate',400)",
            CRAFT,
            &[
                "at(20.5,8.5)==400",
                "said:find('somebody\\'s storage: nothing fills or empties it: ping it if I may',1,true)~=nil",
            ],
        ),
        scene(
            "a chest an arm empties, with the setting off",
            false,
            arm!(400),
            CRAFT,
            &[
                "at(20.5,8.5)==400",
                "said:find('not mine to take: ping it, or turn on',1,true)~=nil",
            ],
        ),
    ]
}

pub(super) async fn cases(server: &Server) -> R<()> {
    run(server, "far-stock/works", &scenes()).await?;
    halves(server).await
}

/// What the chest at 20.5,8.5 holds, and the orders for 300 plates from it, with an empty pack: how many the hand took and left.
async fn order(server: &Server) -> R<(i64, i64)> {
    server
        .lua(&format!("{PRE} e.clear_items_inside() e.teleport({{0,0}}) storage.events={{}} J.start(rec,'supply',{{item='iron-plate',count=300}}) rcon.print(1)"))
        .await?;
    for _ in 0..60 {
        wait_ticks(server, 60).await?;
        if server
            .lua(&format!("{PRE} rcon.print(tostring(rec.job==nil))"))
            .await?
            .trim()
            == "true"
        {
            break;
        }
    }
    // (By the receipt: the loader goes on by itself, and the engineer's own kit may use some of the plates at once.)
    let said = server
        .lua_json(&format!("{PRE} local took,left=0 for _,x in ipairs(storage.events) do if x.kind=='job_done' then for n,l in helpers.table_to_json(x.data):gmatch('Took (%d+) iron%-plate .-; (%d+) remain') do took=took+n left=tonumber(l) end end end rcon.print(helpers.table_to_json({{took=took,left=left or at(20.5,8.5)}}))"))
        .await?;
    println!("halves: {said}");
    Ok((
        said["took"].as_i64().unwrap_or(-1),
        said["left"].as_i64().unwrap_or(-1),
    ))
}

/// `minutes` go by, `puts` done after every five of them.
async fn later(server: &Server, minutes: i64, puts: &str) -> R<()> {
    server.lua("game.speed=100 rcon.print(1)").await?;
    for _ in 0..minutes / 5 {
        wait_ticks(server, 18000).await?;
        server.lua(&format!("{PRE} {puts} rcon.print(1)")).await?;
    }
    server.lua("game.speed=10 rcon.print(1)").await?;
    Ok(())
}

/// A chest of 1000 with an arm that draws on it (`fed`: and one that fills it), looked through.
async fn chest(server: &Server, fed: bool) -> R<()> {
    let put = if fed { "fed" } else { "chest" };
    server
        .lua(&format!("{PRE}{CLEAN} settings.global['ai-engineer-use-force-production']={{value=true}} {put}(20.5,8.5,'iron-plate',1000) put('burner-inserter',21.5,8.5,defines.direction.west).disabled_by_script=true put('transport-belt',22.5,8.5) B.ready(rec) rcon.print(1)"))
        .await?;
    wait_ticks(server, 600).await
}

/// The half of what would lie there had no engineer taken any: orders for 300 plates, ten minutes apart, from a chest of 1000.
async fn halves(server: &Server) -> R<()> {
    const CASE: &str = "far-stock/halves";
    let fill = "local c=thing(20.5,8.5) c.insert{name='iron-plate',count=1000-c.get_item_count('iron-plate')} B.ready(rec)";
    // (An engineer an earlier case left, its kit on, would restock out of this chest: CLEAN resets only two.)
    server.lua(&format!("{PRE} for _,r in pairs(storage.engineers) do pcall(J.cancel,r) r.defense={{kit_on=false}} end rcon.print(1)")).await?;
    // Filled by hand, and a loader draws on it: onto twenty belts from the first order on, some 150 plates.
    server
        .lua(&format!("{PRE}{CLEAN} settings.global['ai-engineer-use-force-production']={{value=true}} {LOADER} rcon.print(1)"))
        .await?;
    wait_ticks(server, 60).await?;
    server.lua(&format!("{PRE} {fill} rcon.print(1)")).await?;
    wait_ticks(server, 600).await?;
    let mut hand = vec![order(server).await?];
    server
        .lua(&format!("{PRE} for x=22,41 do put('transport-belt',x+0.5,8.5,defines.direction.east) end rcon.print(1)"))
        .await?;
    for _ in 0..2 {
        later(server, 10, "").await?;
        hand.push(order(server).await?);
    }
    let there = server
        .lua_json(&format!("{PRE} rcon.print(at(20.5,8.5))"))
        .await?
        .as_i64()
        .unwrap_or(-1);
    let took: i64 = hand.iter().map(|o| o.0).sum();
    let loader = 1000 - took - there;
    check!(
        CASE,
        hand[0] == (300, 700) && loader > 100 && (0..=1).contains(&(there - took)),
        "half of what the loader left of it, however often it is asked: {hand:?}, {there} there, {loader} by the loader"
    );
    server.lua(&format!("{PRE} {fill} rcon.print(1)")).await?;
    // (What was seen there stands for a few seconds: looked at again first.)
    wait_ticks(server, 700).await?;
    let mut again = vec![];
    for _ in 0..3 {
        again.push(order(server).await?);
    }
    check!(
        CASE,
        again == [(300, 700), (200, 500), (0, 500)],
        "filled up again it gives its half once more: {again:?}"
    );
    let kept = server
        .lua(&format!("{PRE} local d=storage.base_supply local function n() B.prune(d) local k=0 for _ in pairs(d.taken or {{}}) do k=k+1 end return k end local stands=n() thing(20.5,8.5).destroy() rcon.print(stands..' '..n())"))
        .await?;
    check!(
        CASE,
        kept.trim() == "1 0",
        "what was taken is known while the chest stands, and goes with it: {kept}"
    );

    // The works use up what the takes left, and somebody brings more: its half may go. Used up only in part: nothing yet.
    for (gone, want) in [(400, (250, 250)), (300, (0, 500))] {
        chest(server, false).await?;
        let before = [order(server).await?, order(server).await?];
        let c = "local c=thing(20.5,8.5)";
        server
            .lua(&format!(
                "{PRE} {c} c.remove_item{{name='iron-plate',count={gone}}} rcon.print(1)"
            ))
            .await?;
        // (Looked at once a minute.)
        wait_ticks(server, 3700).await?;
        server
            .lua(&format!(
                "{PRE} {c} c.insert{{name='iron-plate',count={gone}}} rcon.print(1)"
            ))
            .await?;
        wait_ticks(server, 700).await?;
        let after = order(server).await?;
        check!(
            CASE,
            before == [(300, 700), (200, 500)] && after == want,
            "{gone} of the 500 left used up and brought again: {before:?}, then {after:?}"
        );
    }

    chest(server, false).await?;
    let mut plates = vec![];
    for _ in 0..4 {
        plates.push(order(server).await?);
        later(
            server,
            10,
            "thing(20.5,8.5).insert{name='iron-plate',count=1}",
        )
        .await?;
    }
    let took: i64 = plates.iter().map(|o| o.0).sum();
    check!(
        CASE,
        (500..=506).contains(&took),
        "one plate put in every five minutes is one plate, not a new half: {plates:?}"
    );

    chest(server, true).await?;
    let mut even = vec![];
    for _ in 0..3 {
        even.push(order(server).await?);
        later(server, 10, "local c=thing(20.5,8.5) c.insert{name='iron-plate',count=60} c.remove_item{name='iron-plate',count=60}").await?;
    }
    check!(
        CASE,
        even == [(300, 700), (200, 500), (0, 500)],
        "filled as fast as emptied, nothing comes back of what was taken: {even:?}"
    );
    server.lua(&format!("{PRE} {fill} rcon.print(1)")).await?;
    wait_ticks(server, 700).await?;
    let mut more = vec![];
    for _ in 0..3 {
        more.push(order(server).await?);
        server
            .lua(&format!(
                "{PRE} thing(20.5,8.5).insert{{name='iron-plate',count=300}} rcon.print(1)"
            ))
            .await?;
        wait_ticks(server, 700).await?;
    }
    check!(
        CASE,
        more == [(300, 700), (300, 700), (300, 700)],
        "what came back may be taken again: {more:?}"
    );
    Ok(())
}

//! Every order and every work of its own that can take, beside a player's things that hold all it lacks: with "Take from the force's
//! production" off nothing of theirs is touched, with it on they are used by the rules; what somebody points at is used in both.
use super::super::util::wait_ticks;
use super::working::FIELD;
use crate::server::Server;
use crate::{R, check};
use serde_json::{Value, json};

/// The player's: a chest an inserter fills with all sorts, a line of three furnaces with plates, a turret-less stock of magazines; and
/// where the engineer puts things. `J`, `A`: its jobs and its autopilot; `held(n)`: how many of `n` the player's things hold.
const BASE: &str = concat!(
    "rec.built={} rec.starter=nil rec.shown=nil storage.fuel=nil for _,x in pairs(s.find_entities_filtered{type='item-entity'}) do x.destroy() end ",
    "for _,x in pairs(s.find_entities_filtered{area={{-700,-100},{200,100}},type={'resource','tree','simple-entity'}}) do x.destroy() end ",
    "local J,A=mod('job/jobs'),mod('auto/autopilot') local function own(m) rec.built[m.unit_number]=m return m end ",
    "local c=fed(20.5,10.5,'iron-plate',400) for n,k in pairs{coal=100,['firearm-magazine']=100,['iron-gear-wheel']=100,['iron-chest']=20,pipe=100,['heavy-armor']=1,['submachine-gun']=1} do c.insert{name=n,count=k} end ",
    "for i=0,2 do put('stone-furnace',20+2*i,-10).get_output_inventory().insert{name='iron-plate',count=60} end ",
    "own(put('wooden-chest',5.5,10.5)) f.technologies['gun-turret'].researched=true ",
);

const HELD: &str = "__ai-engineer-nayfall__ local s=game.surfaces[1] local rec=storage.engineers[0] local n=0 for _,m in ipairs(s.find_entities_filtered{name={'steel-chest','stone-furnace','transport-belt'},area={{15,-15},{30,15}}}) do if not (rec.built or {})[m.unit_number] then if m.type=='transport-belt' then n=n+m.get_item_count() end for i=1,m.get_max_inventory_index() do local inv=m.get_inventory(i) n=n+(inv and inv.get_item_count() or 0) end end end local why for _,x in ipairs(storage.events) do if x.kind=='job_done' or x.kind=='job_failed' then why=helpers.table_to_json(x.data) end end rcon.print(helpers.table_to_json({n=n,busy=rec.job~=nil,said=why or ''}))";

/// How an order is given.
enum By {
    /// A tool call.
    Tool(&'static str, Value),
    /// Lua that starts what the engineer does by itself.
    Lua(&'static str),
}

/// What is taken with the setting off, and with it on.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Takes {
    Nothing,
    Some,
    Just(i64),
}

struct Order {
    name: &'static str,
    setup: &'static str,
    by: By,
    off: Takes,
    on: Takes,
}

fn orders() -> Vec<Order> {
    use By::{Lua, Tool};
    use Takes::{Nothing, Some};
    let order = |name, setup, by, off, on| Order {
        name,
        setup,
        by,
        off,
        on,
    };
    let into = |item: &str, n: u32| json!({"item": item, "count": n, "x": 5.5, "y": 10.5});
    // (Keep-busy's own: what it decides, started as it would.)
    const FEED: &str = "local w=A.survey(rec) local a=A.get_items(rec,w,{{'iron-plate',30}},'feeding') if a then J.start(rec,a.kind,a.args,'auto') end";
    const MALL: &str = "local w=A.survey(rec) local a=A.get_items(rec,w,{{'iron-gear-wheel',20},{'pipe',5}},'the mall') if a then J.start(rec,a.kind,a.args,'auto') end";
    // (An empty turret of its own: the turrets' upkeep comes by itself.)
    const TURRET: &str = "own(put('gun-turret',2,-6)) rec.defense=nil";
    const KIT_TURRET: &str =
        "own(put('gun-turret',2,-6)) rec.defense=nil mod('memory').designate(rec,c,'kit')";
    const UPKEEP: &str = "rec.defense=rec.defense or {} rec.defense.next_upkeep=nil";
    const BELTS: &str = "for i=0,3 do put('transport-belt',18.5+i,3.5).direction=defines.direction.east end for i=0,3 do s.find_entity('transport-belt',{18.5+i,3.5}).get_transport_line(1).insert_at(0.5,{name='coal',count=1}) s.find_entity('transport-belt',{18.5+i,3.5}).get_transport_line(2).insert_at(0.5,{name='coal',count=1}) s.find_entity('transport-belt',{18.5+i,3.5}).get_transport_line(1).insert_at(0.1,{name='coal',count=1}) s.find_entity('transport-belt',{18.5+i,3.5}).get_transport_line(2).insert_at(0.1,{name='coal',count=1}) end";
    const COAL: &str = "local w=A.survey(rec) w.count.coal_belt=4 mod('auto/autopilot_core').state(rec).coal_line={drills={{position={x=17,y=3}}}} local ap=mod('autopilot') ap.deciding=rec local a=mod('auto/autopilot_actions').get_coal(rec,w,50) ap.deciding=nil mod('auto/autopilot_core').state(rec).coal_line=nil if a then J.start(rec,a.kind,a.args,'auto') end";
    const FUEL: &str = "local w=A.survey(rec) local a=mod('auto/autopilot_upkeep').maintenance(rec,w,true) if a then J.start(rec,a.kind,a.args,'auto') end";
    vec![
        order(
            "insert",
            "",
            Tool("insert", into("iron-plate", 20)),
            Nothing,
            Some,
        ),
        order(
            "craft",
            "",
            Tool("craft", json!({"recipe": "iron-gear-wheel", "count": 5})),
            Nothing,
            Some,
        ),
        order(
            "place",
            "",
            Tool("place", json!({"item": "iron-chest", "x": 8.5, "y": 3.5})),
            Nothing,
            Some,
        ),
        order(
            "ghosts",
            "for i=0,2 do s.create_entity{name='entity-ghost',inner_name='pipe',position={3.5+i,4.5},force=f} end",
            Tool("build_ghosts", json!({"x": 4, "y": 4, "radius": 8})),
            Nothing,
            Some,
        ),
        order(
            "collect",
            "",
            Lua("J.start(rec,'collect',{item='iron-plate',count=20})"),
            Nothing,
            Some,
        ),
        order(
            "make, of parts",
            "",
            Lua(
                "J.start(rec,'steps',{steps=(function() local st=J.make_steps(rec,'iron-gear-wheel',5) if not st then return {} end table.remove(st) return st end)()})",
            ),
            Nothing,
            Some,
        ),
        order(
            "take from a line",
            "",
            Tool(
                "take",
                json!({"item": "iron-plate", "count": 30, "x": 22, "y": -7, "group": true}),
            ),
            Nothing,
            Some,
        ),
        // (Its kit is off: with the setting on, restocking that by itself takes the player's plates. Told to arm, it makes what it
        // lacks, and its parts come from the base as a craft's do: the light armor's 40 plates, and no rounds for a gun it can't have.)
        order(
            "arm",
            "rec.defense={kit_on=false}",
            Tool("defense", json!({"action": "arm"})),
            Nothing,
            Takes::Just(40),
        ),
        order(
            "arm, from the kit chest",
            "mod('memory').designate(rec,c,'kit')",
            Tool("defense", json!({"action": "arm"})),
            Some,
            Some,
        ),
        // (With nothing in the pack the rounds are made of plates fetched as any other: the player's only with the setting on.)
        order("turret ammo", TURRET, Lua(UPKEEP), Nothing, Some),
        order(
            "turret ammo, from the kit chest",
            KIT_TURRET,
            Lua(UPKEEP),
            Some,
            Some,
        ),
        order(
            "fuel for its machines",
            "local m=own(put('stone-furnace',2,-6)) m.insert{name='iron-ore',count=10}",
            Lua(FUEL),
            Nothing,
            Some,
        ),
        // (The coal belt by its coal drill: the richest belt round it is a player's.)
        order("coal off belts", BELTS, Lua(COAL), Nothing, Some),
        order("a goal's feeding", "", Lua(FEED), Nothing, Some),
        order("the mall", "", Lua(MALL), Nothing, Some),
        // (Pointed at: theirs to give, whatever the setting.)
        order(
            "take, from that chest",
            "",
            Tool(
                "take",
                json!({"item": "iron-plate", "count": 20, "x": 20.5, "y": 10.5}),
            ),
            Some,
            Some,
        ),
        order(
            "insert, the chest pinged",
            "storage.request_points=storage.request_points or {} storage.request_points[0]={{x=20.5,y=10.5,surface=s.name,tick=game.tick,by='message',index=rec.owner}}",
            Tool("insert", into("iron-plate", 20)),
            Some,
            Some,
        ),
        order(
            "insert, the chest remembered",
            "mod('memory').designate(rec,c,'build')",
            Tool("insert", into("iron-plate", 20)),
            Some,
            Some,
        ),
    ]
}

/// How many things of the player's one order took, and what was said.
async fn run(server: &Server, order: &Order, on: bool) -> R<(i64, String)> {
    let game = server.game("test-app");
    super::halt(server).await?;
    let ready = format!(
        "{FIELD}{BASE}storage.request_points=nil settings.global['ai-engineer-use-force-production']={{value={on}}} {} ",
        order.setup
    );
    server.lua(&format!("{ready} rcon.print(1)")).await?;
    let before = server.lua_json(HELD).await?["n"].as_i64().unwrap_or(-1);
    // (The look at the base first: what it would wait for by itself.)
    for _ in 0..20 {
        let seen = server
            .lua("__ai-engineer-nayfall__ rcon.print(tostring(mod('base_supply').ready(storage.engineers[0])))")
            .await?;
        if seen.trim() == "true" {
            break;
        }
        wait_ticks(server, 30).await?;
    }
    let mut said = String::new();
    match &order.by {
        By::Tool(tool, args) => {
            let r = game.tool(tool, args.clone()).await?;
            if !r.ok {
                said = r.error;
            }
        }
        By::Lua(code) => {
            let lua = format!(
                "__ai-engineer-nayfall__ local rec=storage.engineers[0] local J,A=mod('job/jobs'),mod('auto/autopilot') local ok,why=pcall(function() {code} end) rcon.print(ok and '' or type(why)=='table' and why.message or tostring(why))"
            );
            said = server.lua(&lua).await?.trim().to_string();
        }
    }
    let mut now = Value::Null;
    for i in 0..30 {
        wait_ticks(server, 120).await?;
        now = server.lua_json(HELD).await?;
        if i >= 3 && now["busy"] == json!(false) {
            break;
        }
    }
    if said.is_empty() {
        said = now["said"].as_str().unwrap_or_default().to_string();
    }
    Ok((before - now["n"].as_i64().unwrap_or(-1), said))
}

pub(super) async fn cases(server: &Server) -> R<()> {
    let mut wrong = vec![];
    println!("orders | with the setting off | with it on");
    for order in orders() {
        let (off, said) = run(server, &order, false).await?;
        let (on, said_on) = run(server, &order, true).await?;
        println!(
            "orders | {} | {off} | {on} | off: {said} | on: {said_on}",
            order.name
        );
        for (what, took, want) in [("off", off, order.off), ("on", on, order.on)] {
            let got = match want {
                _ if took == 0 => Takes::Nothing,
                Takes::Just(_) => Takes::Just(took),
                _ => Takes::Some,
            };
            if got != want {
                wrong.push(format!(
                    "{} with it {what}: took {took}, expected {want:?}",
                    order.name
                ));
            }
        }
    }
    check!(
        "far-stock/orders",
        wrong.is_empty(),
        "every order beside a player's full chest and furnaces: {wrong:?}"
    );
    Ok(())
}

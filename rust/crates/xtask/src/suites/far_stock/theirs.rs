//! With "Take from the force's production" off, what a player built is left alone: an order uses the engineer's own buildings and
//! the chests given to it, and where that isn't enough the reply names what the player has and what would let it be used.
use super::super::util::wait_ticks;
use super::working::FIELD;
use crate::server::Server;
use crate::{R, check, check_eq};
use serde_json::{Value, json};

// (A player's chest and three drill-fed furnaces, and a chest of the engineer's to put things into.)
const THEIRS: &str = concat!(
    "settings.global['ai-engineer-use-force-production']={value=false} rec.built={} rec.starter=nil ",
    "for _,x in pairs(s.find_entities_filtered{area={{-700,-100},{200,100}},type='resource'}) do x.destroy() end ",
    "for _,x in pairs(s.find_entities_filtered{type='item-entity'}) do x.destroy() end ",
    "local function own(m) rec.built[m.unit_number]=m return m end ",
    "local c=put('steel-chest',10.5,0.5) c.insert{name='iron-plate',count=200} c.insert{name='stone',count=70} ",
    "for i=0,2 do local x=14+6*i for dx=-1,1 do for dy=-1,1 do s.create_entity{name='iron-ore',position={x+dx+0.5,-9.5+dy},amount=1000} end end ",
    "put('burner-mining-drill',x,-10,defines.direction.south) local m=put('stone-furnace',x,-8) m.get_output_inventory().insert{name='iron-plate',count=40} end ",
    "own(put('wooden-chest',5.5,10.5)) ",
);

const LOOK: &str = "__ai-engineer-nayfall__ local s=game.surfaces[1] local rec=storage.engineers[0] local o={furnaces={}} local c=s.find_entity('steel-chest',{10.5,0.5}) o.chest=c.get_item_count('iron-plate') o.stone=c.get_item_count('stone') for _,m in ipairs(s.find_entities_filtered{name='stone-furnace',area={{0,-20},{40,0}}}) do o.furnaces[#o.furnaces+1]=m.get_output_inventory().get_item_count('iron-plate') end local d=s.find_entity('wooden-chest',{5.5,10.5}) o.put={plate=d.get_item_count('iron-plate'),stone=d.get_item_count('stone')} local m=s.find_entity('stone-furnace',{20,10}) o.own=m and m.get_output_inventory().get_item_count('iron-plate') local g=s.find_entity('iron-chest',{20.5,20.5}) o.given=g and g.get_item_count('iron-plate') o.busy=rec.job~=nil or rec.starter~=nil for _,x in ipairs(storage.events) do if x.kind=='job_done' or x.kind=='job_failed' then o.ended=x.kind o.said=helpers.table_to_json(x.data) end end rcon.print(helpers.table_to_json(o))";

/// The fullest place and the cure for it: one is enough.
const NAMED: [&str; 1] =
    ["200 iron-plate in the chest at (10.5,0.5), more elsewhere: not mine to take: ping it"];

struct Asked {
    /// What the call itself refused with, or how the job ended.
    said: String,
    then: Value,
}

async fn ask(server: &Server, setup: &str, tool: &str, args: Value) -> R<Asked> {
    let game = server.game("test-app");
    game.tool("stop", json!({})).await?;
    server
        .lua(&format!(
            "{FIELD}{THEIRS}storage.find_index=nil {setup} rcon.print(1)"
        ))
        .await?;
    let r = game.tool(tool, args).await?;
    if !r.ok {
        let then = server.lua_json(LOOK).await?;
        return Ok(Asked {
            said: r.error,
            then,
        });
    }
    let mut then = Value::Null;
    for _ in 0..40 {
        wait_ticks(server, 120).await?;
        then = server.lua_json(LOOK).await?;
        if then["ended"].is_string() || then["busy"] == json!(false) {
            break;
        }
    }
    let said = then["said"].as_str().unwrap_or_default().to_string();
    Ok(Asked { said, then })
}

fn untouched(label: &str, asked: &Asked) -> R<()> {
    println!("theirs, {label}: {} | {}", asked.said, asked.then);
    let furnaces = asked.then["furnaces"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    check!(
        "far-stock/theirs",
        asked.then["chest"] == json!(200) && furnaces.iter().all(|n| n.as_u64() >= Some(40)),
        "{label}: a player's chest and furnaces stay as they were ({})",
        asked.then
    );
    Ok(())
}

pub(super) async fn cases(server: &Server) -> R<()> {
    let insert = |item: &str, n: u32| json!({"item": item, "count": n, "x": 5.5, "y": 10.5});
    // (Without a way to iron: the furnaces' drills stand on the only ore, and a starter of its own has nothing to burn.)
    let none = ask(server, "", "insert", insert("iron-plate", 20)).await?;
    untouched("nothing of its own", &none)?;
    for want in [
        "you lack 20 more iron-plate (you hold 0): 200 iron-plate in the chest at (10.5,0.5), 320 with the others: not yours to take from yet",
        "No drills are built for it",
    ] {
        check!(
            "far-stock/theirs",
            none.said.contains(want),
            "the reply names what the player has and what would let it be used: '{want}' in: {}",
            none.said
        );
    }
    let craft = ask(
        server,
        "",
        "craft",
        json!({"recipe": "iron-chest", "count": 1}),
    )
    .await?;
    untouched("a craft", &craft)?;
    check!(
        "far-stock/theirs",
        NAMED.iter().all(|w| craft.said.contains(w)) && !craft.said.contains("take them from"),
        "a craft says the same and sends nobody to a player's furnace: {}",
        craft.said
    );
    // (A rock to mine by hand: five stones, dug although the chest has seventy.)
    let rock = "s.create_entity{name='big-rock',position={0,16}}";
    let dug = ask(server, rock, "insert", insert("stone", 5)).await?;
    untouched("stone by hand", &dug)?;
    check!(
        "far-stock/theirs",
        dug.then["put"]["stone"].as_u64() >= Some(5)
            && dug.then["stone"] == json!(70)
            && dug.said.contains("70 stone in the chest at (10.5,0.5)"),
        "it digs, and says there is a chest of it: {}",
        dug.said
    );
    // Its own furnace beside them is used, and a chest given to it.
    let furnace =
        "own(put('stone-furnace',20,10)).get_output_inventory().insert{name='iron-plate',count=30}";
    let own = ask(server, furnace, "insert", insert("iron-plate", 20)).await?;
    untouched("its own furnace", &own)?;
    check!(
        "far-stock/theirs",
        own.then["put"]["plate"] == json!(20) && own.then["own"] == json!(10),
        "its own furnace gives them ({})",
        own.then
    );
    let given = "local g=put('iron-chest',20.5,20.5) g.insert{name='iron-plate',count=30} mod('memory').designate(rec,g,'build')";
    let chest = ask(server, given, "insert", insert("iron-plate", 20)).await?;
    untouched("a chest given to it", &chest)?;
    check!(
        "far-stock/theirs",
        chest.then["put"]["plate"] == json!(20),
        "the chest it was given gives them ({})",
        chest.then
    );
    // (What a big order counts as drills already making it, and what the tools say lies ready in machines.)
    let seen = server
        .lua_json(&format!("{FIELD}{THEIRS} own(put('stone-furnace',20,10)).get_output_inventory().insert{{name='iron-plate',count=7}} local M=mod('job/jobs') local ready=mod('tools_common').waiting_output(rec,256)['iron-plate'] rcon.print(helpers.table_to_json({{big=M.big_order(rec,'iron-plate',100)==true,ready=ready and ready.count or 0}}))"))
        .await?;
    check_eq!(
        "far-stock/theirs",
        seen["ready"],
        json!(7),
        "what is ready to take is its own furnace's ({seen})"
    );
    println!("theirs, seen: {seen}");
    Ok(())
}

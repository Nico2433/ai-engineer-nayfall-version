//! A far chest against what lies nearer: with coal ore at its feet the engineer digs rather than cross 600 tiles, and goes 200 for a
//! stack of it; trees beside it beat a chest of wood 400 tiles off. A chest of its own at an outpost counts by how far it is too, not only within the hundred tiles round the base.
use super::super::util::wait_ticks;
use super::working::FIELD;
use crate::server::Server;
use crate::{R, check, check_eq};
use serde_json::json;

// (What gathering 10 `ITEM` by hand comes to with a fed chest of a thousand `FAR` tiles off, and what a craft would find.)
const FAR: &str = concat!(
    "for x=2,6 do for y=2,6 do s.create_entity{name='coal',position={x+0.5,y+0.5},amount=5000} end end ",
    "for i=0,5 do s.create_entity{name='tree-01',position={-2.5-2*(i%3),3+2*math.floor(i/3)}} end ",
    "s.request_to_generate_chunks({-FAR,0},2) s.force_generate_chunk_requests() ",
    "local t={} for x=-FAR-6,-FAR+6 do for y=-6,6 do t[#t+1]={name='grass-1',position={x,y}} end end s.set_tiles(t) ",
    "for _,x in pairs(s.find_entities_filtered{area={{-FAR-6,-6},{-FAR+6,6}}}) do if x.type~='character' then x.destroy() end end CHEST ",
    "local ap=mod('autopilot') rec.auto=nil local A=mod('auto/autopilot_actions') ap.deciding=rec local a ",
    // (The look at the base round it ends first: nothing there has any.)
    "local src=mod('job/supply').find(rec,'ITEM','normal',10) a=A.mine('ITEM',10,'mining') ap.deciding=nil ",
    // (A moment set for the question only.)
    "rec.job=nil if rec.defense then rec.defense.hit=nil end ",
    "local o={found=type(src)=='table' and {tier=src.tier,avail=src.avail,own=src.own} or src or 'nothing',kind=a and a.kind,count=a and a.args.count,first=a and a.args.steps and a.args.steps[1].action} rcon.print(helpers.table_to_json(o))",
);

async fn ask(server: &Server, item: &str, far: u32, chest: &str, on: bool) -> R<serde_json::Value> {
    let field = FIELD.replace(
        "force-production']={value=true}",
        &format!("force-production']={{value={on}}}"),
    );
    let act = FAR
        .replace("CHEST", chest)
        .replace("ITEM", item)
        .replace("FAR", &far.to_string());
    server.lua(&format!("{field}rcon.print(1)")).await?;
    if on {
        // (Its view of the empty base is made, so that no answer is "scanning".)
        server.lua("__ai-engineer-nayfall__ mod('base_supply').ready(storage.engineers[0]) rcon.print(1)").await?;
        wait_ticks(server, 300).await?;
    }
    let field = field.replace("storage.base_supply=nil ", "");
    server.lua_json(&format!("{field}{act}")).await
}

pub(super) async fn cases(server: &Server) -> R<()> {
    let base = "fed(-FAR+0.5,0.5,'ITEM',1000)";
    let near = ask(server, "coal", 200, base, true).await?;
    println!("trips, 200 tiles: {near}");
    // (A digger needs two seconds a coal, a walk of 400 there and back 45 seconds for the stack of fifty.)
    check!(
        "far-stock/trips",
        near["kind"] == "supply" && near["found"]["avail"] == json!(50),
        "200 tiles for a stack of coal beat digging it, and a stack is what it brings ({near})"
    );
    // (How far is worth going is no matter of the moment: a clear at its first look, a hit just taken or a full pack only change how many it takes.)
    for (what, moment) in [
        (
            "hit just now",
            "rec.defense=rec.defense or {} rec.defense.hit={tick=game.tick}",
        ),
        ("in a clear", "rec.job={kind='clear'}"),
        (
            "a full pack",
            "for _=1,e.get_main_inventory().count_empty_stacks()-2 do e.insert{name='car',count=1} end",
        ),
    ] {
        let seen = ask(server, "coal", 200, &format!("{base} {moment}"), true).await?;
        println!("trips, 200 tiles, {what}: {seen}");
        check!(
            "far-stock/trips",
            seen["found"]["tier"] == json!(4),
            "{what}: the chest 200 tiles off is a source as before ({seen})"
        );
    }
    // Too far for good: what a fight lacks is said with where it lies and how far that is.
    let said = ask(
        server,
        "wood",
        700,
        &format!("{base} OUT=({{mod('jobs').plan_gather(rec,{{{{'wooden-chest',1}}}},true)}})[4]"),
        true,
    )
    .await?;
    let told = server
        .lua("__ai-engineer-nayfall__ rcon.print(tostring(OUT)) OUT=nil")
        .await?;
    println!("trips, 700 tiles, a plan's refusal: {told}");
    check!(
        "far-stock/trips",
        told.contains("1000 wood in the chest at (-699.5,0.5)")
            && told.contains("tiles off, farther than I go by myself"),
        "it says where the wood is and what keeps it ({told}; {said})"
    );
    let far = ask(server, "coal", 600, base, true).await?;
    println!("trips, 600 tiles: {far}");
    check_eq!(
        "far-stock/trips",
        far["kind"],
        json!("mine"),
        "600 tiles for ten coal with the ore at its feet: it digs ({far})"
    );
    let wood = ask(server, "wood", 400, base, true).await?;
    println!("trips, wood 400 tiles off: {wood}");
    check!(
        "far-stock/trips",
        wood["kind"] == "mine" && wood["found"]["tier"] == json!(4),
        "a stack of wood would be worth the walk, but the trees beside it are less effort ({wood})"
    );
    let own = "local c=put('steel-chest',-FAR+0.5,0.5) c.insert{name='coal',count=1000} rec.built={[c.unit_number]=c} rec.built_index=nil";
    for on in [true, false] {
        let seen = ask(server, "coal", 150, own, on).await?;
        println!("trips, its own outpost, production {on}: {seen}");
        check!(
            "far-stock/trips",
            seen["found"]["own"] == json!(true) && seen["first"] == "take",
            "production {on}: its own chest 150 tiles off is a source ({seen})"
        );
    }
    let off = ask(server, "coal", 600, own, false).await?;
    check_eq!(
        "far-stock/trips",
        off["kind"],
        json!("mine"),
        "its own is left as well when digging is less ({off})"
    );
    steel(server).await?;
    server
        .lua("__ai-engineer-nayfall__ storage.engineers[0].built={} settings.global['ai-engineer-use-force-production']={value=true} rcon.print(1)")
        .await?;
    Ok(())
}

/// Steel in a fed chest and nothing to make it from: what planning is told can be had (can_gather) is what the engineer goes for.
async fn steel(server: &Server) -> R<()> {
    for (far, want) in [(75, true), (600, false)] {
        let field = format!(
            "{FIELD}e.force.recipes['steel-plate'].enabled=false s.request_to_generate_chunks({{-{far},0}},2) s.force_generate_chunk_requests() "
        );
        let chest = format!(
            "local t={{}} for x=-{far}-6,-{far}+6 do for y=-6,6 do t[#t+1]={{name='grass-1',position={{x,y}}}} end end s.set_tiles(t) fed(-{far}+0.5,0.5,'steel-plate',2587) mod('base_supply').ready(rec) rcon.print(1)"
        );
        server.lua(&format!("{field}{chest}")).await?;
        wait_ticks(server, 300).await?;
        let seen = server
            .lua_json("__ai-engineer-nayfall__ local rec=storage.engineers[0] local ap=mod('autopilot') local can=ap.can_gather(rec,'steel-plate',20) local a,why=ap.H.get_items(rec,ap.survey(rec),{{'steel-plate',20}},'case') rcon.print(helpers.table_to_json({can=can,kind=a and a.kind,why=why and mod('words.init').say(why),goes=a~=nil and helpers.table_to_json(a.args):find('steel%-plate')~=nil}))")
            .await?;
        println!("trips, steel {far} tiles off: {seen}");
        check!(
            "far-stock/trips",
            seen["can"] == json!(want) && (seen["goes"] == json!(true)) == want,
            "{far} tiles: planning and fetching give one answer ({seen})"
        );
    }
    server
        .lua("game.forces.player.recipes['steel-plate'].enabled=true rcon.print(1)")
        .await?;
    Ok(())
}

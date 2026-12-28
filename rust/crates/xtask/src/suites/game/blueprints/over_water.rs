//! Ghosts the game refuses when their turn comes: a furnace whose landfill lies further from the centre, one under a car.
use super::super::Ctx;
use super::super::tools::done;
use super::{SITE, lua, setup};
use crate::{R, check, check_eq};
use serde_json::{Value, json};

/// Water of six by six tiles, and a pack with what goes on it.
const WATER: &str = r###"local w={} for x=147,152 do for y=119,124 do w[#w+1]={name="water",position={x,y}} end end s.set_tiles(w) give({["stone-furnace"]=1,["landfill"]=4})"###;

/// The furnace and the landfill of the site, and the ghosts left there.
async fn site(c: &Ctx<'_>) -> R<Value> {
    lua(c, r###"local box={{130,100},{175,140}} rcon.print(helpers.table_to_json({furnaces=s.count_entities_filtered{name="stone-furnace",area=box},landfill=s.count_tiles_filtered{name="landfill",area=box},ghosts=s.count_entities_filtered{type={"entity-ghost","tile-ghost"},area=box}}))"###).await
}

pub(super) async fn run(c: &Ctx<'_>) -> R<()> {
    let all = json!([{"name":"landfill","count":4},{"name":"stone-furnace","count":1}]);
    let stands = json!({"furnaces":1,"landfill":4,"ghosts":0});
    // The furnace is the nearest to the centre, so its turn comes before its landfill's.
    let case = "game/ghosts-over-water";
    setup(c, &format!(r###"strip() {SITE} {WATER} for x=149,150 do for y=121,122 do s.create_entity{{name="tile-ghost",inner_name="landfill",position={{x+0.5,y+0.5}},force="player"}} end end s.create_entity{{name="entity-ghost",inner_name="stone-furnace",position={{150,122}},force="player"}}"###)).await?;
    c.tool("build_ghosts", json!({"x":150,"y":122,"radius":5}))
        .await?;
    let r = done(c, case, 120_000).await?;
    let r = &r["data"]["result"];
    check_eq!(
        case,
        (&r["built"], &r["skipped"], site(c).await?),
        (&all, &Value::Null, stands.clone()),
        "all of it stands: {r}"
    );

    let case = "game/blueprint-over-water";
    setup(c, &format!(r###"strip() {SITE} {WATER} local st=inv.find_empty_stack("blueprint") st.set_stack{{name="blueprint"}} st.set_blueprint_entities({{{{entity_number=1,name="stone-furnace",position={{0,0}}}}}}) st.set_blueprint_tiles({{{{name="landfill",position={{-1,-1}}}},{{name="landfill",position={{0,-1}}}},{{name="landfill",position={{-1,0}}}},{{name="landfill",position={{0,0}}}}}}) st.label="Pond""###)).await?;
    c.tool("blueprint", json!({"x":150,"y":122})).await?;
    let r = done(c, case, 120_000).await?;
    let r = &r["data"]["result"];
    check_eq!(
        case,
        (&r["built"], &r["skipped"], site(c).await?),
        (&all, &Value::Null, stands),
        "all of it stands: {r}"
    );

    // A car that stays: left out, once, with the reason, and the rest is built.
    let case = "game/ghosts-under-a-car";
    setup(c, &format!(r###"strip() {SITE} give({{["stone-furnace"]=2}}) s.create_entity{{name="car",position={{150,122}},force="player"}} for _,x in ipairs({{150,155}}) do s.create_entity{{name="entity-ghost",inner_name="stone-furnace",position={{x,122}},force="player"}} end"###)).await?;
    c.tool("build_ghosts", json!({"x":150,"y":122,"radius":8}))
        .await?;
    let r = done(c, case, 120_000).await?;
    let r = &r["data"]["result"];
    check_eq!(
        case,
        (&r["built"], site(c).await?),
        (
            &json!([{"name":"stone-furnace","count":1}]),
            json!({"furnaces":1,"landfill":0,"ghosts":1})
        ),
        "the one under the car is left: {r}"
    );
    let skipped = &r["skipped"];
    check!(
        case,
        skipped.as_array().is_some_and(|a| a.len() == 1)
            && skipped[0]["count"] == 1
            && skipped[0]["why"]
                .as_str()
                .is_some_and(|w| w.starts_with("in the way: car (")),
        "said once, and the car named: {r}"
    );
    lua(c, r###"for _,o in pairs(s.find_entities_filtered{name="car",area={{130,100},{175,140}}}) do o.destroy() end rcon.print("{}")"###).await?;
    Ok(())
}

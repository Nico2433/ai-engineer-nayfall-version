//! Where a building goes: the chest of a drill placed in one list of steps.
use super::super::blueprints::{SITE, lua, setup};
use super::*;

pub(super) async fn run(c: &Ctx<'_>) -> R<()> {
    let before = c.lua(POSITION).await?;
    steps_chest(c).await?;
    setup(c, SITE).await?;
    c.lua(&format!(r#"game.surfaces[1].find_entities_filtered{{type="character"}}[1].teleport({{{}}}) rcon.print(1)"#, before.trim())).await?;
    Ok(())
}

/// A drill and its chest in one list: the chest goes to the drill's output, as by `place`, and takes the ore. With `exact` it stays put.
async fn steps_chest(c: &Ctx<'_>) -> R<()> {
    let case = "game/steps-chest";
    for exact in [false, true] {
        setup(c, &format!(r###"{SITE} for x=145,155 do for y=117,123 do s.create_entity{{name="iron-ore",position={{x+0.5,y+0.5}},amount=1000}} end end give({{["burner-mining-drill"]=1,["wooden-chest"]=1,coal=10}})"###)).await?;
        c.tool(
            "steps",
            json!({"steps":[
                {"action":"place","item":"burner-mining-drill","x":150,"y":122,"direction":2},
                {"action":"place","item":"wooden-chest","x":151.5,"y":125.5,"exact":exact},
                {"action":"insert","x":150,"y":122,"item":"coal","count":5}
            ]}),
        )
        .await?;
        let r = done(c, case, 120_000).await?;
        sleep(Duration::from_secs(5)).await;
        let there = lua(c, r###"local box={{130,100},{175,140}} local d=s.find_entities_filtered{name="burner-mining-drill",area=box}[1] local h=s.find_entities_filtered{name="wooden-chest",area=box}[1] local p=d.drop_position rcon.print(helpers.table_to_json({out=math.floor(p.x)==math.floor(h.position.x) and math.floor(p.y)==math.floor(h.position.y),asked=h.position.x==151.5 and h.position.y==125.5,ore=h.get_item_count("iron-ore")>0}))"###).await?;
        check_eq!(
            case,
            there,
            json!({"out":!exact,"asked":exact,"ore":!exact}),
            "exact {exact}: {r}"
        );
    }
    Ok(())
}

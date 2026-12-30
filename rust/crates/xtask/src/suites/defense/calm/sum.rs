//! What a way there costs with what is faster than the body (knowledge/calm_walk): it stays on it to the end, out and back,
//! and bites a runner only for the share of the time its extra speed buys.
use super::super::clear_ends::{say, until};
use super::*;

/// The cases of this file that were asked for.
pub(super) async fn cases(session: &Session, options: impl Fn() -> StartOptions) -> R<()> {
    if wanted("calmbehind") {
        session.server(options(), behind).await?;
    }
    if wanted("calmbeside") {
        session.server(options(), beside).await?;
    }
    if wanted("calmgate") {
        session.server(options(), gate).await?;
    }
    if wanted("calmcomes") {
        session.server(options(), comes).await?;
    }
    if wanted("calmfetch") {
        session.server(options(), fetched).await?;
    }
    if wanted("calmend") {
        session.server(options(), ends_among).await?;
    }
    Ok(())
}

/// A body of 250 that does `dress`, `count` biters of `kind` from (x, y) that see nothing until sent, and a corpse of its own
/// with things in it `corpse` tiles east (0: none).
async fn sized(
    server: &Server,
    dress: &str,
    kind: &str,
    count: u32,
    x: i32,
    y: i32,
    corpse: u32,
) -> R<Feed> {
    let mut feed = kitnext::world(server).await?;
    modl(server, &format!(
        "local r=storage.engineers[0] local e=r.entity e.clear_items_inside() {dress} e.health=250 r.defense={{kit_on=false}} \
         if {corpse}>0 then local c=e.surface.create_entity{{name='character-corpse',position={{{corpse},0}},inventory_size=20}} \
           c.get_inventory(defines.inventory.character_corpse).insert{{name='iron-plate',count=400}} mod('deaths').add_corpse(r,c).next_check=game.tick+1000000000 storage.body=c end \
         storage.foes={{}} rcon.print(1)"
    ))
    .await?;
    foes(server, kind, count, x, y).await?;
    feed.poll().await?;
    Ok(feed)
}

const ARMOR: &str = "e.get_inventory(defines.inventory.character_armor).insert{name='heavy-armor'}";

/// An order, as its answer: whether it was taken, and what it said.
async fn order(feed: &Feed, name: &str, x: u32) -> R<(bool, String)> {
    let got = feed.game.tool(name, json!({"x": x, "y": 0})).await?;
    let said = format!("{:?} {}", got.result, got.error);
    println!("{name} {x}: {said}");
    Ok((got.ok && !said.contains("sure death"), said))
}

/// Four medium biters behind it: they are on its back the whole way, out and home.
async fn behind(server: &Server) -> R<()> {
    let case = "defense/calmbehind";
    let feed = sized(server, ARMOR, "medium-biter", 4, -22, 0, 120).await?;
    let (went, said) = order(&feed, "recover_corpse", 120).await?;
    check!(
        case,
        !went && said.contains("sure death"),
        "refused: {said}"
    );
    Ok(())
}

/// Twelve small ones beside the way of a body with a gun and rounds enough: it comes through, so it goes, warned.
async fn beside(server: &Server) -> R<()> {
    let case = "defense/calmbeside";
    // (With the research the world has, the rounds kill too fast for them to count: the gun as a new force has it.)
    let gun = "e.force.set_ammo_damage_modifier('bullet',0) e.force.set_gun_speed_modifier('bullet',0) \
        e.insert{name='submachine-gun'} e.insert{name='firearm-magazine',count=100}";
    let feed = sized(server, gun, "small-biter", 12, 60, 20, 120).await?;
    let (went, said) = order(&feed, "recover_corpse", 120).await?;
    check!(
        case,
        went && said.contains("risky way"),
        "goes, warned: {said}"
    );
    Ok(())
}

/// Three small ones by the start of a long walk: bare, it is run down; in heavy armor their teeth hardly count.
async fn gate(server: &Server) -> R<()> {
    let case = "defense/calmgate";
    let feed = sized(server, "", "small-biter", 3, 10, 18, 0).await?;
    let (went, said) = order(&feed, "walk_to", 300).await?;
    check!(
        case,
        !went && said.contains("sure death"),
        "bare, refused: {said}"
    );
    modl(
        server,
        &format!("local e=storage.engineers[0].entity {ARMOR} e.health=250 rcon.print(1)"),
    )
    .await?;
    let (went, said) = order(&feed, "walk_to", 300).await?;
    check!(case, went, "in heavy armor it goes: {said}");
    Ok(())
}

/// Four medium biters come onto an ordered trip and then leave: it turns back, and brings the corpse with no second order.
async fn comes(server: &Server) -> R<()> {
    let case = "defense/calmcomes";
    let light = "e.get_inventory(defines.inventory.character_armor).insert{name='light-armor'}";
    let feed = sized(server, light, "medium-biter", 0, 0, 0, 130).await?;
    let (went, said) = order(&feed, "recover_corpse", 130).await?;
    check!(case, went, "scene: it sets out: {said}");
    // (Its own trip is left on: due again as soon as nothing else runs.)
    modl(
        server,
        "storage.engineers[0].corpses[1].next_check=game.tick rcon.print(1)",
    )
    .await?;
    server.lua("game.speed=1 rcon.print(1)").await?;
    until(
        server,
        "it is 50 out",
        30.0,
        "rcon.print(tostring(storage.engineers[0].entity.position.x>50))",
    )
    .await?;
    foes(server, "medium-biter", 4, 90, 0).await?;
    modl(server, "local e=storage.engineers[0].entity for _,u in ipairs(storage.foes) do u.disabled_by_script=false \
        u.commandable.set_command{type=defines.command.attack,target=e,distraction=defines.distraction.by_enemy} end rcon.print(1)").await?;
    wait_ticks(server, 60).await?;
    let turned = say(
        server,
        "local j=storage.engineers[0].job rcon.print(tostring(j~=nil and j.turned~=nil))",
    )
    .await?;
    let why = say(server, "local j=storage.engineers[0].job rcon.print(j and j.turned and mod('words/init').say(j.turned.why) or 'not turned')").await?;
    println!("calmcomes: {why}");
    modl(
        server,
        "for _,u in ipairs(storage.foes) do u.destroy() end rcon.print(1)",
    )
    .await?;
    check!(case, turned == "true", "they come onto it and it goes on");
    server.lua("game.speed=8 rcon.print(1)").await?;
    until(server, "it brings the corpse", 90.0, "rcon.print(tostring(not storage.body.valid or storage.body.get_inventory(defines.inventory.character_corpse).get_item_count()==0))").await?;
    Ok(())
}

/// Three small ones by the way 50 short of a chest 200 away are no reason to leave what is in it.
async fn fetched(server: &Server) -> R<()> {
    let case = "defense/calmfetch";
    let feed = sized(server, "", "small-biter", 0, 0, 0, 0).await?;
    chest(server, 200, "{'firearm-magazine',100}").await?;
    foes(server, "small-biter", 3, 150, 0).await?;
    let got = feed
        .game
        .tool(
            "take",
            json!({"x": 200, "y": 0, "item": "firearm-magazine", "count": 10}),
        )
        .await?;
    let said = format!("{:?} {}", got.result, got.error);
    let figures = say(server, "local e=storage.engineers[0].entity local may=mod('knowledge.calm').may(e,{x=200,y=0},'work') local v=may.v rcon.print((may.code or 'safe')..' '..math.floor(v.damage)..' of '..math.floor(v.pool))").await?;
    println!("calmfetch: {figures}; {said}");
    check!(
        case,
        got.ok && !said.contains("sure death"),
        "fetched from: {said} ({figures})"
    );
    Ok(())
}

/// What the sum says of a walk 60 tiles east with `end` small biters where it ends and `beside` of them off its middle.
async fn said_of(server: &Server, end: u32, beside: u32) -> R<(String, f64)> {
    let got = say(server, &format!(
        "local e=storage.engineers[0].entity local made={{}} \
         for _,g in ipairs({{{{{end},62,4}},{{{beside},30,20}}}}) do for i=1,g[1] do local at={{g[2]+((i-1)%6)*0.6,g[3]+math.floor((i-1)/6)*0.6}} \
           local u=e.surface.create_entity{{name='small-biter',position=at,force='enemy'}} u.disabled_by_script=true made[#made+1]=u end end \
         local may=mod('knowledge.calm').may(e,{{x=60,y=0}},'work') for _,u in ipairs(made) do u.destroy() end rcon.print((may.code or 'safe')..' '..may.v.damage)"
    ))
    .await?;
    println!("calmend: {end} at the end, {beside} beside: {got}");
    let (level, damage) = got.split_once(' ').unwrap_or((&got, "0"));
    Ok((level.to_string(), damage.parse().unwrap_or(0.0)))
}

/// Whoever has the end of the way within its reach isn't left behind: it arrives among them, so no share for their bites.
async fn ends_among(server: &Server) -> R<()> {
    let case = "defense/calmend";
    let light = "e.get_inventory(defines.inventory.character_armor).insert{name='light-armor'}";
    let _feed = sized(server, light, "small-biter", 0, 0, 0, 0).await?;
    // (At 200 the 30 it leaves behind aren't death with the share, and would be at four times as much without.)
    modl(
        server,
        "storage.engineers[0].entity.health=200 rcon.print(1)",
    )
    .await?;
    let end = said_of(server, 30, 0).await?;
    check!(case, end.0 == "death", "30 where the way ends: {end:?}");
    let beside = said_of(server, 0, 30).await?;
    check!(case, beside.0 == "risky", "30 it leaves behind: {beside:?}");
    let (one, rest) = (said_of(server, 1, 0).await?, said_of(server, 0, 29).await?);
    let both = said_of(server, 1, 29).await?;
    check!(
        case,
        (both.1 - one.1 - rest.1).abs() < 1.0,
        "each by its own: {both:?} of {one:?} and {rest:?}"
    );
    Ok(())
}

//! A fetch that was set aside goes on from where the engineer is then: nothing of its plan outlives the cut, and its limit does.
use super::super::util::wait_ticks;
use super::working::FIELD;
use crate::server::Server;
use crate::{R, check};
use std::time::Duration;

// (Two given chests of plates, the nearer one east; engineer between them, and a chest to put into.)
const TWO: &str = concat!(
    "local a=put('steel-chest',20.5,0.5) a.insert{name='iron-plate',count=100} mod('memory').designate(rec,a,'build') ",
    "local b=put('steel-chest',-70.5,0.5) b.insert{name='iron-plate',count=100} mod('memory').designate(rec,b,'build') ",
    "put('iron-chest',0.5,10.5) storage.resumed={a=a,b=b} rcon.print(1)",
);

// (The engineer's own furnace, on an ore patch, fed by a drill with nothing to burn: it is waited at, and gives nothing.)
const DRY: &str = concat!(
    "for x=18,25 do for y=-3,3 do s.create_entity{name='iron-ore',position={x+0.5,y+0.5},amount=500} end end ",
    "local m=put('stone-furnace',23,0) put('burner-mining-drill',21,0,defines.direction.east) mod('built').add(rec,m) ",
    "put('iron-chest',0.5,10.5) rcon.print(1)",
);

const ORDER: &str = "__ai-engineer-nayfall__ local rec=storage.engineers[0] mod('jobs').start(rec,'insert',{item='iron-plate',count=50,x=0.5,y=10.5}) rcon.print(1)";

async fn until(server: &Server, what: &str, ready: &str) -> R<()> {
    let ask = format!(
        "__ai-engineer-nayfall__ local rec=storage.engineers[0] local j=rec.job rcon.print(({ready}) and 'yes' or serpent.line({{j and j.describe, rec.entity.position}}))"
    );
    let mut last = String::new();
    for _ in 0..600 {
        last = server.lua(&ask).await?.trim().to_string();
        if last == "yes" {
            return Ok(());
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    Err(format!("[far-stock/resumed] {what}: {last}"))
}

pub(super) async fn cases(server: &Server) -> R<()> {
    server.lua(&format!("{FIELD}{TWO}")).await?;
    wait_ticks(server, 300).await?;
    server.lua(ORDER).await?;
    until(server, "it sets out east", "j and rec.entity.position.x>4").await?;
    server
        .lua("__ai-engineer-nayfall__ local rec=storage.engineers[0] mod('jobs').hold_order(rec) rec.entity.teleport({-60,0}) mod('jobs').take_back(rec) rcon.print(1)")
        .await?;
    until(server, "the order ends", "not j").await?;
    let left = server
        .lua("__ai-engineer-nayfall__ rcon.print(storage.resumed.a.get_item_count('iron-plate')..' '..storage.resumed.b.get_item_count('iron-plate'))")
        .await?;
    check!(
        "far-stock/resumed",
        left.trim() == "100 50",
        "set aside and taken up 80 tiles off, it takes from the chest that is near now: {left}"
    );

    server.lua(&format!("{FIELD}{DRY}")).await?;
    wait_ticks(server, 300).await?;
    server.lua(ORDER).await?;
    until(
        server,
        "it waits at the furnace",
        "j and (j.obtain or j).wait_from",
    )
    .await?;
    // (Twenty ticks short of the half hour it may wait in all, set aside twice for a minute each.)
    server
        .lua("__ai-engineer-nayfall__ local j=storage.engineers[0].job local st=j.obtain or j st.collect_since=game.tick-30*60*60+600 rcon.print(1)")
        .await?;
    for _ in 0..2 {
        server
            .lua("__ai-engineer-nayfall__ mod('jobs').hold_order(storage.engineers[0]) rcon.print(1)")
            .await?;
        wait_ticks(server, 3600).await?;
        server
            .lua(
                "__ai-engineer-nayfall__ mod('jobs').take_back(storage.engineers[0]) rcon.print(1)",
            )
            .await?;
        wait_ticks(server, 60).await?;
    }
    let still = server
        .lua("__ai-engineer-nayfall__ local j=storage.engineers[0].job local st=j and (j.obtain or j) rcon.print(st and st.collect_since and game.tick-st.collect_since or -1)")
        .await?;
    let worked: i64 = still.trim().parse().unwrap_or(-1);
    check!(
        "far-stock/resumed",
        (30 * 60 * 60 - 600..30 * 60 * 60).contains(&worked),
        "the two minutes set aside aren't counted: {still}"
    );
    // (The furnace's own patience, then no second round: a fresh order would go round for five minutes.)
    wait_ticks(server, 2700).await?;
    let over = server
        .lua("__ai-engineer-nayfall__ local j=storage.engineers[0].job rcon.print(tostring(j==nil or (j.obtain or j).collect==nil))")
        .await?;
    check!(
        "far-stock/resumed",
        over.trim() == "true",
        "and its own limit still ends the wait: {over}"
    );
    Ok(())
}

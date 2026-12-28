//! Supply's working out without a scene: `job/supply_decide` answers from made-up facts, a case a row (`obtain.lua`), inside the mod on
//! one server. `old-more`: a short take that an older save left is asked again by the row its flags named.
use crate::harness::with_server;
use crate::server::{Server, StartOptions};
use crate::suites::ports;
use crate::{R, check, check_eq};

const ROWS: &str = include_str!("obtain.lua");

pub async fn run() -> R<()> {
    with_server("obtain", StartOptions::port(ports::OBTAIN), body).await
}

async fn body(server: &Server) -> R<()> {
    // (The first command of a server is eaten by the game's warning about Lua in the console.)
    server.lua("rcon.print(\"ok\")").await?;
    server.lua("rcon.print(\"ok\")").await?;
    let said = server.mod_lua(ROWS).await?;
    println!("rows: {}", said.trim());
    check!("obtain/rows", said.starts_with("ok "), "{said}");

    // (`more` as each way of asking before the rows left it in a step.)
    let rows = server
        .mod_lua(
            "local J,out=mod('jobs'),{} for _,more in ipairs({{exclude={},max_tier=3},{exclude={},spare=true},\
             {exclude={},spare=true,own_work=true},{exclude={}}}) do out[#out+1]=J.row_of(more) end rcon.print(table.concat(out,' '))",
        )
        .await?;
    check_eq!(
        "obtain/old-more",
        rows.trim(),
        "order craft_made gear any",
        "the row each old `more` is asked again by"
    );
    // (The cell `again`: a take planned by `before_drills` that falls short is asked again as `any`. The answer is made up: only what
    // `take_steps` writes on a step is read.)
    let again = server
        .mod_lua(
            "local S=mod('supply') local was=S.where S.where=function() return {state='done',round=true,lines={{whose='force',unit=1,\
             x=1,y=1,avail=5}}} end local steps={} local ok,err=pcall(S.take_steps,{},'iron-plate',5,steps,{row='before_drills'}) \
             S.where=was assert(ok,err) rcon.print(steps[1].more.row)",
        )
        .await?;
    check_eq!(
        "obtain/again",
        again.trim(),
        "any",
        "the row a short take before drills is asked again by"
    );
    println!("OBTAIN TEST PASSED");
    Ok(())
}

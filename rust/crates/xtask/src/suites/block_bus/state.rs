//! What a block keeps in the save: nothing of a removed engineer's, nothing taken from another bus, and the steps of a tap
//! that couldn't be taken back.
use super::super::block_build::{ITEMS, goal, remember, wait};
use super::super::util::modj;
use super::{APP, CASES, T, later, mark, world};
use crate::harness::Session;
use crate::server::{Server, StartOptions};
use crate::suites::ports;
use crate::{R, check};
use serde_json::{Value, json};

/// Each of them in a world of its own, those `only` names (all when None).
pub(super) async fn cases(s: &Session, only: Option<&str>) -> R<()> {
    for name in [
        "another bus and a removed engineer",
        "quiet jobs",
    ] {
        if only.is_none_or(|o| name.contains(o)) {
            println!("{name}");
            s.server(
                StartOptions::port(ports::BLOCK_BUS),
                async |server: &Server| match name {
                    "quiet jobs" => quiet(server).await,
                    _ => forgotten(server).await,
                },
            )
            .await?;
        }
    }
    Ok(())
}

/// The first case's bus and its engineer, the plates on their way.
async fn stage(server: &Server) -> R<()> {
    server.lua("rcon.print(1)").await?;
    modj(server, &world(&CASES[0])).await?;
    server
        .game(APP)
        .test_spawn(Some((-4.0, 24.0)), None, None)
        .await?;
    modj(
        server,
        "storage.who = mod('util').engineer_order()[1] rcon.print('{}')",
    )
    .await?;
    modj(server, ITEMS).await?;
    modj(server, "game.speed = 30 rcon.print('{}')").await?;
    later(server, 3600).await
}

/// What a block planned now is told the unfinished blocks of its bus will take: started, read as it starts watching the
/// lines, and dropped.
async fn promised(server: &Server) -> R<Value> {
    let (x, y) = mark(&CASES[0]);
    modj(server, &format!("storage.probe = mod('block_build').start(storage.engineers[storage.who], {{item = '{}', x = {x}, y = {y}}}) rcon.print('{{}}')", CASES[0].goal)).await?;
    let got = server
        .until("the probe's budget", 200.0, async || {
            let v = modj(server, "local b = mod('block_build').get(storage.probe) local out = b.budget and b.budget.promised \
                rcon.print(helpers.table_to_json({iron = out and (out['iron-plate'] or 0), why = b.why}))").await?;
            Ok((!v["iron"].is_null() || !v["why"].is_null()).then_some(v))
        })
        .await?;
    modj(
        server,
        "storage.blocks.list[storage.probe] = nil rcon.print('{}')",
    )
    .await?;
    Ok(got["iron"].clone())
}

async fn forgotten(server: &Server) -> R<()> {
    stage(server).await?;
    let (x, y) = mark(&CASES[0]);
    let added = goal(server, json!({"item": CASES[0].goal, "x": x, "y": y})).await?;
    remember(server, &added["id"]).await?;
    wait(server, "the first block building", |s| {
        s["phase"] == json!("build")
    })
    .await?;
    let same = promised(server).await?;
    modj(server, "local b = mod('block_build').get(storage.block) storage.surface = b.bus.surface b.bus.surface = 99 rcon.print('{}')").await?;
    let other = promised(server).await?;
    check!(
        T,
        same.as_f64().unwrap_or(0.0) > 0.0 && other.as_f64() == Some(0.0),
        "only this bus's blocks take from it: {same} on the same surface, {other} from another"
    );
    let gone = modj(server, "mod('block_build').get(storage.block).bus.surface = storage.surface \
        local id = storage.who assert(mod('roster').remove_engineer(id), 'not removed') local n = 0 \
        for _, b in pairs(storage.blocks.list) do if b.engineer == id then n = n + 1 end end \
        rcon.print(helpers.table_to_json({blocks = n, ghosts = game.surfaces[1].count_entities_filtered{type = 'entity-ghost'}}))").await?;
    check!(
        T,
        gone == json!({"blocks": 0, "ghosts": 0}),
        "a removed engineer's block and its ghosts are gone: {gone}"
    );
    Ok(())
}

/// A block's own jobs end without a word to the model (its goal speaks for it), and a failed one tells the block why.
async fn quiet(server: &Server) -> R<()> {
    stage(server).await?;
    modj(server, "local u = mod('util') local emit = u.emit storage.woke = {} u.emit = function(id, kind, data) \
        if kind == 'job_done' or kind == 'job_failed' then storage.woke[#storage.woke + 1] = kind .. ' ' .. tostring(data.job) end \
        return emit(id, kind, data) end rcon.print('{}')").await?;
    let (x, y) = mark(&CASES[0]);
    let added = goal(server, json!({"item": CASES[0].goal, "x": x, "y": y})).await?;
    remember(server, &added["id"]).await?;
    wait(server, "the taps in", |s| s["phase"] == json!("measure")).await?;
    let woke = modj(
        server,
        "rcon.print(helpers.table_to_json({n = #storage.woke, first = storage.woke[1]}))",
    )
    .await?;
    check!(
        T,
        woke["n"] == json!(0),
        "no job of the block's wakes the model: {woke}"
    );
    // A walk into a pond, run as a block's job.
    modj(server, "local t = {} for x = 50, 70 do for y = 50, 70 do if math.abs(x - 60) > 1 or math.abs(y - 60) > 1 then t[#t + 1] = {name = 'water', position = {x, y}} end end end \
        game.surfaces[1].set_tiles(t) local rec = storage.engineers[storage.who] \
        storage.blocks.list[999] = {id = 999, engineer = storage.who, phase = 'done', takes = {}} \
        mod('jobs').start(rec, 'walk', {x = 60.5, y = 60.5}) rec.job.block = 999 rcon.print('{}')").await?;
    let got = server
        .until("the walk to end", 200.0, async || {
            let v = modj(server, "local rec = storage.engineers[storage.who] rcon.print(helpers.table_to_json({busy = rec.job ~= nil and rec.job.block == 999, why = storage.blocks.list[999].job_error, n = #storage.woke}))").await?;
            Ok((v["busy"] == json!(false)).then_some(v))
        })
        .await?;
    check!(
        T,
        got["why"].is_string() && got["n"] == json!(0),
        "the block learns why its job failed, and only the block: {got}"
    );
    Ok(())
}

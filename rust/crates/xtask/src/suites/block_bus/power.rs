//! A block's power run and its machines after it stands: the run keeps off other goals' ground and starts within a standing
//! pole's wire, and a player's upgrade of the block's machines leaves them the block's.
use super::super::block_build::{goal, remember, wait};
use super::super::util::modj;
use super::state::stage;
use super::{CASES, T, later, mark};
use crate::server::Server;
use crate::{R, check, check_eq};
use serde_json::{Value, json};

async fn ask(server: &Server) -> R<()> {
    let (x, y) = mark(&CASES[0]);
    let added = goal(server, json!({"item": CASES[0].goal, "x": x, "y": y})).await?;
    remember(server, &added["id"]).await
}

/// Lua: the only powered pole is a small one well south of the block's ground, and the block's own poles are medium ones.
const FAR_SOURCE: &str = "local s, f = game.surfaces[1], game.forces.player for _, p in ipairs(s.find_entities_filtered{type = {'electric-pole', 'electric-energy-interface'}}) do p.destroy() end \
    f.recipes['small-electric-pole'].enabled = false f.recipes['medium-electric-pole'].enabled = true \
    local e = storage.engineers[storage.who].entity e.remove_item{name = 'small-electric-pole', count = 10000} e.insert{name = 'medium-electric-pole', count = 100} \
    storage.source = assert(s.create_entity{name = 'small-electric-pole', position = {16.5, 90.5}, force = f}) assert(s.create_entity{name = 'electric-energy-interface', position = {17, 92}, force = f}) rcon.print('{}')";

/// Lua: a paused goal of another's holds the ground `x0`..`x1` across rows 68..84, between the source and the block.
fn held(x0: i64, x1: i64) -> String {
    format!(
        "local G = mod('goals') storage.goals = storage.goals or {{}} storage.goals[storage.who] = {{next = 901, list = {{{{id = 'g900', kind = 'automate', item = 'pipe', rate = 1, origin = 'PLAYER', status = 'PAUSED_BY_OWNER', surface = 'nauvis', force = 'player', trace = {{}}, tasks = {{}}, samples = {{}}, units = {{}}, made = 0, \
        block = {{area = {{left_top = {{x = {x0}, y = 68}}, right_bottom = {{x = {x1}, y = 84}}}}, cells = {{}}, machines = {{}}, recipes = {{}}, outputs = {{}}}}}}}}}} G.touch(storage.goals[storage.who].list[1], storage.who) rcon.print('{{}}')"
    )
}

/// Lua: the run (the poles of the block's list before its own), how many of them are on the held ground, how many the goal's
/// boxes leave out, and the first one's distance from the source.
const RUN: &str = "local b = mod('block_build').get(storage.block) local g = mod('goals').get(storage.who, storage.goal) local s = game.surfaces[1] \
    local out = {phase = b.phase, why = b.why, on = 0, unboxed = 0, poles = 0} local room = storage.goals[storage.who].list[1].block \
    for _, t in ipairs(b.todo or {}) do if t.name == b.names.pole and t.position.y > 40 then out.poles = out.poles + 1 local p = t.position \
      out.first = out.first or mod('util').distance(p, storage.source.position) \
      if room and room.area and p.x > room.area.left_top.x and p.x < room.area.right_bottom.x and p.y > room.area.left_top.y and p.y < room.area.right_bottom.y then out.on = out.on + 1 end \
      local boxed = false for _, k in ipairs(g.hung.boxes or {}) do boxed = boxed or (p.x > k.left_top.x and p.x < k.right_bottom.x and p.y > k.left_top.y and p.y < k.right_bottom.y) end \
      if not boxed then out.unboxed = out.unboxed + 1 end end end \
    local m = s.find_entities_filtered{type = 'assembling-machine', force = 'player', limit = 1}[1] out.powered = m ~= nil and m.is_connected_to_electric_network() \
    rcon.print(helpers.table_to_json(out))";

/// The block's run once it is built: poles laid, all of them the goal's ground, none on another's, and the machines powered.
async fn built(server: &Server) -> R<Value> {
    wait(server, "the block built", |s| {
        s["phase"] == json!("measure") || s["phase"] == json!("done")
    })
    .await?;
    let run = modj(server, RUN).await?;
    check!(
        T,
        run["poles"].as_i64().unwrap_or(0) > 0
            && run["on"] == json!(0)
            && run["unboxed"] == json!(0)
            && run["powered"] == json!(true),
        "the run: {run}"
    );
    Ok(run)
}

/// The held ground spans the whole way: nothing is built through it, and the goal says there is no way.
pub(super) async fn claimed(server: &Server) -> R<()> {
    stage(server).await?;
    modj(server, FAR_SOURCE).await?;
    modj(server, &held(-90, 99)).await?;
    ask(server).await?;
    let got = server
        .until("the block's refusal or its run", 400.0, async || {
            let v = modj(server, RUN).await?;
            Ok((v["phase"] == json!("blocked") || v["poles"] != json!(0)).then_some(v))
        })
        .await?;
    check!(
        T,
        got["poles"] == json!(0)
            && got["why"]
                .as_str()
                .is_some_and(|w| w.contains("keeps off the ground another plan or goal holds")),
        "across held ground: {got}"
    );
    Ok(())
}

/// The held ground is only the straight way: the run goes round it.
pub(super) async fn round(server: &Server) -> R<()> {
    stage(server).await?;
    modj(server, FAR_SOURCE).await?;
    modj(server, &held(10, 23)).await?;
    ask(server).await?;
    built(server).await?;
    Ok(())
}

/// Medium poles from a small standing one: the first is within the small one's wire.
pub(super) async fn short_pole(server: &Server) -> R<()> {
    stage(server).await?;
    modj(server, FAR_SOURCE).await?;
    modj(server, &held(-90, -80)).await?;
    ask(server).await?;
    let run = built(server).await?;
    check!(
        T,
        run["first"].as_f64().is_some_and(|d| d <= 7.5),
        "the first hop: {run}"
    );
    Ok(())
}

/// Lua: water from row `from` to row `to`, clear across the way from the source.
fn water(from: i64, to: i64) -> String {
    format!(
        "local t = {{}} for x = -90, 99 do for y = {from}, {to} do t[#t + 1] = {{name = 'water', position = {{x, y}}}} end end game.surfaces[1].set_tiles(t) rcon.print('{{}}')"
    )
}

/// A river between the source and the block: the run gets over it.
pub(super) async fn river(server: &Server) -> R<()> {
    stage(server).await?;
    modj(server, FAR_SOURCE).await?;
    modj(server, &water(70, 74)).await?;
    modj(server, &held(-90, -80)).await?;
    ask(server).await?;
    built(server).await?;
    Ok(())
}

/// Water too wide for any pole: the refusal names it, not anybody's ground.
pub(super) async fn sea(server: &Server) -> R<()> {
    stage(server).await?;
    modj(server, FAR_SOURCE).await?;
    modj(server, &water(68, 82)).await?;
    modj(server, &held(-90, -80)).await?;
    ask(server).await?;
    let got = server
        .until("the block's refusal or its run", 400.0, async || {
            let v = modj(server, RUN).await?;
            Ok((v["phase"] == json!("blocked") || v["poles"] != json!(0)).then_some(v))
        })
        .await?;
    check!(
        T,
        got["why"]
            .as_str()
            .is_some_and(|w| w.contains("water, cliffs or buildings")),
        "over the sea: {got}"
    );
    Ok(())
}

/// Lua: the product machine at `b.todo`'s `n`th made an assembling-machine-2 of `quality`, kept in storage.at, and destroyed.
fn lose(n: usize, quality: &str) -> String {
    format!(
        "local b = mod('block_build').get(storage.block) local s, i = game.surfaces[1], 0 for _, t in ipairs(b.todo) do if t.recipe == b.product_recipe then i = i + 1 if i == {n} then \
          local m = s.find_entity(t.name, t.position) local new = s.create_entity{{name = 'assembling-machine-2', position = m.position, direction = m.direction, force = game.forces.player, quality = '{quality}', fast_replace = true, spill = false}} \
          mod('parts').built(new) storage.at = new.position new.die() end end end rcon.print('{{}}')"
    )
}

const BACK: &str = "local m = game.surfaces[1].find_entities_filtered{type = 'assembling-machine', position = storage.at, radius = 0.5}[1] rcon.print(helpers.table_to_json({name = m and m.name, quality = m and m.quality.name}))";

async fn back(server: &Server, what: &str) -> R<Value> {
    server
        .until(what, 200.0, async || {
            let v = modj(server, BACK).await?;
            Ok((!v["name"].is_null()).then_some(v))
        })
        .await
}

/// A rare machine destroyed with only normal ones to be had goes up normal; one that can't be had at all doesn't hold up
/// the next loss.
pub(super) async fn rare(server: &Server) -> R<()> {
    stage(server).await?;
    ask(server).await?;
    wait(server, "done", |s| s["phase"] == json!("done")).await?;
    modj(server, "game.forces.player.recipes['assembling-machine-2'].enabled = true storage.engineers[storage.who].entity.insert{name = 'assembling-machine-2', count = 5} rcon.print('{}')").await?;
    modj(server, &lose(1, "rare")).await?;
    let got = back(server, "the rare one put back").await?;
    check!(
        T,
        got == json!({"name": "assembling-machine-2", "quality": "normal"}),
        "put back as {got}"
    );
    modj(server, "game.forces.player.recipes['assembling-machine-2'].enabled = false local e = storage.engineers[storage.who].entity e.remove_item{name = 'assembling-machine-2', count = 1000} rcon.print('{}')").await?;
    modj(server, &lose(2, "normal")).await?;
    // (Past its tries: given up on for now.)
    later(server, 5000).await?;
    modj(server, "storage.engineers[storage.who].entity.insert{name = 'assembling-machine-1', count = 3} local b = mod('block_build').get(storage.block) \
        for _, t in ipairs(b.todo) do if t.recipe == 'iron-gear-wheel' then local m = game.surfaces[1].find_entity(t.name, t.position) storage.at = m.position m.die() break end end rcon.print('{}')").await?;
    let tick = "rcon.print(helpers.table_to_json({tick = game.tick}))";
    let from = modj(server, tick).await?["tick"].as_i64().unwrap_or(0);
    back(server, "the next loss put back").await?;
    let took = modj(server, tick).await?["tick"].as_i64().unwrap_or(0) - from;
    check!(
        T,
        took < 7200,
        "the next loss waited {took} ticks behind one that can't be had"
    );
    Ok(())
}

/// A player upgrades a done block's product machines: they are still counted, the watch doesn't call the block dead, and one
/// destroyed is built again as they had it.
pub(super) async fn upgraded(server: &Server) -> R<()> {
    stage(server).await?;
    ask(server).await?;
    wait(server, "done", |s| s["phase"] == json!("done")).await?;
    let up = modj(server, "local b = mod('block_build').get(storage.block) local s, f, n = game.surfaces[1], game.forces.player, 0 for _, t in ipairs(b.todo) do if t.recipe == b.product_recipe then \
        local m = s.find_entity(t.name, t.position) local new = s.create_entity{name = 'assembling-machine-2', position = m.position, direction = m.direction, force = f, fast_replace = true, spill = false} \
        if new then n = n + 1 mod('parts').built(new) storage.up = new end end end rcon.print(helpers.table_to_json({upgraded = n}))").await?;
    check!(
        T,
        up["upgraded"].as_i64().unwrap_or(0) > 0,
        "nothing upgraded: {up}"
    );
    let look = "local b = mod('block_build').get(storage.block) local made = mod('block_watch').look(b, storage.engineers[storage.who]) rcon.print(helpers.table_to_json({made = made}))";
    let a = modj(server, look).await?;
    later(server, 7200).await?;
    let b = modj(server, look).await?;
    check!(
        T,
        b["made"].as_f64().unwrap_or(0.0) > a["made"].as_f64().unwrap_or(0.0),
        "the upgraded machines aren't counted: {a} -> {b}"
    );
    let told = modj(server, "local B, W = mod('block_build'), mod('block_watch') local b = B.get(storage.block) local g = mod('goals').get(storage.who, storage.goal) \
        b.watch = {measured = 0.01, next = 0} local out = {} local function look() W.watch(b, function() return g end, function() out.released = true end, function() end) end \
        look() b.watch.made = b.watch.made - 1000 b.watch.tick = game.tick - 40000 look() b.watch = nil rcon.print(helpers.table_to_json(out))").await?;
    check!(
        T,
        told["released"].is_null(),
        "a working block taken for dead: {told}"
    );
    // A done block with no plan of its own is left out of the watch (it took the game down).
    modj(server, "storage.blocks.list[997] = {id = 997, engineer = storage.who, phase = 'done', takes = {}} rcon.print('{}')").await?;
    later(server, 200).await?;
    let bare = modj(server, "local b = storage.blocks.list[997] storage.blocks.list[997] = nil rcon.print(helpers.table_to_json({watch = b.watch}))").await?;
    check_eq!(
        T,
        bare["watch"],
        json!(false),
        "a block with nothing to judge: {bare}"
    );
    // A block nothing was released for, with no watch yet (an old save's): from its next look it only says that it stopped,
    // once for each reason, and takes the words back when it gives again.
    let said = modj(server, "local B, W, G = mod('block_build'), mod('block_watch'), mod('gui') local b = B.get(storage.block) local rec = storage.engineers[storage.who] \
        local g = mod('goals').get(storage.who, storage.goal) local note, notes, out = G.note, {}, {released = 0, before = g.hung.short and mod('words.init').say(g.hung.short) or ''} G.note = function(_, t) notes[#notes + 1] = t end \
        local function branches(on) for _, br in ipairs(b.site.taps.branches) do local belt = rec.entity.surface.find_entities_filtered{type = {'transport-belt', 'underground-belt'}, position = br.at}[1] \
            for lane, item in ipairs({br.lanes.left, br.lanes.right}) do local l = belt.get_transport_line(lane) l.clear() if on then for k = 0, 3 do l.insert_at(k / 4, {name = item}) end end end end end \
        local function watch() W.watch(b, function() return g end, function() out.released = out.released + 1 end, function() end) end \
        b.watch = nil watch() out.alone, out.planned = b.watch.alone, b.watch.measured == b.block.rate b.watch.told = 'words of an earlier build' \
        local function look(made) b.watch.made, b.watch.tick = W.look(b, rec) + made, game.tick - 7200 if made > 0 then b.watch.low = game.tick - 40000 else b.watch.ok = game.tick - 40000 end watch() return #notes end \
        branches(false) watch() out.cut = {look(1000), look(1000)} out.short = g.hung.short and mod('words.init').say(g.hung.short) branches(true) out.other = {look(1000), look(1000)} \
        branches(false) out.flip = {look(1000)} branches(true) out.flip[2] = look(1000) \
        out.right = look(-100000) out.after = g.hung.short and mod('words.init').say(g.hung.short) or '' out.notes = notes G.note, b.watch = note, nil branches(false) rcon.print(helpers.table_to_json(out))").await?;
    check!(
        T,
        said["alone"] == json!(true)
            && said["planned"] == json!(true)
            && said["released"] == json!(0)
            && said["cut"] == json!([1, 1])
            && said["other"] == json!([2, 2])
            && said["flip"] == json!([2, 2])
            && said["right"] == json!(2)
            && said["after"] == said["before"]
            && said["short"]
                .as_str()
                .is_some_and(|w| w.contains("no longer brings it enough"))
            && !said["notes"].to_string().contains("my own machines"),
        "a stopped block says so once for each reason: {said}"
    );
    modj(
        server,
        // (They upgraded it, so the engineer can have one to put back.)
        "game.forces.player.recipes['assembling-machine-2'].enabled = true storage.engineers[storage.who].entity.insert{name = 'assembling-machine-2', count = 2} \
        storage.at = storage.up.position storage.up.die() rcon.print('{}')",
    )
    .await?;
    let back = server
        .until("the destroyed one built again", 200.0, async || {
            let v = modj(server, "local m = game.surfaces[1].find_entities_filtered{type = 'assembling-machine', position = storage.at, radius = 0.5}[1] rcon.print(helpers.table_to_json({name = m and m.name}))").await?;
            Ok((!v["name"].is_null()).then_some(v))
        })
        .await?;
    check!(
        T,
        back["name"] == json!("assembling-machine-2"),
        "built again as {back}"
    );
    Ok(())
}

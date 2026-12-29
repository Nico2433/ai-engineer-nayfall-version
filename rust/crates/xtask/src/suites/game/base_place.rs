//! "The base" is a place the mod finds by itself: what `walk_to` takes, and what the look around says when away from it.
use super::*;
use crate::suites::util::{modj, wait_ticks};

/// A ground of its own with nothing on it, then one base, a lone furnace, a second base and another player's, then a place the
/// player named "base"; and the start.
pub(super) async fn the_base_is_found(c: &Ctx<'_>) -> R<()> {
    modj(
        c.server,
        concat!(
            "local s, rec = game.create_surface('aie-base-case'), storage.engineers[0] s.generate_with_lab_tiles = true ",
            "s.request_to_generate_chunks({0, 0}, 8) s.request_to_generate_chunks({-600, 0}, 3) s.force_generate_chunk_requests() ",
            "mod('jobs').stop(rec) ",
            "base_case = {surface = rec.entity.surface.name, at = rec.entity.position, auto = rec.auto} rec.auto = nil ",
            "rec.entity.teleport({0, 0}, s) rcon.print('{}')"
        ),
    )
    .await?;
    // (The base is read over some ticks: a walk asked for before there is a reading waits for it, and fails with no base.)
    c.tool("walk_to", json!({"place": "base"})).await?;
    let none = c.wait_for(&["job_done", "job_failed"], 60_000).await?;
    check!(
        "game/base-none",
        none["kind"] == json!("job_failed")
            && none.to_string().contains("no base on aie-base-case"),
        "{none}"
    );
    let seen = c.tool("observe", json!({})).await?;
    check!("game/base-none-seen", seen["base"].is_null(), "{seen}");
    let furnaces = |x: i32, n: i32| {
        format!(
            "local s = game.surfaces['aie-base-case'] for i = 0, {} do s.create_entity{{name = 'stone-furnace', position = {{{x} + 3 * i, 0}}, force = 'player'}} end storage.bases, storage.base_reads = nil, nil rcon.print('{{}}')",
            n - 1
        )
    };
    // A walk asked for while nothing is read yet waits for it and goes there.
    modj(c.server, &furnaces(200, 5)).await?;
    let walk = c.tool("walk_to", json!({"place": "base"})).await?;
    check!(
        "game/base-walk-waits",
        walk.to_string().contains("looking over"),
        "{walk}"
    );
    let done = c.wait_for(&["job_done", "job_failed"], 60_000).await?;
    check_eq!("game/base-walk", done["kind"], json!("job_done"), "{done}");
    let seen = c.tool("observe", json!({})).await?;
    check!("game/base-there", seen["base"].is_null(), "{seen}");
    modj(
        c.server,
        "storage.engineers[0].entity.teleport({0, 0}) rcon.print('{}')",
    )
    .await?;
    let seen = c.tool("observe", json!({})).await?;
    let far = seen["base"]["distance"].as_i64().unwrap_or(0);
    check!("game/base-seen", (195..=220).contains(&far), "{seen}");
    let walk = c.tool("walk_to", json!({"place": "base"})).await?;
    let said = walk["read_as"].as_str().unwrap_or_default();
    check!(
        "game/base-walk-said",
        said.contains("your force's base, at ("),
        "{walk}"
    );
    c.tool("stop", json!({})).await?;

    // A lone furnace out there is no second base; five of them are.
    modj(c.server, &furnaces(-600, 1)).await?;
    wait_ticks(c.server, 90).await?;
    let lone = modj(
        c.server,
        "local rec = storage.engineers[0] rec.entity.teleport({-500, 0}) rcon.print(helpers.table_to_json(mod('where').base(rec, nil, 0)))",
    )
    .await?;
    check!("game/base-lone", lone["x"].as_f64() > Some(0.0), "{lone}");
    modj(c.server, &furnaces(-597, 5)).await?;
    wait_ticks(c.server, 90).await?;
    let got = modj(
        c.server,
        concat!(
            "local W, rec, out = mod('where'), storage.engineers[0], {} rec.entity.teleport({0, 0}) ",
            "out.nearest = W.base(rec, nil, 0) rec.auto = {home = {x = -590, y = 0}} out.home = W.base(rec, nil, 0) rec.auto = nil ",
            "base_case.builder = W.builder W.builder = function(e) if e.position.x < -500 then return 9 end end ",
            "storage.bases = nil W.base(rec) rcon.print(helpers.table_to_json(out))"
        ),
    )
    .await?;
    wait_ticks(c.server, 90).await?;
    let theirs = modj(
        c.server,
        concat!(
            "local W, rec = mod('where'), storage.engineers[0] ",
            "local out = {theirs = W.base(rec, {index = 9, name = 'fay'})} W.builder = base_case.builder storage.bases = nil ",
            "rcon.print(helpers.table_to_json(out))"
        ),
    )
    .await?;
    let at = |key: &str| {
        (
            got[key]["x"].as_f64().unwrap_or(0.0),
            got[key]["which"].as_str().unwrap_or_default().to_string(),
        )
    };
    let (x, which) = at("nearest");
    check!(
        "game/base-nearest",
        x > 0.0 && which.contains("2 bases"),
        "{got}"
    );
    let (x, which) = at("home");
    check!(
        "game/base-home",
        x < 0.0 && which == "the base you work from",
        "{got}"
    );
    check!(
        "game/base-theirs",
        theirs["theirs"]["x"].as_f64() < Some(0.0)
            && theirs["theirs"]["which"] == json!("the base fay built"),
        "{theirs}"
    );

    wait_ticks(c.server, 90).await?;
    // A list of steps takes it too, and a place the player named "base" wins over what stands there.
    let listed = c
        .tool(
            "steps",
            json!({"steps": [{"action": "walk_to", "place": "base"}]}),
        )
        .await?;
    check!(
        "game/base-steps",
        listed["read_as"]
            .as_str()
            .unwrap_or_default()
            .contains("base"),
        "{listed}"
    );
    c.tool("stop", json!({})).await?;
    c.tool(
        "memory",
        json!({"action": "place", "name": "base", "x": 30, "y": 40}),
    )
    .await?;
    let named = modj(
        c.server,
        "local p = mod('memory').resolve_place(storage.engineers[0], 'base') rcon.print(helpers.table_to_json({x = p.x, y = p.y}))",
    )
    .await?;
    check_eq!(
        "game/base-named",
        named,
        json!({"x": 30, "y": 40}),
        "{named}"
    );
    // The start needs no name of its own; a "base" named on another planet is not this one's.
    let start = modj(
        c.server,
        concat!(
            "local rec, memory, out = storage.engineers[0], mod('memory'), {} ",
            "local p, said = memory.resolve_place(rec, 'the Spawn') out.spawn = {x = p.x, y = p.y, said = said} ",
            "for _, place in ipairs(rec.memory.places) do if place.name == 'base' then place.surface = 'nauvis' end end ",
            "local q, told = memory.resolve_place(rec, 'base') out.base = {x = q.x, said = told} ",
            "rcon.print(helpers.table_to_json(out))"
        ),
    )
    .await?;
    check!(
        "game/base-spawn",
        start["spawn"]["x"] == json!(0)
            && start["spawn"]["said"]
                .as_str()
                .is_some_and(|s| s.contains("start on aie-base-case")),
        "{start}"
    );
    check!(
        "game/base-elsewhere",
        start["base"]["x"].as_f64() != Some(30.0)
            && start["base"]["said"]
                .as_str()
                .is_some_and(|s| s.contains("is on nauvis")),
        "{start}"
    );
    c.tool("memory", json!({"action": "forget", "name": "base"}))
        .await?;
    a_named_place_shut_in_by_its_buildings(c).await?;
    modj(
        c.server,
        concat!(
            "local rec = storage.engineers[0] mod('jobs').stop(rec) ",
            "rec.entity.teleport(base_case.at, base_case.surface) rec.auto = base_case.auto ",
            "game.delete_surface('aie-base-case') base_case = nil rcon.print('{}')"
        ),
    )
    .await?;
    Ok(())
}

/// The owner's "ve a base": the point that stands for the base is the middle of a furnace with packed furnaces all round. A named
/// place is reached on the nearest ground there is a way to, and it says so; the same point given as coordinates is refused, saying
/// that the point itself is taken.
async fn a_named_place_shut_in_by_its_buildings(c: &Ctx<'_>) -> R<()> {
    modj(
        c.server,
        concat!(
            "local s, rec = game.surfaces['aie-base-case'], storage.engineers[0] mod('jobs').stop(rec) ",
            "for _, f in ipairs(s.find_entities_filtered{name = 'stone-furnace'}) do f.destroy() end ",
            "for i = 0, 8 do for j = 0, 8 do s.create_entity{name = 'steel-furnace', position = {88 + 2 * i, 24 + 2 * j}, force = 'player'} end end ",
            "rec.entity.teleport({0, 0}) storage.bases, storage.base_reads = nil, nil mod('where').base(rec) rcon.print('{}')"
        ),
    )
    .await?;
    wait_ticks(c.server, 90).await?;
    let at = modj(
        c.server,
        "local b = mod('where').base(storage.engineers[0]) rcon.print(helpers.table_to_json({x = b.x, y = b.y}))",
    )
    .await?;
    let (x, y) = (
        at["x"].as_f64().unwrap_or(0.0),
        at["y"].as_f64().unwrap_or(0.0),
    );
    check!(
        "game/base-block",
        (90.0..=102.0).contains(&x) && (26.0..=38.0).contains(&y),
        "the base's point is inside the block: {at}"
    );

    c.tool("walk_to", json!({"place": "base"})).await?;
    let done = c.wait_for(&["job_done", "job_failed"], 60_000).await?;
    check!(
        "game/base-shut-walk",
        done["kind"] == json!("job_done") && done.to_string().contains("can't be reached"),
        "{done}"
    );
    let off = modj(
        c.server,
        &format!("local p = storage.engineers[0].entity.position rcon.print(helpers.table_to_json({{d = mod('util').distance(p, {{x = {x}, y = {y}}})}}))"),
    )
    .await?;
    check!(
        "game/base-shut-near",
        off["d"].as_f64().is_some_and(|d| d <= 13.0),
        "{off}"
    );

    modj(
        c.server,
        "storage.engineers[0].entity.teleport({0, 0}) rcon.print('{}')",
    )
    .await?;
    c.tool("walk_to", json!({"x": x, "y": y})).await?;
    let refused = c.wait_for(&["job_done", "job_failed"], 60_000).await?;
    check!(
        "game/base-point-taken",
        refused["kind"] == json!("job_failed")
            && refused
                .to_string()
                .contains("the point itself is taken by the steel-furnace"),
        "{refused}"
    );

    modj(
        c.server,
        concat!(
            "local rec = storage.engineers[0] rec.entity.teleport({0, 0}) ",
            "base_case.car = rec.entity.surface.create_entity{name = 'car', position = {50, 32}, force = 'player'} ",
            "base_case.car.insert{name = 'coal', count = 20} rcon.print('{}')"
        ),
    )
    .await?;
    c.tool("drive", json!({"vehicle": "car", "place": "base"}))
        .await?;
    let driven = c.wait_for(&["job_done", "job_failed"], 90_000).await?;
    check!(
        "game/base-shut-drive",
        driven["kind"] == json!("job_done") && driven.to_string().contains("can't be reached"),
        "{driven}"
    );
    // The car penned in where it stands, near the place: nothing nearer to drive to, so it ends there and says so.
    modj(
        c.server,
        concat!(
            "local rec = storage.engineers[0] local e = rec.entity local s = e.surface mod('jobs').stop(rec) ",
            "local car = base_case.car car.set_driver(nil) car.teleport({70, 32}) car.speed = 0 ",
            "for k = -4, 4 do for _, p in ipairs({{70 + k, 28}, {70 + k, 36}, {66, 32 + k}, {74, 32 + k}}) do ",
            "s.create_entity{name = 'stone-wall', position = p, force = 'player'} end end ",
            "e.teleport(car.position) car.set_driver(e) rcon.print('{}')"
        ),
    )
    .await?;
    c.tool("drive", json!({"vehicle": "car", "place": "base"}))
        .await?;
    let penned = c.wait_for(&["job_done", "job_failed"], 90_000).await?;
    check!(
        "game/base-penned-drive",
        penned["kind"] == json!("job_done") && penned.to_string().contains("can't be reached"),
        "{penned}"
    );
    Ok(())
}

//! "The base" is a place the mod finds by itself: what `walk_to` takes, and what the look around says when away from it.
use super::*;
use crate::suites::util::modj;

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
    let none = c.game.tool("walk_to", json!({"place": "base"})).await?;
    check!(
        "game/base-none",
        !none.ok && none.error.contains("no base on aie-base-case"),
        "{}",
        none.error
    );
    let seen = c.tool("observe", json!({})).await?;
    check!("game/base-none-seen", seen["base"].is_null(), "{seen}");
    let furnaces = |x: i32, n: i32| {
        format!(
            "local s = game.surfaces['aie-base-case'] for i = 0, {} do s.create_entity{{name = 'stone-furnace', position = {{{x} + 3 * i, 0}}, force = 'player'}} end storage.bases = nil rcon.print('{{}}')",
            n - 1
        )
    };
    modj(c.server, &furnaces(200, 5)).await?;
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
    let done = c.wait_for(&["job_done", "job_failed"], 60_000).await?;
    check_eq!("game/base-walk", done["kind"], json!("job_done"), "{done}");
    let seen = c.tool("observe", json!({})).await?;
    check!("game/base-there", seen["base"].is_null(), "{seen}");

    // A lone furnace out there is no second base; five of them are.
    modj(c.server, &furnaces(-600, 1)).await?;
    let lone = modj(
        c.server,
        "local rec = storage.engineers[0] rec.entity.teleport({-500, 0}) rcon.print(helpers.table_to_json(mod('where').base(rec, nil, 0)))",
    )
    .await?;
    check!("game/base-lone", lone["x"].as_f64() > Some(0.0), "{lone}");
    modj(c.server, &furnaces(-597, 5)).await?;
    let got = modj(
        c.server,
        concat!(
            "local W, rec, out = mod('where'), storage.engineers[0], {} rec.entity.teleport({0, 0}) ",
            "out.nearest = W.base(rec, nil, 0) rec.auto = {home = {x = -590, y = 0}} out.home = W.base(rec, nil, 0) rec.auto = nil ",
            "local builder = W.builder W.builder = function(e) if e.position.x < -500 then return 9 end end storage.bases = nil ",
            "out.theirs = W.base(rec, {index = 9, name = 'fay'}, 0) W.builder = builder storage.bases = nil ",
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
    let (x, which) = at("theirs");
    check!(
        "game/base-theirs",
        x < 0.0 && which == "the base fay built",
        "{got}"
    );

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

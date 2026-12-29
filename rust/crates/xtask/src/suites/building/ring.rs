//! Shut in by a ring too wide for `shut_in`'s fine ground (8 tiles each way): every scene ends with a `walk_to` outside it.
use super::{lua, order_over};
use crate::R;
use crate::server::Server;
use serde_json::{Value, json as js};

/// Lua: `ring(w, h, what, gap)`, walls (or `what`) round `w` by `h` tiles of ground, the middle one of the east side left out
/// with `gap`. The ground is x 0 to w, y 0 to h.
const RING: &str = "local function wall(x, y, what) assert(s.create_entity{name = what or 'stone-wall', position = {x + 0.5, y + 0.5}, force = f}, 'no wall') end \
    local function ring(w, h, what, gap) for x = -1, w do wall(x, -1, what) wall(x, h, what) end \
    for y = 0, h - 1 do wall(-1, y, what) if not (gap and y == math.floor(h / 2)) then wall(w, y, what) end end end ";

async fn scene(server: &Server, setup: &str) -> R<()> {
    lua(
        server,
        &format!("{RING} clean_scene() game.speed = 6 {setup} storage.events = {{}} rcon.print(1)"),
    )
    .await?;
    Ok(())
}

async fn order(server: &Server, tool: &str, args: Value) -> R<String> {
    let sent = server.game("test-app").tool(tool, args).await?;
    Ok(if sent.ok {
        order_over(server).await?
    } else {
        sent.error
    })
}

/// Walks to (w + 8, h / 2). "out": got there with all `walls` (of `what`) standing again; else what kept it in.
async fn leave(server: &Server, w: i64, h: i64, what: &str, walls: i64) -> R<(String, String)> {
    lua(server, "storage.events = {} game.speed = 6 rcon.print(1)").await?;
    let to = (w as f64 + 8.0, h as f64 / 2.0);
    let ended = order(server, "walk_to", js!({"x": to.0, "y": to.1})).await?;
    let seen = lua(
        server,
        &format!(
            "game.speed = 1 local p = e.position rcon.print(tostring(math.abs(p.x - {}) < 3 and math.abs(p.y - {}) < 3) .. ' ' .. \
             s.count_entities_filtered{{name = '{what}'}} .. ' ' .. p.x .. ',' .. p.y)",
            to.0, to.1
        ),
    )
    .await?;
    println!("  walk out: {seen}; {ended}");
    let mut words = seen.split(' ');
    let there = words.next() == Some("true");
    let up: i64 = words.next().and_then(|n| n.parse().ok()).unwrap_or(-1);
    let word = if there && up == walls {
        "out".to_string()
    } else if there {
        format!("out, {up} of {walls} walls")
    } else if ended.contains("No path") && !ended.contains("shut in") {
        "no path".to_string()
    } else if ended.contains("shut in") {
        "said shut in".to_string()
    } else {
        "still in".to_string()
    };
    Ok((word, ended))
}

fn walls(w: i64, h: i64) -> i64 {
    2 * (w + 2) + 2 * h
}

/// The engineer at the west end of a 13 by 5 ring, whose last wall it puts up from there itself.
pub(super) async fn closed_by(server: &Server, ghost: bool) -> R<String> {
    let mark = if ghost {
        "assert(s.create_entity{name = 'entity-ghost', inner_name = 'stone-wall', position = {13.5, 2.5}, force = f})"
    } else {
        ""
    };
    scene(server, &format!("ring(13, 5, nil, true) e.teleport({{1.5, 2.5}}) e.insert{{name = 'stone-wall', count = 1}} {mark}")).await?;
    let ended = if ghost {
        order(
            server,
            "build_ghosts",
            js!({"x": 13, "y": 2, "radius": 20, "by_hand": true}),
        )
        .await?
    } else {
        order(
            server,
            "place",
            js!({"item": "stone-wall", "x": 13.5, "y": 2.5}),
        )
        .await?
    };
    let closed = lua(
        server,
        "rcon.print(s.count_entities_filtered{name = 'stone-wall'})",
    )
    .await?;
    if closed != walls(13, 5).to_string() {
        return Err(format!("not staged: {closed} walls after closing: {ended}"));
    }
    Ok(leave(server, 13, 5, "stone-wall", walls(13, 5)).await?.0)
}

pub(super) async fn wide(server: &Server) -> R<String> {
    scene(server, "ring(40, 20) e.teleport({3.5, 10.5})").await?;
    Ok(leave(server, 40, 20, "stone-wall", walls(40, 20)).await?.0)
}

/// A ring longer than it looks: not known to be shut in, so the plain words of no way there, not those of a pocket.
pub(super) async fn too_wide(server: &Server) -> R<String> {
    scene(server, "ring(140, 9) e.teleport({3.5, 4.5})").await?;
    Ok(leave(server, 140, 9, "stone-wall", walls(140, 9)).await?.0)
}

/// A ring of lamps, none of them a thing it takes down. Then one is gone, and the same walk goes by itself.
pub(super) async fn others(server: &Server, then_opened: bool) -> R<String> {
    let n = walls(20, 9);
    scene(server, "ring(20, 9, 'small-lamp') e.teleport({3.5, 4.5})").await?;
    let (word, ended) = leave(server, 20, 9, "small-lamp", n).await?;
    if !then_opened {
        let placed = ended.contains("x 0 to 20, y 0 to 9") && ended.contains("small-lamp");
        return Ok(if word == "said shut in" && placed {
            "said, with where".to_string()
        } else {
            word
        });
    }
    lua(server, "s.find_entities_filtered{name = 'small-lamp', position = {20.5, 4.5}}[1].destroy() rcon.print(1)").await?;
    Ok(leave(server, 20, 9, "small-lamp", n - 1).await?.0)
}

/// Sitting in a car inside the ring: out on foot, the car left where it was.
pub(super) async fn with_car(server: &Server) -> R<String> {
    scene(server, "ring(20, 9) local car = assert(s.create_entity{name = 'car', position = {5, 4.5}, force = f}) e.teleport({3.5, 4.5}) car.set_driver(e) assert(e.vehicle)").await?;
    let word = leave(server, 20, 9, "stone-wall", walls(20, 9)).await?.0;
    let car = lua(server, "local c = s.find_entities_filtered{name = 'car'}[1] rcon.print(tostring(c ~= nil and c.position.x < 20 and c.get_driver() == nil))").await?;
    Ok(if word == "out" && car != "true" {
        "out, the car moved".to_string()
    } else {
        word
    })
}

/// A biter near the ring: no wall of it is opened.
pub(super) async fn with_biters(server: &Server) -> R<String> {
    scene(server, "ring(20, 9) s.peaceful_mode = false e.teleport({3.5, 4.5}) local b = assert(s.create_entity{name = 'small-biter', position = {10.5, 24}, force = 'enemy'}) b.disabled_by_script = true b.destructible = false").await?;
    let (word, ended) = leave(server, 20, 9, "stone-wall", walls(20, 9)).await?;
    lua(server, "for _, b in pairs(s.find_entities_filtered{force = 'enemy'}) do b.destroy() end s.peaceful_mode = true rcon.print(1)").await?;
    Ok(if word == "said shut in" && ended.contains("enem") {
        "waits, says why".to_string()
    } else {
        word
    })
}

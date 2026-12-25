//! A `NO_ROOM` of the mod's, looked into by the suite on its own: every place beside the bus within the mod's reach, on
//! both sides, for free ground of the size the refusal names. The mod's search isn't asked: from the mod come only that
//! size and the block's tap columns. Two rules of the mod's are kept, since without them it finds ground no block can
//! use: one tile stays free on both long sides and past the block's end (docs/plans/bus-blocks.md), and every tap
//! needs a belt of the bus to stand on. Claimed ground and resources aren't looked at, which can only make it red.
use crate::suites::util::modj;
use crate::{R, check, server::Server};

/// The bus's two edge rows, read off the belts heading east at the mark's column, and the splitters on them before anything
/// of ours stands: kept for the looks.
const BUS: &str = "local s = game.surfaces.nauvis local rows = {} \
    for _, e in ipairs(s.find_entities_filtered{type = {'transport-belt', 'underground-belt'}, area = {{mx + 0.1, my - 8}, {mx + 0.9, my + 8}}}) do \
      if e.direction == defines.direction.east then rows[#rows + 1] = math.floor(e.position.y) end end \
    table.sort(rows) local look = {top = rows[1], bottom = rows[#rows], old = {}} storage.look = look \
    if look.top then for _, e in ipairs(s.find_entities_filtered{type = 'splitter', area = {{mx - 256, look.top + 0.1}, {mx + 256, look.bottom + 0.9}}}) do look.old[e.unit_number] = true end end \
    rcon.print(helpers.table_to_json({rows = rows}))";

/// The places: a block `w` along from each x the mod tries (64 past the mark; with a block of ours on the lines, also 64
/// before the mark or that block's first splitter, whichever is further up), `h` out from either edge of the bus. Free:
/// ground that exists, no water, and nothing standing but what a builder clears or walks through (cliffs stand). A tap
/// at column c needs belts heading east at c - 1 and c, here on either edge of the bus.
const LOOK: &str = "local s, look = game.surfaces.nauvis, storage.look \
    local through = {'resource', 'tree', 'simple-entity', 'character', 'item-entity', 'corpse', 'fire', 'sticker', 'projectile', 'explosion', 'construction-robot', 'logistic-robot'} \
    local function belt(x, y) for _, e in ipairs(s.find_entities_filtered{type = {'transport-belt', 'underground-belt', 'splitter'}, area = {{x + 0.4, y + 0.4}, {x + 0.6, y + 0.6}}}) do \
      if e.direction == defines.direction.east then return true end end end \
    local branches = mod('block_build').get(storage.block).block.branches \
    local function tapped(x) for _, b in ipairs(branches) do local c = x + b.x - 1 \
      if not (belt(c - 1, look.top) and belt(c, look.top) or belt(c - 1, look.bottom) and belt(c, look.bottom)) then return false end end return true end \
    local xs, seen = {}, {} local function add(x) if not seen[x] then seen[x] = true xs[#xs + 1] = x end end \
    for k = 0, 64 do add(mx + k) end \
    local before for _, e in ipairs(s.find_entities_filtered{type = 'splitter', area = {{mx - 256, look.top + 0.1}, {mx + 256, look.bottom + 0.9}}}) do \
      if not look.old[e.unit_number] then before = math.min(before or math.huge, math.floor(e.position.x)) end end \
    if before then local from = math.min(mx, before - w - 1) for k = 0, 64 do add(from - k) end end \
    local n, spots = 0, {} \
    for _, side in ipairs({'north', 'south'}) do local y = side == 'north' and look.top - h or look.bottom + 1 \
      for _, x in ipairs(xs) do local y0 = side == 'north' and y - 1 or y \
        local area = {{x - 0.9, y0 + 0.1}, {x + w + 0.9, y0 + h + 0.9}} \
        if tapped(x) and s.is_chunk_generated{math.floor((x - 1) / 32), math.floor(y0 / 32)} and s.is_chunk_generated{math.floor((x + w) / 32), math.floor((y0 + h) / 32)} \
            and s.count_tiles_filtered{area = area, collision_mask = 'water_tile'} == 0 \
            and not s.find_entities_filtered{area = area, type = through, invert = true, limit = 1}[1] then \
          n = n + 1 if #spots < 8 then spots[#spots + 1] = side .. ' of the bus, x ' .. x .. ' to ' .. x + w .. ', y ' .. y .. ' to ' .. y + h end end end end \
    rcon.print(helpers.table_to_json({n = n, spots = spots, places = 2 * #xs, before = before}))";

pub(super) async fn bus(server: &Server, mark: (i64, i64)) -> R<()> {
    let (x, y) = mark;
    let got = modj(server, &format!("local mx, my = {x}, {y} {BUS}")).await?;
    println!("the bus's rows at the mark, read off the ground: {got}");
    check!(
        super::T,
        !got["rows"][0].is_null(),
        "no belt heads east at the mark's column: {got}"
    );
    Ok(())
}

/// The size a refusal for want of room names: "needs W by H tiles".
pub(super) fn needs(why: &str) -> Option<(i64, i64)> {
    let (w, rest) = why
        .strip_prefix("NO_ROOM: the block needs ")?
        .split_once(" by ")?;
    let (h, _) = rest.split_once(" tiles")?;
    Some((w.parse().ok()?, h.parse().ok()?))
}

async fn look(server: &Server, mark: i64, (w, h): (i64, i64)) -> R<serde_json::Value> {
    let got = modj(server, &format!("local mx, w, h = {mark}, {w}, {h} {LOOK}")).await?;
    println!("  looked for {w} by {h} beside the bus: {got}");
    Ok(got)
}

/// Red when there is free ground for what was refused.
pub(super) async fn none_free(server: &Server, mark: i64, size: (i64, i64)) -> R<()> {
    let got = look(server, mark, size).await?;
    check!(
        super::T,
        got["n"] == serde_json::json!(0),
        "the mod refuses a {} by {} block for want of room, and there is free ground for one: {}",
        size.0,
        size.1,
        got
    );
    Ok(())
}

/// The look's own control, right after ground was cleared for a block of this size: it has to find it, or its "nowhere"
/// says nothing.
pub(super) async fn finds_the_cleared(server: &Server, mark: i64, size: (i64, i64)) -> R<()> {
    let got = look(server, mark, size).await?;
    check!(
        super::T,
        got["n"].as_i64().is_some_and(|n| n > 0),
        "the look finds no free ground right after it was cleared, so it can't confirm a refusal: {got}"
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::needs;

    #[test]
    fn a_refusal_for_want_of_room_names_its_size_and_nothing_else_does() {
        let why = "NO_ROOM: the block needs 14 by 42 tiles beside the bus, with a free tile on both sides and past its end, and its taps on the lines. north of the bus: x";
        assert_eq!(needs(why), Some((14, 42)));
        for other in [
            "NO_ROOM: something was built on the block's ground at (1,2)",
            "RATE_LIMIT: the block needs 14 by 42 tiles",
        ] {
            assert_eq!(needs(other), None, "{other}");
        }
    }
}

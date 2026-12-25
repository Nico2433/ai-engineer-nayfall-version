//! Taking from a line with somebody else's machines in it: another engineer's walk, another's machine and chest, a farm's
//! assembler. Asked of the mod's own functions, with a second engineer standing by.
use super::*;

/// Two engineers, `a` the app's and `b`; two rows of three assemblers making gears, four ready in each. (Two rows: with one machine
/// of each left out, the others still make one line.)
const SET: &str = "local b = storage.engineers[41] local a for id, rec in pairs(storage.engineers) do if id ~= 41 then a = rec end end local s, f = game.surfaces[1], game.forces.player \
    a.entity.clear_items_inside() b.entity.clear_items_inside() a.entity.teleport({10, 0}) b.entity.teleport({-40, 0}) \
    local row = {} for i = 1, 6 do local m = s.create_entity{name = 'assembling-machine-1', position = {24.5 + 4 * ((i - 1) % 3), 0.5 + 4 * math.floor((i - 1) / 3)}, force = f} \
      m.set_recipe('iron-gear-wheel') m.get_output_inventory().insert{name = 'iron-gear-wheel', count = 4} row[i] = m end \
    local args = {item = 'iron-gear-wheel', x = row[1].position.x, y = row[1].position.y, group = true, external = true}";

async fn ask(server: &Server, code: &str) -> R<String> {
    server.lua(&flat(120, true)).await?;
    // (An error left to the command line with a table for its value takes the game down.)
    let code = format!(
        "local ok, err = pcall(function() {SET} {code} end) if not ok then rcon.print(serpent.line(err)) end"
    );
    Ok(server.mod_lua(&code).await?.trim().to_string())
}

pub(super) async fn line_whose(server: &Server, feed: &mut Feed) -> R<()> {
    feed.game.tool("stop", json!({})).await?;
    feed.game
        .test_engineer(9, 41, Some("Other"), Some((-40.0, 0.0)))
        .await?;

    // Another engineer is already on its way to the nearest machine: this one goes to another.
    let claimed = "local J = mod('jobs') local list, floor, as = J.line_at(a, args) \
        local theirs = J.group_job(a, {item = args.item}, list, floor, as) theirs.target = row[1] local was = a.job a.job = theirs \
        b.entity.teleport({row[1].position.x, row[1].position.y - 3}) \
        local job = J.group_job(b, {item = args.item}, {table.unpack(list)}, floor, as) J.group_tick(b, job) J.group_tick(b, job) a.job = was \
        rcon.print(#list .. ' ' .. tostring(job.target ~= nil) .. ' ' .. tostring(job.target == row[1]))";
    let said = ask(server, claimed).await?;
    check_eq!(
        "tasks/line-claimed",
        said,
        "6 true false",
        "the other's machine is left to them"
    );

    // The other's machine and a farm's assembler are no part of the line, asked for by itself or pointed at.
    let others = "local J = mod('jobs') local was = b.built b.built = {[row[3].unit_number] = row[3]} \
        local goals = storage.goals storage.goals = {[0] = {next = 2, list = {{id = 'g1', status = 'ACTIVE', surface = s.name, \
          farm = {loop = {parts = {{role = 'assembler', position = row[4].position}}}}}}}} \
        local out = {} \
        for _, how in ipairs({'itself', 'pointed'}) do \
          if how == 'pointed' then local points = {} points[a.id] = {{x = args.x, y = args.y, surface = s.name, tick = game.tick, index = a.owner, by = 'owner'}} storage.request_points = points end \
          local list, _, asked = J.line_at(a, args) local has = {} for _, m in ipairs(list or {}) do has[m.unit_number] = true end \
          out[#out + 1] = how .. ' ' .. tostring(asked) .. ' ' .. #(list or {}) .. ' ' .. tostring(has[row[3].unit_number] == true) .. ' ' .. tostring(has[row[4].unit_number] == true) end \
        storage.request_points = nil storage.goals = goals b.built = was rcon.print(table.concat(out, '; '))";
    let said = ask(server, others).await?;
    check_eq!(
        "tasks/line-others-machines",
        said,
        "itself nil 4 false false; pointed asked 4 false false",
        "neither the other engineer's machine nor the farm's"
    );

    // The hint of a faster way names only chests it may name.
    let hint = "local J = mod('jobs') local list, floor, as = J.line_at(a, args) \
        local theirs = s.create_entity{name = 'steel-chest', position = {24.5, 6.5}, force = f} theirs.insert{name = args.item, count = 500} \
        local was = b.built b.built = {[theirs.unit_number] = theirs} \
        local first = J.group_job(a, {item = args.item, count = 200}, list, floor, as).hint \
        local open = s.create_entity{name = 'steel-chest', position = {28.5, 6.5}, force = f} open.insert{name = args.item, count = 300} \
        local second = J.group_job(a, {item = args.item, count = 200}, list, floor, as).hint b.built = was \
        rcon.print(tostring(first) .. ' | ' .. tostring(second))";
    let said = ask(server, hint).await?;
    check!(
        "tasks/line-hint",
        said.starts_with("nil | 300 iron-gear-wheel in 1 chest at (28.5,6.5)"),
        "only the chest it may name: {said}"
    );
    // (The cases after this one take the one engineer there is.)
    server
        .mod_lua("mod('roster').remove_engineer(41, true) rcon.print(1)")
        .await?;
    Ok(())
}

//! One replace order a vehicle (mod/scripts/crew/memory.lua).

use super::{json_of, lua, memory, until};
use crate::game::Game;
use crate::server::Server;
use crate::{R, check, check_eq};
use serde_json::json;

/// One vehicle has one replace order: a newer one takes the older's place and the answer says so, a guest's never the owner's; an
/// old save with two keeps the owner's newest. `best` builds the toughest of its kind it holds or can make, here the tank over the
/// car, and one destroyed vehicle gives one new one.
pub(super) async fn run(server: &Server, app: &Game) -> R<()> {
    let case = "memory/replace-one";
    let refused = lua(server, "local ok, err = pcall(M.add, rec, 'order', 'get me another', 'my car', 'best', 'Guest') rcon.print(tostring(ok) .. ' ' .. tostring(not ok and err.message))").await?;
    check!(
        case,
        refused.starts_with("false") && refused.contains("only they can change it"),
        "a guest's order over the owner's is refused: {refused}"
    );
    let newer = memory(app, json!({"action": "order", "text": "if your car breaks, get the best one you can", "name": "my car", "replace": "best"})).await?;
    check_eq!(
        case,
        newer["note"],
        json!("replaces what you asked before: same"),
        "the answer says so: {newer}"
    );
    lua(server, "rec.entity.insert{name = 'car', count = 1} rec.entity.insert{name = 'tank', count = 1} rec.entity.insert{name = 'coal', count = 40} storage.ai_turn = {} M.vehicle(rec, 'my car').entity.die() rcon.print('ok')").await?;
    until(
        server,
        "the replacement",
        "M.replacing(rec) == nil and M.vehicle(rec, 'my car') ~= nil",
    )
    .await?;
    check_eq!(
        case,
        json_of(server, "(function() local n = 0 for _, v in ipairs(rec.memory.vehicles) do if v.label == 'my car' then n = n + 1 end end return {name = M.vehicle(rec, 'my car').entity.name, named = n, tanks = s.count_entities_filtered{name = 'tank'}, cars = s.count_entities_filtered{name = 'car'}} end)()").await?,
        json!({"name": "tank", "named": 1, "tanks": 1, "cars": 0}),
        "one vehicle built, the tank, and one memory of the name"
    );
    // The best that can be had: with the tank's recipe locked again, the car in the pack is placed, not a tank waited for.
    lua(server, "rec.entity.insert{name = 'car', count = 1} s.create_entity{name = 'car', position = {60, -60}, force = 'player'}.destroy() rec.entity.force.recipes['tank'].enabled = false storage.ai_turn = {} M.vehicle(rec, 'my car').entity.die() rcon.print('ok')").await?;
    until(
        server,
        "the replacement by what can be had",
        "M.replacing(rec) == nil and M.vehicle(rec, 'my car') ~= nil",
    )
    .await?;
    check_eq!(
        case,
        json_of(server, "{M.vehicle(rec, 'my car').entity.name}").await?,
        json!(["car"]),
        "the car held stands in for the tank that can't be made"
    );
    // (The tank again, for what comes after.)
    lua(server, "rec.entity.force.recipes['tank'].enabled = true rec.entity.insert{name = 'tank', count = 1} storage.ai_turn = {} M.vehicle(rec, 'my car').entity.die() rcon.print('ok')").await?;
    until(
        server,
        "the tank again",
        "M.replacing(rec) == nil and M.vehicle(rec, 'my car') ~= nil and M.vehicle(rec, 'my car').entity.name == 'tank'",
    )
    .await?;
    // What isn't the vehicle asked for leaves the order standing: a car beside the order for a new tank, and a tank put up on another
    // planet than the one it was lost on.
    check_eq!(
        case,
        json_of(server, "(function() M.add(rec, 'order', 'the same again', 'my car', 'same') rec.entity.remove_item{name = 'tank', count = 10} rec.entity.force.recipes['tank'].enabled = false M.vehicle(rec, 'my car').entity.die() local R = mod('replace') local car = s.create_entity{name = 'car', position = {50, 50}, force = 'player'} R.placed(rec, car) local after_car = M.replacing(rec) ~= nil car.destroy() local far = game.surfaces.elsewhere or game.create_surface('elsewhere') far.request_to_generate_chunks({0, 0}, 1) far.force_generate_chunk_requests() local tank = far.create_entity{name = 'tank', position = {0, 0}, force = 'player'} R.placed(rec, tank) local after_tank = M.replacing(rec) ~= nil tank.destroy() rec.entity.force.recipes['tank'].enabled = true rec.entity.insert{name = 'tank', count = 1} storage.ai_turn = {} return {car = after_car, elsewhere = after_tank} end)()").await?,
        json!({"car": true, "elsewhere": true}),
        "neither a car nor a tank elsewhere ends the order for the tank"
    );
    until(
        server,
        "the tank after all",
        "M.replacing(rec) == nil and M.vehicle(rec, 'my car') ~= nil and M.vehicle(rec, 'my car').entity.name == 'tank'",
    )
    .await?;
    check_eq!(
        case,
        json_of(server, "(function() for i = #rec.memory.entries, 1, -1 do if rec.memory.entries[i].replace then table.remove(rec.memory.entries, i) end end local _, a = M.add(rec, 'order', 'a new one please', 'my car', 'same', 'Ann') local _, b = M.add(rec, 'order', 'the best please', 'my car', 'best', 'Bo') local e, c = M.add(rec, 'order', 'just the same', 'my car', 'same') local n = 0 for _, x in ipairs(rec.memory.entries) do if x.replace then n = n + 1 end end M.forget(rec, e.id) return {first = a, guest = b, owner = c, left = n} end)()").await?,
        json!({"guest": "replaces what Ann asked before: same", "owner": "replaces what Bo asked before: best", "left": 1}),
        "one guest's over another's, then the owner's over a guest's"
    );
    check_eq!(
        case,
        json_of(server, "(function() local es, id = rec.memory.entries, M.vehicle(rec, 'my car').id local function put(how, by) es[#es + 1] = {id = 900 + #es, kind = 'order', text = how, tick = game.tick, vehicle = id, replace = how, by = by} end put('same') put('best') put('same', 'Ann') M.migrate() local left = {} for i = #es, 1, -1 do if es[i].replace then left[#left + 1] = es[i].replace .. ' ' .. tostring(es[i].by) table.remove(es, i) end end return left end)()").await?,
        json!(["best nil"]),
        "an old save with several: the owner's newest stays"
    );
    check_eq!(
        case,
        json_of(server, "(function() local c = s.create_entity{name = 'car', position = {60, 60}, force = 'player'} local vs = rec.memory.vehicles vs[#vs + 1] = {id = 990, label = 'gone car', entity = c, entity_name = 'car', x = 60, y = 60} c.destroy() local ok, err = pcall(M.migrate) local n = 0 for _, v in ipairs(vs) do if v.id == 990 then n = n + 1 end end return {ok = ok, err = tostring(err), left = n} end)()").await?,
        json!({"ok": true, "err": "nil", "left": 0}),
        "a vehicle whose mod was taken out is forgotten when the save loads, it doesn't stop the load"
    );
    Ok(())
}

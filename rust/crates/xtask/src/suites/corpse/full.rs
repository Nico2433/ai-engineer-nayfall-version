//! Its corpse, and a chest with things in it, with a pack that can't hold it all: nothing is thrown on the ground.
use super::*;

const WHO: &str = "local e = storage.engineers[0].entity local s = game.surfaces[1] ";

async fn at(server: &Server, code: &str) -> R<String> {
    Ok(mod_ctx(server, &format!("{WHO} {code}"))
        .await?
        .trim()
        .to_string())
}

/// Every slot of the pack taken but `free`, and nothing worn.
async fn fill(server: &Server, free: u32) -> R<String> {
    at(
        server,
        &format!(
            "for _, i in ipairs({{'character_guns', 'character_ammo', 'character_armor'}}) do e.get_inventory(defines.inventory[i]).clear() end \
             local inv = e.get_main_inventory() inv.clear() for i = 1, #inv - {free} do inv[i].set_stack{{name = 'iron-plate', count = 100}} end rcon.print('ok')"
        ),
    )
    .await
}

/// Items lying on the ground, the plates of `name` in corpses and the pack together, the corpses standing.
async fn tally(server: &Server, name: &str) -> R<String> {
    at(
        server,
        &format!(
            "local n, c = e.get_item_count('{name}'), s.find_entities_filtered{{type = 'character-corpse'}} \
             for _, x in pairs(c) do n = n + x.get_item_count('{name}') end \
             for _, x in pairs(s.find_entities_filtered{{name = 'steel-chest'}}) do n = n + x.get_item_count('{name}') end \
             rcon.print(#s.find_entities_filtered{{type = 'item-entity'}} .. ' ' .. n .. ' ' .. #c)"
        ),
    )
    .await
}

async fn done(server: &Server, feed: &mut Feed, tool: &str, args: Value) -> R<Value> {
    feed.poll().await?;
    let from = feed.events.len();
    let r = feed.game.tool(tool, args.clone()).await?;
    check!("full/tool", r.ok, "{tool} {args}: {}", r.error);
    let found = |f: &Feed| {
        f.events[from..]
            .iter()
            .find(|e| e["kind"] == "job_done" || e["kind"] == "job_failed")
            .cloned()
    };
    feed.until(server, "the job's end", 60.0, |f| found(f).is_some())
        .await?;
    Ok(found(feed).unwrap_or(Value::Null))
}

/// Dies at (x, 5) carrying `give`, and comes back at the start with every slot but `free` taken.
async fn die_and_return(server: &Server, feed: &mut Feed, give: &str, free: u32) -> R<()> {
    let bare = "for _, i in ipairs({'character_main', 'character_guns', 'character_ammo', 'character_armor'}) do e.get_inventory(defines.inventory[i]).clear() end";
    at(
        server,
        &format!("{bare} e.teleport({{20, 5}}) {give} e.die() rcon.print('ok')"),
    )
    .await?;
    mod_ctx(server, NO_AUTO).await?;
    feed.game.test_spawn(Some((0.0, 0.0)), None, None).await?;
    fill(server, free).await?;
    Ok(())
}

/// Everything each stack carries, wherever it is on the engineer.
const STATE: &str = "local function say(s) local d = s.name .. ' x' .. s.count .. ' h' .. string.format('%.2f', s.health) \
    if s.type == 'ammo' then d = d .. ' ammo ' .. s.ammo end if s.type == 'repair-tool' then d = d .. ' durability ' .. s.durability end \
    if s.prototype.get_spoil_ticks() > 0 then d = d .. ' spoil ' .. string.format('%.1f', s.spoil_percent) end \
    if s.grid then for _, q in ipairs(s.grid.equipment) do d = d .. ' ' .. q.name .. '@' .. math.floor(q.energy) end end \
    if s.is_blueprint_book then local inner = s.get_inventory(defines.inventory.item_main) for k = 1, #inner do if inner[k].valid_for_read then \
    d = d .. ' [' .. tostring(inner[k].label) .. ' ' .. #(inner[k].get_blueprint_entities() or {}) .. ']' end end end return d end \
    local out = {} for _, i in ipairs({'character_main', 'character_guns', 'character_ammo', 'character_armor'}) do local inv = e.get_inventory(defines.inventory[i]) \
    for k = 1, #inv do if inv[k].valid_for_read then out[#out + 1] = say(inv[k]) end end end table.sort(out) rcon.print(table.concat(out, ' | '))";

/// Stacks that carry something: a charged grid, a half magazine, a worn tool, a damaged part, a book, a vehicle item and what spoils.
const CARRIED: &str = "local main = e.get_main_inventory() local function add(spec) assert(main.insert(spec) > 0, spec.name) return main.find_item_stack(spec.name) end \
    add{name = 'modular-armor'}.grid.put{name = 'battery-equipment'}.energy = 12345 add{name = 'firearm-magazine', count = 1, ammo = 3} \
    add{name = 'repair-pack'}.durability = 120 add{name = 'iron-gear-wheel', count = 3, health = 0.5} \
    local book = add{name = 'blueprint-book'}.get_inventory(defines.inventory.item_main) book.insert{name = 'blueprint'} \
    book[1].set_blueprint_entities({{entity_number = 1, name = 'iron-chest', position = {0.5, 0.5}}}) book[1].label = 'mine' \
    local v = add{name = 'spidertron'} v.create_grid() v.grid.put{name = 'battery-equipment'}.energy = 999 \
    if prototypes.item['nutrients'] then add{name = 'nutrients', count = 5, spoil_percent = 0.5} end";

/// The same load taken by the game's own mining and by the engineer's way: nothing a stack carries is lost.
async fn carried_along(server: &Server, feed: &mut Feed) -> R<()> {
    let bare = "for _, i in ipairs({'character_main', 'character_guns', 'character_ammo', 'character_armor'}) do e.get_inventory(defines.inventory[i]).clear() end";
    die_and_return(server, feed, CARRIED, 0).await?;
    at(server, &format!("{bare} assert(e.mine_entity(s.find_entities_filtered{{type = 'character-corpse'}}[1], true)) rcon.print('ok')")).await?;
    let game = at(server, STATE).await?;
    die_and_return(server, feed, CARRIED, 0).await?;
    at(server, &format!("{bare} rcon.print('ok')")).await?;
    done(server, feed, "recover_corpse", json!({})).await?;
    let ours = at(server, STATE).await?;
    check!(
        "full/carried",
        ours == game && game.contains("durability 120") && game.contains("battery-equipment@999"),
        "as the game's mining gives it: {game} || {ours}"
    );
    Ok(())
}

pub(super) async fn full_pack(server: &Server, feed: &mut Feed) -> R<()> {
    let clean = "local s=game.surfaces[1] \
        for _, u in pairs(s.find_entities_filtered{type={'unit','character-corpse','turret','unit-spawner','character','item-entity'}}) do u.destroy() end \
        local r=storage.engineers[0] r.deaths=nil r.corpse=nil r.corpses=nil r.corpse_forgotten=nil mod('stopped').let_go(r) rcon.print(1)";
    feed.game.tool("stop", json!({})).await?;
    mod_ctx(server, clean).await?;
    feed.game.test_spawn(Some((0.0, 0.0)), None, None).await?;
    carried_along(server, feed).await?;
    mod_ctx(server, clean).await?;
    feed.game.test_spawn(Some((0.0, 0.0)), None, None).await?;
    let load = "e.insert{name = 'steel-plate', count = 3000} e.insert{name = 'modular-armor'} e.insert{name = 'submachine-gun'}";

    die_and_return(server, feed, load, 2).await?;
    let r = done(server, feed, "recover_corpse", json!({})).await?;
    let t = tally(server, "steel-plate").await?;
    check!(
        "full/recover",
        r["kind"] == "job_done"
            && r["data"]["result"]["needs_room"]
                .as_str()
                .unwrap_or("")
                .contains("steel-plate")
            && t == "0 3000 1",
        "what doesn't fit stays in the corpse, and is said: {t} {r}"
    );
    let worn = at(server, "rcon.print(e.get_inventory(defines.inventory.character_armor).get_item_count() .. e.get_inventory(defines.inventory.character_guns).get_item_count('submachine-gun'))").await?;
    check_eq!("full/gear-first", worn, "11", "armor and gun are on");

    // It doesn't go back by itself while there is no room, and does once there is.
    mod_ctx(server, "storage.engineers[0].corpse_forgotten = nil storage.engineers[0].corpses[1].next_check = 0 rcon.print(1)").await?;
    tokio::time::sleep(Duration::from_secs(3)).await;
    let idle = at(
        server,
        "rcon.print(tostring(storage.engineers[0].job == nil))",
    )
    .await?;
    check_eq!("full/waits", idle, "true", "no trip with a full pack");
    at(server, "e.get_main_inventory().clear() rcon.print('ok')").await?;
    server
        .until(
            "the rest to be fetched once there is room",
            60.0,
            async || Ok((tally(server, "steel-plate").await?.ends_with(" 0")).then_some(())),
        )
        .await?;

    die_and_return(server, feed, load, 2).await?;
    let r = done(server, feed, "pick_up", json!({"x": 20, "y": 5})).await?;
    let t = tally(server, "steel-plate").await?;
    check!(
        "full/pick-up",
        r["data"]["result"]["needs_room"]
            .as_str()
            .unwrap_or("")
            .contains("steel-plate")
            && t == "0 3000 1",
        "picking the corpse up does the same: {t} {r}"
    );

    mod_ctx(server, clean).await?;
    feed.game.test_spawn(Some((0.0, 0.0)), None, None).await?;
    at(server, "local c = s.create_entity{name = 'steel-chest', position = {6.5, 0.5}, force = e.force} c.insert{name = 'steel-plate', count = 1000} rcon.print('ok')").await?;
    fill(server, 2).await?;
    let r = done(
        server,
        feed,
        "pick_up",
        json!({"x": 6.5, "y": 0.5, "force": true}),
    )
    .await?;
    let t = tally(server, "steel-plate").await?;
    check!(
        "full/chest",
        t == "0 1000 0"
            && r["kind"] == "job_failed"
            && r["data"]["reason"].as_str().unwrap_or("").contains("full"),
        "a chest with more than fits keeps the rest: {t} {r}"
    );
    at(server, "e.get_main_inventory().clear() rcon.print('ok')").await?;
    Ok(())
}

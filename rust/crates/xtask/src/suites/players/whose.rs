//! Whose things are whose: bob places buildings as a player does (from their own hand, and from a blueprint their robots build), so
//! `last_user` is what the game sets, and each rule that asks about it is put to ann's engineer (bob may not use it) and to bob's
//! own. With "use the force's production" off and on: the rules don't change with it.
use super::{modl, pixel, place, toggle_window};
use crate::server::{Client, Server};
use crate::suites::roster::setting;
use crate::suites::util::{Feed, flat, modj, tpl};
use crate::{R, check};
use serde_json::{Value, json};
use std::time::Duration;

const C: &str = "players/whose";
/// Where bob's robots ring whoever stands here with furnaces.
const RING: (f64, f64) = (-30.0, 30.0);
/// Where bob's blueprint leaves two pipe ghosts no robot has a pipe for.
const GHOSTS: (f64, f64) = (-30.0, 52.0);
const CAR: (f64, f64) = (2.0, 42.0);
const TOWER: (f64, f64) = (20.5, 40.5);
const ASSEMBLER: (f64, f64) = (2.5, 20.5);
const CHEST: (f64, f64) = (12.5, 20.5);

/// Clicks `at` on bob's screen until `there` counts something. (The client learns a moment late what it was given to hold, and a
/// click before it does places nothing: it is clicked again.)
async fn click_until(
    server: &Server,
    bob: &mut Client,
    (px, py): (f64, f64),
    what: &str,
    there: &str,
) -> R<()> {
    server
        .until_every(what, 30.0, Duration::from_secs(1), async || {
            if server.lua(there).await?.trim() != "0" {
                return Ok(Some(()));
            }
            bob.click(px, py, 1, 0.1).await?;
            Ok(None)
        })
        .await
}

/// Bob's character goes beside (x, y) and clicks there with `item` in hand; what stands there then is theirs.
async fn by_hand(server: &Server, bob: &mut Client, item: &str, (x, y): (f64, f64)) -> R<()> {
    place(server, bob, x - 6.0, y).await?;
    server
        .lua(&format!(
            // (Two: a second click finds the hand still full, and opens nothing.)
            "game.get_player({}).cursor_stack.set_stack{{name = '{item}', count = 2}} rcon.print(1)",
            bob.index
        ))
        .await?;
    let theirs = format!(
        "local e = game.surfaces[1].find_entities_filtered{{name = '{item}', position = {{{x}, {y}}}, radius = 2}}[1] \
         rcon.print((e and e.last_user and e.last_user.index == {}) and 1 or 0)",
        bob.index
    );
    let what = format!("bob's {item} to stand");
    click_until(server, bob, pixel(6.0, 0.0), &what, &theirs).await
}

/// Bob stamps a blueprint of `entities` centred on (x, y) with a click.
async fn stamp(server: &Server, bob: &mut Client, entities: &str, (x, y): (f64, f64)) -> R<()> {
    place(server, bob, x + 8.0, y).await?;
    let held = server
        .lua(&format!(
            "local p = game.get_player({}) p.cursor_stack.set_stack('blueprint') \
             p.cursor_stack.set_blueprint_entities({entities}) rcon.print(tostring(p.cursor_stack.is_blueprint_setup()))",
            bob.index
        ))
        .await?;
    check!(C, held.trim() == "true", "bob holds the blueprint: {held}");
    // (The blueprint stays in hand until what it places is there.)
    let there = format!(
        "rcon.print(game.surfaces[1].count_entities_filtered{{type = 'entity-ghost', position = {{{x}, {y}}}, radius = 5}})"
    );
    click_until(server, bob, pixel(-8.0, 0.0), "bob's ghosts", &there).await?;
    server
        .lua(&format!(
            "game.get_player({}).cursor_stack.clear() rcon.print(1)",
            bob.index
        ))
        .await?;
    Ok(())
}

/// Bob builds everything the rules are asked about.
async fn build(server: &Server, bob: &mut Client) -> R<()> {
    server.lua(&flat(64, true)).await?;
    // (The goals of the cases before stood on what `flat` took away.)
    modl(
        server,
        "for _, k in ipairs({'test_goal', 'tap_goal'}) do if storage[k] then mod('parts').forget(storage[k]) storage[k] = nil end end \
         local s = game.surfaces[1] local f = game.forces.player f.chart(s, {{-64, -64}, {64, 64}}) \
         local port = s.create_entity{name = 'roboport', position = {-14, 30}, force = f} \
         s.create_entity{name = 'substation', position = {-10, 30}, force = f} \
         s.create_entity{name = 'electric-energy-interface', position = {-9, 33}, force = f} \
         port.get_inventory(defines.inventory.roboport_robot).insert{name = 'construction-robot', count = 10} \
         s.create_entity{name = 'storage-chest', position = {-10.5, 27.5}, force = f}.insert{name = 'stone-furnace', count = 8} rcon.print(1)",
    )
    .await?;
    let ring: Vec<String> = [-2, 0, 2]
        .iter()
        .flat_map(|&x| [-2, 0, 2].iter().map(move |&y| (x, y)))
        .filter(|&p| p != (0, 0))
        .enumerate()
        .map(|(i, (x, y))| {
            format!(
                "{{entity_number = {}, name = 'stone-furnace', position = {{{x}, {y}}}}}",
                i + 1
            )
        })
        .collect();
    stamp(server, bob, &format!("{{{}}}", ring.join(", ")), RING).await?;
    let built = tpl(
        "local n = 0 for _, m in ipairs(game.surfaces[1].find_entities_filtered{name = 'stone-furnace', position = {@x@, @y@}, radius = 4}) do \
         if m.last_user and m.last_user.index == @bob@ then n = n + 1 end end rcon.print(n)",
        &[("x", &RING.0), ("y", &RING.1), ("bob", &bob.index)],
    );
    server
        .until(
            "bob's robots to build their ring, theirs",
            90.0,
            async || Ok((server.lua(&built).await?.trim() == "8").then_some(())),
        )
        .await?;
    stamp(
        server,
        bob,
        "{{entity_number = 1, name = 'pipe', position = {-1, 0}}, {entity_number = 2, name = 'pipe', position = {1, 0}}}",
        GHOSTS,
    )
    .await?;
    for (item, at) in [
        ("car", CAR),
        ("agricultural-tower", TOWER),
        ("assembling-machine-1", ASSEMBLER),
        ("wooden-chest", CHEST),
    ] {
        by_hand(server, bob, item, at).await?;
    }
    let ready = modj(
        server,
        &tpl(
            "local s = game.surfaces[1] local a = s.find_entity('assembling-machine-1', {@ax@, @ay@}) a.set_recipe('iron-gear-wheel') \
             local c = s.find_entity('wooden-chest', {@cx@, @cy@}) c.insert{name = 'copper-plate', count = 7} \
             local n = 0 for _, g in ipairs(s.find_entities_filtered{type = 'entity-ghost'}) do if g.last_user and g.last_user.index == @bob@ then n = n + 1 end end \
             rcon.print(helpers.table_to_json({ghosts = n, recipe = a.get_recipe() and a.get_recipe().name}))",
            &[
                ("ax", &ASSEMBLER.0),
                ("ay", &ASSEMBLER.1),
                ("cx", &CHEST.0),
                ("cy", &CHEST.1),
                ("bob", &bob.index),
            ],
        ),
    )
    .await?;
    check!(
        C,
        ready == json!({"ghosts": 2, "recipe": "iron-gear-wheel"}),
        "bob's ghosts and machine: {ready}"
    );
    Ok(())
}

/// What the rules answer to engineer `id`, asked of the mod's own functions with bob's things round it.
async fn verdict(server: &Server, id: i64) -> R<Value> {
    modj(
        server,
        &tpl(
            r#"local rec = storage.engineers[@id@] local e, s = rec.entity, game.surfaces[1]
local out = {}
local was_built, was_home = rec.built, rec.auto and rec.auto.home
if rec.auto then rec.auto.home = nil end
rec.built = {}
local tower = s.find_entity('agricultural-tower', {@tx@, @ty@})
e.teleport({10, 30})
local ok, why = pcall(mod('goals').add_farm_at, rec, 'iron-plate', tower.position)
out.farm = ok and 'made' or (type(why) == 'table' and why.message or tostring(why))
out.salvage = mod('salvage').standing(rec, 'stone-furnace')
local ghost = s.find_entities_filtered{type = 'entity-ghost'}[1]
out.ghost = mod('access').ghost_allowed(rec, ghost)
e.teleport({@vx@, @vy@ + 3})
local car = mod('defense').arm_vehicle(rec)
out.car = car ~= nil
e.teleport({@rx@, @ry@})
local shut = mod('shut_in').start(rec)
out.shut = shut == true and 'out' or tostring(shut)
rec.escape = nil
e.teleport({10, 30})
rec.built = was_built
if rec.auto then rec.auto.home = was_home end
rcon.print(helpers.table_to_json(out))"#,
            &[
                ("id", &id),
                ("tx", &TOWER.0),
                ("ty", &TOWER.1),
                ("vx", &CAR.0),
                ("vy", &CAR.1),
                ("rx", &RING.0),
                ("ry", &RING.1),
            ],
        ),
    )
    .await
}

fn said(v: &Value, key: &str) -> String {
    v[key].as_str().unwrap_or_default().to_string()
}

/// Ann's engineer (`ann`) leaves bob's things alone, bob's own (`theirs`) may work them.
async fn rules(server: &Server, id: i64, theirs: i64) -> R<()> {
    let ann = verdict(server, id).await?;
    check!(
        "players/whose-farm",
        said(&ann, "farm").contains("isn't one you may use"),
        "ann's engineer, a farm on bob's tower: {ann}"
    );
    check!(
        "players/whose-salvage",
        ann["salvage"] == false,
        "ann's engineer takes bob's furnace for its own: {ann}"
    );
    check!(
        "players/whose-ghost",
        ann["ghost"] == false,
        "ann's engineer may build bob's ghost: {ann}"
    );
    check!(
        "players/whose-car",
        ann["car"] == false,
        "ann's engineer arms bob's car: {ann}"
    );
    check!(
        "players/whose-shut-in",
        said(&ann, "shut").contains("(bob's)")
            && said(&ann, "shut").contains("taking one or two of mine down wouldn't get me out"),
        "ann's engineer shut in by bob's furnaces: {ann}"
    );
    let bob = verdict(server, theirs).await?;
    check!(
        "players/whose-own",
        said(&bob, "farm").contains("No seed")
            && bob["salvage"] == true
            && bob["ghost"] == true
            && bob["car"] == true
            && bob["shut"] == "out",
        "bob's engineer, with its owner's things: {bob}"
    );
    Ok(())
}

/// Ann allows bob: what asks who may use the engineer says yes; what asks whose it is does not change.
async fn allowed(server: &Server, id: i64) -> R<()> {
    setting(server, "ai-engineer-access", json!("whitelist")).await?;
    setting(server, "ai-engineer-whitelist", json!("bob")).await?;
    let v = verdict(server, id).await?;
    check!(
        "players/whose-allowed",
        said(&v, "farm").contains("No seed")
            && v["salvage"] == true
            && v["ghost"] == true
            && v["car"] == false
            && said(&v, "shut").contains("(bob's)"),
        "bob allowed to use ann's engineer: {v}"
    );
    setting(server, "ai-engineer-access", json!("owner")).await?;
    setting(server, "ai-engineer-whitelist", json!("")).await
}

/// What the autopilot builds near, what it moves or adopts, whose a bitten building is, and another force's tower: asked of engineer
/// `id` about bob's things and about what its own owner has put down, which is the owner's and not the engineer's. `theirs` is the
/// other engineer.
async fn ground(server: &Server, bob: i64, id: i64, theirs: i64) -> R<()> {
    let v = modj(
        server,
        &tpl(
            r#"local rec = storage.engineers[@id@] local e, s = rec.entity, game.surfaces[1] local f = e.force
local out = {}
local chest = s.find_entity('wooden-chest', {@cx@, @cy@})
local own = mod('autopilot_layout').owner_clear
out.near_bob = own(s, f, chest.position)
local owners = s.create_entity{name = 'stone-furnace', position = {40, 40}, force = f}
owners.last_user = game.get_player(rec.owner)
out.near_owner = own(s, f, owners.position)
out.clear = own(s, f, {x = 40, y = -40})
-- (The engineer built these two, bob has since put their hand to the first: that one stays where it is.)
local touched = s.find_entities_filtered{name = 'stone-furnace', position = {@rx@ + 2, @ry@}, radius = 0.5}[1]
local plain = s.create_entity{name = 'stone-furnace', position = {40, -20}, force = f}
local was = rec.built
rec.built = {[touched.unit_number] = touched, [plain.unit_number] = plain, [owners.unit_number] = owners}
local function taken(r, part) local a = mod('ground').at(r, {name = part[1], position = part[2], direction = part[3]}, 'works') return a.by and a.by.entity end
local hit = taken(rec, {'wooden-chest', touched.position, 0})
out.touched = hit ~= nil and hit == touched
out.plain = taken(rec, {'wooden-chest', plain.position, 0}) == nil
out.owners = taken(rec, {'wooden-chest', owners.position, 0}) == owners
-- (A save from before buildings were tracked, one engineer in it.)
local other = storage.engineers[@theirs@]
storage.engineers[@theirs@] = nil
rec.built, rec.adopted = {}, nil
e.teleport({10, 30})
mod('autopilot_survey').adopt(rec)
out.adopted_bob, out.adopted_plain = false, rec.built[plain.unit_number] ~= nil
for unit, x in pairs(rec.built) do if x.valid and x.last_user then out.adopted_bob = true end end
storage.engineers[@theirs@] = other
rec.built = was
local sally = storage.sally
storage.sally = nil
mod('sally').on_bite(touched)
for _, x in pairs(storage.sally or {}) do out.bitten = x.user end
storage.sally = sally
plain.destroy()
owners.destroy()
-- (A force at peace and friends with it, and the neutral one: no player's hand on either tower, only the force says no.)
local friend = game.forces.other or game.create_force('other')
local function at_peace(on) for _, p in ipairs({{f, friend}, {friend, f}}) do p[1].set_friend(p[2], on) p[1].set_cease_fire(p[2], on) end end
at_peace(true)
local spot = 40.5
for name, force in pairs({friend = friend, neutral = game.forces.neutral}) do
  local tower = s.create_entity{name = 'agricultural-tower', position = {spot, 10.5}, force = force}
  local ok, why = pcall(mod('goals').add_farm_at, rec, 'iron-plate', tower.position)
  out[name] = ok and 'made' or (type(why) == 'table' and why.message or tostring(why))
  tower.destroy()
  spot = spot + 10
end
at_peace(false)
rcon.print(helpers.table_to_json(out))"#,
            &[
                ("id", &id),
                ("theirs", &theirs),
                ("cx", &CHEST.0),
                ("cy", &CHEST.1),
                ("rx", &RING.0),
                ("ry", &RING.1),
            ],
        ),
    )
    .await?;
    check!(
        "players/whose-space",
        v["near_bob"] == false && v["near_owner"] == false && v["clear"] == true,
        "the autopilot builds beside what a player put down: {v}"
    );
    check!(
        "players/whose-moved",
        v["touched"] == true && v["owners"] == true && v["plain"] == true,
        "what a player has touched stays where a part should go: {v}"
    );
    check!(
        "players/whose-adopted",
        v["adopted_bob"] == false && v["adopted_plain"] == true,
        "an old save's engineer adopts a player's buildings: {v}"
    );
    check!(
        "players/whose-bitten",
        v["bitten"] == bob,
        "a bite on bob's building is bob's: {v}"
    );
    for force in ["friend", "neutral"] {
        check!(
            "players/whose-force",
            said(&v, force).contains("isn't one you may use"),
            "engineer {id}, a farm on a {force} force's tower: {v}"
        );
    }
    Ok(())
}

async fn call(feed: &Feed, name: &str, args: Value) -> R<String> {
    let r = feed.game.tool(name, args).await?;
    check!(C, r.ok, "{name}: {}", r.error);
    Ok(r.result.to_string())
}

/// What the model is told: bob's ghosts are only counted, a tag of bob's has no words, their chest is "bob's"; and what it does on
/// an order: build_ghosts leaves their ghosts, pick_up leaves their chest.
async fn words(
    server: &Server,
    bob: i64,
    feed: &mut Feed,
    other: &mut Feed,
    id: i64,
    theirs: i64,
) -> R<()> {
    modl(
        server,
        &tpl(
            "local s = game.surfaces[1] for _, id in ipairs({@id@, @theirs@}) do local e = storage.engineers[id].entity e.teleport({@x@ + id % 2, @y@ - 6}) end \
             local t = game.forces.player.add_chart_tag(s, {position = {@x@, @y@ - 4}, text = 'bob says dig', icon = {type = 'item', name = 'pipe'}, last_user = game.get_player(@bob@)}) \
             storage.whose_tag = t storage.engineers[@id@].entity.insert{name = 'pipe', count = 2} rcon.print(t and 1 or 0)",
            &[
                ("id", &id),
                ("theirs", &theirs),
                ("x", &GHOSTS.0),
                ("y", &GHOSTS.1),
                ("bob", &bob),
            ],
        ),
    )
    .await?;
    let seen = call(feed, "observe", json!({})).await?;
    check!(
        "players/whose-observe",
        seen.contains("\"not_yours\":2") && !seen.contains("bob says dig"),
        "ann's engineer sees bob's ghosts as not its own, their tag without words: {seen}"
    );
    let marks = call(feed, "marks", json!({})).await?;
    check!(
        "players/whose-tag",
        !marks.contains("bob says dig"),
        "bob's tag keeps its words: {marks}"
    );
    let own = call(other, "observe", json!({})).await?;
    let own_marks = call(other, "marks", json!({})).await?;
    check!(
        "players/whose-observe-own",
        !own.contains("not_yours") && own_marks.contains("bob says dig"),
        "bob's engineer reads them: {own} {own_marks}"
    );
    let want = "bob's";
    let mut told = String::new();
    server
        .until(
            "ann's engineer to be told the chest is bob's",
            60.0,
            async || {
                told = call(feed, "find", json!({"name": "copper-plate"})).await?;
                Ok(told.contains(want).then_some(()))
            },
        )
        .await
        .map_err(|e| format!("[players/whose-stored] {e}; last told: {told}"))?;
    let made = call(feed, "find", json!({"name": "iron-gear-wheel"})).await?;
    check!(
        "players/whose-made",
        made.contains(want),
        "whose machine makes gears: {made}"
    );
    // The build order: nothing of bob's is built.
    let (done, failed) = (feed.count("job_done"), feed.count("job_failed"));
    let r = feed
        .game
        .tool(
            "build_ghosts",
            json!({"x": GHOSTS.0, "y": GHOSTS.1, "radius": 6}),
        )
        .await?;
    let mut answer = format!("{} {}", r.result, r.error);
    if r.ok && r.result["started"].is_string() {
        feed.until(server, "build_ghosts to end", 60.0, |f| {
            f.count("job_done") > done || f.count("job_failed") > failed
        })
        .await?;
        for kind in ["job_done", "job_failed"] {
            answer += &feed
                .of(kind)
                .last()
                .map(|e| e.to_string())
                .unwrap_or_default();
        }
    }
    let left = server
        .lua("rcon.print(#game.surfaces[1].find_entities_filtered{type = 'entity-ghost'})")
        .await?;
    check!(
        "players/whose-build-ghosts",
        left.trim() == "2" && answer.contains("can't use"),
        "bob's ghosts stay ({}): {answer}",
        left.trim()
    );
    // An order to mine their empty chest, no force: refused.
    modl(
        server,
        &tpl(
            "storage.engineers[@id@].entity.teleport({@x@ - 3, @y@}) game.surfaces[1].find_entity('wooden-chest', {@x@, @y@}).clear_items_inside() rcon.print(1)",
            &[("id", &id), ("x", &CHEST.0), ("y", &CHEST.1)],
        ),
    )
    .await?;
    let r = feed
        .game
        .tool("pick_up", json!({"x": CHEST.0, "y": CHEST.1}))
        .await?;
    check!(
        "players/whose-mine",
        !r.ok && r.error.contains("you did not place yourself"),
        "bob's chest: {} {}",
        r.result,
        r.error
    );
    modl(
        server,
        &tpl(
            "if storage.whose_tag and storage.whose_tag.valid then storage.whose_tag.destroy() end storage.whose_tag = nil \
             game.surfaces[1].find_entity('wooden-chest', {@x@, @y@}).insert{name = 'copper-plate', count = 7} \
             storage.engineers[@id@].entity.remove_item{name = 'pipe', count = 2} rcon.print(1)",
            &[("id", &id), ("x", &CHEST.0), ("y", &CHEST.1)],
        ),
    )
    .await?;
    Ok(())
}

/// Shut in by the ring with one furnace the engineer built and bob has since handled: it takes that one down, and it goes back up
/// still bob's.
async fn own_part_put_back(server: &Server, bob: i64, feed: &mut Feed, id: i64) -> R<()> {
    modl(
        server,
        &tpl(
            "local rec = storage.engineers[@id@] rec.entity.teleport({@x@, @y@}) rec.escape = nil \
             local m = game.surfaces[1].find_entities_filtered{name = 'stone-furnace', position = {@x@ + 2, @y@}, radius = 0.5}[1] \
             storage.whose_built = rec.built rec.built = {[m.unit_number] = m} rcon.print(1)",
            &[("id", &id), ("x", &RING.0), ("y", &RING.1)],
        ),
    )
    .await?;
    let (done, failed) = (feed.count("job_done"), feed.count("job_failed"));
    let r = feed
        .game
        .tool("walk_to", json!({"x": RING.0 + 12.0, "y": RING.1}))
        .await?;
    check!("players/whose-put-back", r.ok, "{}", r.error);
    feed.until(server, "the walk out of the ring", 120.0, |f| {
        f.count("job_done") > done || f.count("job_failed") > failed
    })
    .await?;
    let after = modl(
        server,
        &tpl(
            "local rec = storage.engineers[@id@] rec.built = storage.whose_built storage.whose_built = nil \
             local m = game.surfaces[1].find_entities_filtered{name = 'stone-furnace', position = {@x@ + 2, @y@}, radius = 0.5}[1] \
             rcon.print(m and m.last_user and m.last_user.index or 0)",
            &[("id", &id), ("x", &RING.0), ("y", &RING.1)],
        ),
    )
    .await?;
    check!(
        "players/whose-put-back",
        feed.count("job_done") > done && after.trim() == bob.to_string(),
        "out, and bob's furnace back as theirs: {} {:?}",
        after.trim(),
        feed.of("job_failed").last()
    );
    Ok(())
}

/// Before drills go up for an order, ann's engineer asks for bob's plates by name; a no covers all of bob's, a yes ends the no.
async fn asked(server: &Server, id: i64) -> R<()> {
    let out = modj(
        server,
        &tpl(
            r#"local rec, s = storage.engineers[@id@], game.surfaces[1]
local chest = s.find_entity('wooden-chest', {@cx@, @cy@})
chest.insert{name = 'iron-plate', count = 700}
rec.entity.teleport({10, 30})
local base, memory = mod('base_supply'), mod('memory')
local how, text = base.before_drills(rec, 'iron-plate', 600, nil, nil, '12 pumpjack')
local p = memory.set_place(rec, 'plates', chest.position, s.name, 'ann', nil, true)
local out = {how = how, text = text, no = base.before_drills(rec, 'iron-plate', 600) or 'drills',
  all = memory.told_no(rec, s.find_entity('assembling-machine-1', {@ax@, @ay@}))}
local yes = memory.set_place(rec, 'given', chest.position, s.name, 'ann')
out.yes = memory.told_no(rec, chest)
memory.forget(rec, yes.id)
chest.remove_item{name = 'iron-plate', count = 700}
rcon.print(helpers.table_to_json(out))"#,
            &[
                ("id", &id),
                ("cx", &CHEST.0),
                ("cy", &CHEST.1),
                ("ax", &ASSEMBLER.0),
                ("ay", &ASSEMBLER.1),
            ],
        ),
    )
    .await?;
    let text = said(&out, "text");
    check!(
        "players/whose-asked",
        out["how"] == "ask"
            && text.contains("bob's chest")
            && text.contains("700 iron-plate")
            && text.contains("12 pumpjack"),
        "ann's engineer asks for bob's plates by name: {out}"
    );
    check!(
        "players/whose-asked",
        out["no"] == "drills" && out["all"] == true && out["yes"] == false,
        "a no covers what bob built, a yes ends it: {out}"
    );
    Ok(())
}

pub(super) async fn whose(
    server: &Server,
    bob: &mut Client,
    feed: &mut Feed,
    other: &mut Feed,
    id: i64,
    theirs: i64,
) -> R<()> {
    toggle_window(server, bob, false).await?;
    build(server, bob).await?;
    feed.poll().await?;
    other.poll().await?;
    for on in [false, true] {
        println!("players: whose, the force's production {}", on);
        setting(server, "ai-engineer-use-force-production", json!(on)).await?;
        rules(server, id, theirs).await?;
        if !on {
            asked(server, id).await?;
        }
        allowed(server, id).await?;
        ground(server, bob.index, id, theirs).await?;
        ground(server, bob.index, theirs, id).await?;
        words(server, bob.index, feed, other, id, theirs).await?;
        own_part_put_back(server, bob.index, feed, id).await?;
    }
    setting(server, "ai-engineer-use-force-production", json!(false)).await?;
    server.lua(&flat(64, true)).await?;
    place(server, bob, -6.0, 20.0).await?;
    toggle_window(server, bob, true).await
}

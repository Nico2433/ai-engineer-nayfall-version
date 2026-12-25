//! Part two, loaded: down to the spawn and the landing pad, and a platform lost.
use super::*;
use crate::suites::util::modl;

pub(super) async fn part_two(server: &Server) -> R<()> {
    server.lua("rcon.print(1)").await?;
    let loaded = state(server).await?;
    check!(
        T,
        loaded["hub"] == json!(true)
            && loaded["stage"] == json!("aboard")
            && loaded["armor"] == json!("power-armor"),
        "after the save and load it is still in the hub: {loaded}"
    );
    let homes = m(server, &format!("local r = {REC} rcon.print(helpers.table_to_json({{kept = r.auto_by_surface and r.auto_by_surface.nauvis and r.auto_by_surface.nauvis.home}}))")).await?;
    check_eq!(
        T,
        homes["kept"]["y"].clone(),
        json!(22),
        "and nauvis' home came through the save"
    );

    // What the app asks of a game with the engineer aboard (a platform's surface has no planet, no resources): the world notes and the tips answer.
    let world = server.game("travel").world(json!({})).await?;
    check!(
        T,
        world["brief"].is_string() && world["world_rev"].is_number(),
        "the world op answers aboard: {world}"
    );
    let poll_surface = m(server, "rcon.print(helpers.table_to_json({s = mod('util').first_engineer(0) and storage.engineers[mod('util').first_engineer(0)].entity.surface.name}))").await?;
    check!(
        T,
        poll_surface["s"]
            .as_str()
            .is_some_and(|s| s.starts_with("platform")),
        "the poll's surface is the platform's, so the app asks for the world again: {poll_surface}"
    );
    server.game("travel").tips(None).await?;

    // An enemy at the spawn: said before dropping, and the job stays up in the hub; only `force` goes (and never a deadly place).
    server
        // (A worm fires on nobody on a peaceful map, so the spot would be safe there: at war for this.)
        .lua("local s=game.surfaces[1] s.peaceful_mode=false local p=s.find_non_colliding_position('medium-worm-turret',{14,14},20,1) local w=s.create_entity{name='medium-worm-turret',position=p,force='enemy'} w.disabled_by_script=true rcon.print(w.valid)")
        .await?;
    let n = count_ends(server).await?;
    tool_ok(server, "travel", json!({"to": "nauvis"})).await?;
    let ends = job_ends(server, "the danger answer", n).await?;
    let reason = ends["failed"]
        .as_array()
        .and_then(|f| f.last())
        .and_then(|f| f["reason"].as_str())
        .unwrap_or("")
        .to_string();
    println!("danger: {reason}");
    check!(
        T,
        reason.contains("Not going down"),
        "it says where it would land is dangerous and doesn't go: {reason}"
    );
    let still = state(server).await?;
    check!(
        T,
        still["hub"] == json!(true)
            && still["surface"]
                .as_str()
                .is_some_and(|s| s.starts_with("platform")),
        "still in the hub: {still}"
    );
    // (A deadly place is never gone to, force or not.)
    check!(
        T,
        reason.contains("deadly"),
        "the worm by the spawn is deadly: {reason}"
    );
    let again = refused(
        server,
        json!({"to": "nauvis", "force": true}),
        "the forced answer",
    )
    .await?;
    check!(
        T,
        again.contains("deadly"),
        "deadly stays refused with force: {again}"
    );

    // A worm farther off, out of its reach but close enough to be risky: refused too, until `force`.
    let level = m(server, "for _,w in pairs(game.surfaces[1].find_entities_filtered{type='turret',force='enemy'}) do w.destroy() end \
        local s = game.surfaces[1] local at = game.forces.player.get_spawn_position(s) \
        local w = s.create_entity{name='medium-worm-turret', position={at.x + 200, at.y}, force='enemy'} \
        local d = 1.25 * mod('enemies').reach(w, 8) w.destroy() \
        w = s.create_entity{name='medium-worm-turret', position={at.x + d, at.y}, force='enemy'} w.disabled_by_script = true \
        local a = mod('danger').assess(s, at, game.forces.player) rcon.print(helpers.table_to_json({level = a.level, d = d, why = a.reasons}))").await?;
    check_eq!(
        T,
        level["level"].clone(),
        json!("risky"),
        "the farther worm makes the spawn risky: {level}"
    );
    let why = refused(server, json!({"to": "nauvis"}), "the risky answer").await?;
    check!(
        T,
        why.contains("Not going down") && why.contains("risky") && why.contains("force true"),
        "a risky place is refused and says how to insist: {why}"
    );
    check_eq!(
        T,
        state(server).await?["hub"].clone(),
        json!(true),
        "and it is still in the hub"
    );

    // Busy hatches: every free hatch of the hub holds a pod; it waits in the hub for one, and goes when one frees.
    let busy = server
        .lua("local hub for _,p in pairs(game.forces.player.platforms) do hub=p.hub end storage.busy={} while true do local q=hub.create_cargo_pod() if not q then break end storage.busy[#storage.busy+1]=q end rcon.print(#storage.busy)")
        .await?;
    check!(
        T,
        busy.trim().parse::<i32>().unwrap_or(0) > 0,
        "hatches taken: {busy}"
    );
    // With `force` it goes to the risky spawn.
    let n = count_ends(server).await?;
    tool_ok(server, "travel", json!({"to": "nauvis", "force": true})).await?;
    server
        .until("it waits for a hatch", 60.0, async || {
            let v = m(server, &format!("rcon.print(helpers.table_to_json({{w = {REC}.job and {REC}.job.hatch ~= nil}}))")).await?;
            Ok((v["w"] == json!(true)).then_some(()))
        })
        .await?;
    check_eq!(
        T,
        count_ends(server).await?,
        n,
        "it neither failed nor left while the hatches were busy"
    );
    check_eq!(
        T,
        state(server).await?["hub"].clone(),
        json!(true),
        "and it is still in the hub"
    );
    server
        .lua("for _,q in ipairs(storage.busy) do if q.valid then q.destroy() end end rcon.print(1)")
        .await?;
    let ends = job_ends(server, "the trip down to the spawn", n).await?;
    check_eq!(
        T,
        ends["failed"].as_array().map(Vec::len),
        Some(0),
        "the trip down didn't fail: {ends}"
    );
    let down = ends["done"]
        .as_array()
        .and_then(|d| d.last())
        .cloned()
        .unwrap_or_default();
    println!("trip down: {down}");
    server.lua("for _,w in pairs(game.surfaces[1].find_entities_filtered{type='turret',force='enemy'}) do w.destroy() end game.surfaces[1].peaceful_mode=true rcon.print(1)").await?;
    check!(
        T,
        down["result"]["arrived_on"] == json!("nauvis")
            && down["result"]["at"] == json!("the spawn"),
        "down at the spawn (no cargo landing pad): {down}"
    );
    check!(
        T,
        down["result"]["ship_cargo"]
            .as_str()
            .is_some_and(|t| t.contains("nothing down")),
        "the ship's cargo is left out and it says so: {down}"
    );
    let landed = state(server).await?;
    let spawn = server.lua("local p=game.forces.player.get_spawn_position(game.surfaces[1]) rcon.print(p.x..' '..p.y)").await?;
    let sp: Vec<f64> = spawn
        .split_whitespace()
        .filter_map(|v| v.parse().ok())
        .collect();
    let far = ((landed["x"].as_f64().unwrap_or(0.0) - sp[0]).powi(2)
        + (landed["y"].as_f64().unwrap_or(0.0) - sp[1]).powi(2))
    .sqrt();
    check!(
        T,
        landed["surface"] == json!("nauvis")
            && landed["hub"] == json!(false)
            && landed["stage"].is_null()
            && far < 40.0,
        "on nauvis near its spawn ({far} tiles): {landed}"
    );
    check!(
        T,
        landed["main_empty"] == json!(true)
            && landed["ammo_empty"] == json!(true)
            && landed["armor"] == json!("power-armor")
            && landed["grid"] == json!(1)
            && landed["guns"] == json!(1),
        "it arrives with its armor, grid and gun only: the starting kit is not given again and the pack stays empty: {landed}"
    );
    // (The kit again, off since the first part.)
    modl(
        server,
        "storage.engineers[0].defense.kit_on=nil rcon.print(1)",
    )
    .await?;
    let home = m(server, &format!("local r = {REC} rcon.print(helpers.table_to_json({{home = r.auto and r.auto.home, platform = r.auto_by_surface and r.auto_by_surface['platform-1'] ~= nil}}))")).await?;
    check!(
        T,
        home["home"]["x"] == json!(11),
        "nauvis' own home is back: {home}"
    );

    // The rocket it was to ride can't fly any more when the engineer gets there: the trip ends, saying which silo and why.
    silo_ready(server).await?;
    let silo = |off: bool| {
        format!(
            "game.surfaces[1].find_entities_filtered{{type='rocket-silo'}}[1].disabled_by_script={off} rcon.print(1)"
        )
    };
    let n = count_ends(server).await?;
    tool_ok(server, "travel", json!({"to": "Probe Ship"})).await?;
    server.lua(&silo(true)).await?;
    let ends = job_ends(server, "the trip with the rocket lost", n).await?;
    check!(
        T,
        ends["failed"]
            .as_array()
            .and_then(|f| f.last())
            .and_then(|f| f["reason"].as_str())
            .is_some_and(|r| r.contains("has a rocket ready any more")),
        "it ends saying no rocket is ready: {ends}"
    );
    server.lua(&silo(false)).await?;

    // Up again and down to a cargo landing pad.
    silo_ready(server).await?;
    let n = count_ends(server).await?;
    tool_ok(server, "travel", json!({"to": "Probe Ship"})).await?;
    let ends = job_ends(server, "the second trip up", n).await?;
    check_eq!(
        T,
        ends["failed"].as_array().map(Vec::len),
        Some(0),
        "the second trip up: {ends}"
    );
    // (The kit is off for this landing: it sets off for the gear it left as soon as the engineer is down, and has walked on by the time
    // the spot is read.)
    modl(
        server,
        "storage.engineers[0].defense.kit_on=false rcon.print(1)",
    )
    .await?;
    server.lua("game.surfaces[1].create_entity{name='cargo-landing-pad',position={-30,30},force='player'} rcon.print(1)").await?;
    let n = count_ends(server).await?;
    tool_ok(server, "travel", json!({"to": "nauvis"})).await?;
    let ends = job_ends(server, "the trip down to the pad", n).await?;
    let down = ends["done"]
        .as_array()
        .and_then(|d| d.last())
        .cloned()
        .unwrap_or_default();
    check!(
        T,
        down["result"]["at"] == json!("the cargo landing pad"),
        "down at the cargo landing pad: {ends}"
    );
    let pad = state(server).await?;
    let near = ((pad["x"].as_f64().unwrap_or(0.0) + 30.0).powi(2)
        + (pad["y"].as_f64().unwrap_or(0.0) - 30.0).powi(2))
    .sqrt();
    check!(
        T,
        pad["surface"] == json!("nauvis") && near < 14.0,
        "beside the pad ({near} tiles): {pad}"
    );
    modl(
        server,
        "storage.engineers[0].defense.kit_on=nil rcon.print(1)",
    )
    .await?;

    // ---- One rule for everything it remembers and every trip: whoever may talk to it (Gil, allowed by the setting) may send it, name its ship and
    // give it chests, vehicles, places and orders, forget the owner's; the owner is told each time and every entry says who. Revoked, his messages
    // no longer reach it and what he set stays; a third player's ping is never used; nobody answerable (lapsed) sets nothing.
    server
        .raw(
            "travel",
            "test_player",
            json!({"index": 301, "name": "Gil", "x": 3, "y": 3}),
        )
        .await?;
    server
        .raw(
            "travel",
            "test_player",
            json!({"index": 302, "name": "Hal", "x": 4, "y": 4}),
        )
        .await?;
    m(
        server,
        "settings.global['ai-engineer-access'] = {value = 'everyone'} rcon.print('{}')",
    )
    .await?;
    let says = |who: i64| {
        format!(
            "local r = {REC} r.speaker = {{index = {who}, tick = game.tick}} rcon.print('{{}}')"
        )
    };
    // Pings: Gil's at a chest, Hal's at another, the owner's at a third.
    server
        .lua("local s=game.surfaces[1] for i,p in ipairs({{10.5,10.5},{14.5,10.5},{18.5,10.5}}) do local c=s.create_entity{name='steel-chest',position=p,force='player'} end rcon.print(1)")
        .await?;
    m(
        server,
        &format!("storage.pings = storage.pings or {{}} local r = {REC} storage.pings[r.id] = {{{{x = 10.5, y = 10.5, surface = 'nauvis', tick = game.tick, by = 'Gil', index = 301, force = 'player'}}, {{x = 14.5, y = 10.5, surface = 'nauvis', tick = game.tick, by = 'Hal', index = 302, force = 'player'}}, {{x = 18.5, y = 10.5, surface = 'nauvis', tick = game.tick, by = 'owner', index = 0, force = 'player'}}}} rcon.print('{{}}')"),
    )
    .await?;
    m(server, &says(301)).await?;
    let used = m(server, &format!("local p = mod('marks').recalled({REC}) local xs = {{}} for _, q in ipairs(p) do xs[#xs + 1] = q.x end rcon.print(helpers.table_to_json({{xs = xs}}))")).await?;
    check_eq!(
        T,
        used["xs"].clone(),
        json!([10.5]),
        "asked by Gil: his own earlier ping only, never Hal's or the owner's"
    );
    let chest = tool(
        server,
        "memory",
        json!({"action": "chest", "x": 10.5, "y": 10.5, "role": "storage"}),
    )
    .await?;
    check!(T, chest.0, "Gil saved the chest he pinged: {}", chest.2);
    let car = server.lua("local c=game.surfaces[1].create_entity{name='car',position={22,10},force='player'} rcon.print(c.valid)").await?;
    let _ = car;
    let v = tool(
        server,
        "memory",
        json!({"action": "vehicle", "x": 22, "y": 10, "name": "Gil's car"}),
    )
    .await?;
    check!(T, v.0, "Gil named a vehicle: {}", v.2);
    let o = tool(
        server,
        "memory",
        json!({"action": "order", "text": "never use poison"}),
    )
    .await?;
    check!(T, o.0, "Gil gave an order: {}", o.2);
    let place = tool(
        server,
        "memory",
        json!({"action": "place", "name": "gils spot", "x": 5, "y": 5}),
    )
    .await?;
    check!(T, place.0, "and a place: {}", place.2);
    let ship_by = tool(
        server,
        "memory",
        json!({"action": "ship", "name": "Probe Ship"}),
    )
    .await?;
    check!(T, ship_by.0, "and the ship: {}", ship_by.2);
    let list = tool(server, "memory", json!({"action": "list"})).await?;
    let l = list.1;
    check!(
        T,
        l["chests"][1]["by"] == json!("Gil")
            && l["vehicles"][0]["by"] == json!("Gil")
            && l["orders"][0]["by"] == json!("Gil")
            && l["places"][0]["by"] == json!("Gil")
            && l["ship_by"] == json!("Gil"),
        "the list says who set each: {l}"
    );
    let text = m(
        server,
        &format!("rcon.print(helpers.table_to_json({{t = mod('memory').text({REC})}}))"),
    )
    .await?;
    check!(
        T,
        text["t"]
            .as_str()
            .is_some_and(|t| t.contains("by Gil: never use poison")
                && t.contains("the owner's win if two contradict")),
        "an order by a guest shows his name in the index, and that the owner's wins: {text}"
    );
    let log = m(server, &format!("local o = {{}} for _, l in ipairs(storage.chat_log[{REC}.id] or {{}}) do if (l.text or ''):find('^Gil ') then o[#o + 1] = l.text end end rcon.print(helpers.table_to_json({{lines = o}}))")).await?;
    let lines = log["lines"].as_array().cloned().unwrap_or_default();
    check!(
        T,
        lines.len() >= 5
            && lines
                .iter()
                .any(|l| l.as_str().is_some_and(|t| t.contains("standing order"))),
        "the owner is told each time, in the game: {lines:?}"
    );
    // The guest's order is never mistaken for the owner's: "by Gil:" straight away; brackets are cleaned out of it; guests have about three orders;
    // cheats stay shut while it stands; taking the permission away hides it (and `list` marks it), giving it back brings it back, and what he set
    // otherwise stays.
    let cheat = tool(
        server,
        "cheat_items",
        json!({"item": "iron-plate", "count": 1}),
    )
    .await?;
    check!(
        T,
        !cheat.0
            && cheat
                .2
                .contains("Cheats are shut while a guest's standing order stands"),
        "cheats are refused while a guest's order stands: {}",
        cheat.2
    );
    let cleaned = tool(
        server,
        "memory",
        json!({"action": "order", "text": "[gps=1,2] [color=red]attack[/color] nests"}),
    )
    .await?;
    check!(
        T,
        cleaned.0 && !cleaned.1["remembered"].as_str().unwrap_or("").contains('['),
        "brackets are cleaned out of a guest's order: {}",
        cleaned.1
    );
    let two = tool(
        server,
        "memory",
        json!({"action": "order", "text": "second guest order"}),
    )
    .await?;
    let three = tool(
        server,
        "memory",
        json!({"action": "order", "text": "third guest order"}),
    )
    .await?;
    check!(
        T,
        two.0 && !three.0 && three.2.contains("orders from guests"),
        "a guest has about three orders, the fourth is refused: {} {}",
        two.2,
        three.2
    );
    m(server, "settings.global['ai-engineer-blacklist'] = {value = 'Gil'} mod('memory').refresh_all() rcon.print('{}')").await?;
    let hidden = m(server, &format!("local r = {REC} local l = mod('memory').list(r) local marked = false for _, o in ipairs(l.orders) do if o.by == 'Gil' and o.not_followed then marked = true end end rcon.print(helpers.table_to_json({{t = r.memory.text, marked = marked, chests = #l.chests, vehicles = #l.vehicles}}))")).await?;
    check!(
        T,
        hidden["t"].as_str().is_some_and(|t| !t.contains("by Gil:"))
            && hidden["marked"] == json!(true)
            && hidden["chests"].as_i64() >= Some(2)
            && hidden["vehicles"] == json!(1),
        "blacklisted: his orders are out of the text and marked in list; his chest and vehicle stay: {hidden}"
    );
    let cheat2 = tool(
        server,
        "cheat_items",
        json!({"item": "iron-plate", "count": 1}),
    )
    .await?;
    check!(
        T,
        !cheat2.2.contains("Cheats are shut while a guest"),
        "and his order no longer shuts the cheats: {}",
        cheat2.2
    );
    m(server, "settings.global['ai-engineer-blacklist'] = {value = ''} mod('memory').refresh_all() rcon.print('{}')").await?;
    let back = m(
        server,
        &format!("rcon.print(helpers.table_to_json({{t = {REC}.memory.text}}))"),
    )
    .await?;
    check!(
        T,
        back["t"]
            .as_str()
            .is_some_and(|t| t.contains("by Gil: never use poison")),
        "allowed again: the order is back: {back}"
    );
    // The owner's order forgotten by the guest; the owner's own words are not announced.
    m(server, &format!("local r = {REC} r.speaker = nil mod('memory').add(r, 'order', 'keep 50 repair packs') rcon.print('{{}}')")).await?;
    let id = m(server, &format!("local l = mod('memory').list({REC}) local id for _, o in ipairs(l.orders) do if o.text:find('repair') then id = o.id end end rcon.print(helpers.table_to_json({{id = id}}))")).await?["id"].clone();
    m(server, &says(301)).await?;
    let gone = tool(server, "memory", json!({"action": "forget", "id": id})).await?;
    check!(T, gone.0, "Gil forgot the owner's order: {}", gone.2);
    // Not announced: a note of its own, and the owner's own memory calls.
    m(
        server,
        &format!("local r = {REC} r.speaker = nil rcon.print('{{}}')"),
    )
    .await?;
    let before = m(
        server,
        &format!(
            "rcon.print(helpers.table_to_json({{n = #(storage.chat_log[{REC}.id] or {{}})}}))"
        ),
    )
    .await?["n"]
        .as_i64()
        .unwrap_or(0);
    tool(
        server,
        "memory",
        json!({"action": "place", "name": "owners spot", "x": 6, "y": 6}),
    )
    .await?;
    let after = m(
        server,
        &format!(
            "rcon.print(helpers.table_to_json({{n = #(storage.chat_log[{REC}.id] or {{}})}}))"
        ),
    )
    .await?["n"]
        .as_i64()
        .unwrap_or(0);
    check_eq!(
        T,
        after,
        before,
        "the owner's own calls say nothing to the owner"
    );
    // Gil travels: the ship is above Nauvis; the owner is told.
    silo_ready(server).await?;
    m(server, &says(301)).await?;
    let n = count_ends(server).await?;
    let trip = tool(server, "travel", json!({"to": "Probe Ship"})).await?;
    check!(T, trip.0, "an allowed guest sends it: {}", trip.2);
    let told_trip = m(server, &format!("local o = {{}} for _, l in ipairs(storage.chat_log[{REC}.id] or {{}}) do if (l.text or ''):find('sent me to') then o[#o + 1] = l.text end end rcon.print(helpers.table_to_json({{lines = o}}))")).await?;
    check!(
        T,
        told_trip["lines"]
            .as_array()
            .is_some_and(|l| l.iter().any(|x| x
                .as_str()
                .is_some_and(|t| t.starts_with("Gil sent me to Probe Ship")))),
        "and the owner is told: {told_trip}"
    );
    let e = job_ends(server, "Gil's trip up", n).await?;
    check!(
        T,
        e["failed"].as_array().is_some_and(Vec::is_empty),
        "it went: {e}"
    );
    // Revoked: his messages don't reach it (the game drops them: bridge_chat), and if his word is still what it answers, nothing is set or sent.
    m(
        server,
        "settings.global['ai-engineer-access'] = {value = 'owner'} rcon.print('{}')",
    )
    .await?;
    let refused_travel = tool(server, "travel", json!({"to": "nauvis"})).await?;
    check!(
        T,
        !refused_travel.0 && refused_travel.2.contains("Nobody I can answer"),
        "a guest who may not talk to it any more can't send it: {}",
        refused_travel.2
    );
    let refused_set = tool(
        server,
        "memory",
        json!({"action": "order", "text": "build a wall"}),
    )
    .await?;
    check!(
        T,
        !refused_set.0 && refused_set.2.contains("Nobody I can answer"),
        "nor give an order: {}",
        refused_set.2
    );
    let kept = tool(server, "memory", json!({"action": "list"})).await?.1;
    check!(
        T,
        kept["chests"][1]["by"] == json!("Gil")
            && kept["orders"]
                .as_array()
                .is_some_and(|o| o.iter().any(|x| x["by"] == json!("Gil"))),
        "what he set stays: {kept}"
    );
    // The owner brings it down again.
    m(
        server,
        &format!("local r = {REC} r.speaker = nil rcon.print('{{}}')"),
    )
    .await?;
    let n = count_ends(server).await?;
    tool(server, "travel", json!({"to": "nauvis"})).await?;
    let e = job_ends(server, "the trip down", n).await?;
    check!(
        T,
        e["failed"].as_array().is_some_and(Vec::is_empty),
        "the owner's trip down: {e}"
    );

    // The ship deleted with it aboard: a death, said as it is, and it comes back where it left.
    silo_ready(server).await?;
    let n = count_ends(server).await?;
    tool_ok(server, "travel", json!({"to": "Probe Ship"})).await?;
    job_ends(server, "the third trip up", n).await?;
    check_eq!(
        T,
        state(server).await?["hub"].clone(),
        json!(true),
        "aboard again"
    );
    server
        .lua("for _,p in pairs(game.forces.player.platforms) do p.destroy(0) end rcon.print(1)")
        .await?;
    server
        .until("the loss to be told", 120.0, async || {
            Ok((!events(server, "engineer_died").await?.is_empty()).then_some(()))
        })
        .await?;
    let died = events(server, "engineer_died").await?;
    let last = died.last().cloned().unwrap_or_default();
    check!(
        T,
        last["cause"]
            .as_str()
            .is_some_and(|c| c.contains("Probe Ship") && c.contains("aboard"))
            && last["note"]
                .as_str()
                .is_some_and(|n| n.contains("lost with the platform")),
        "a truthful death: {last}"
    );
    let back = m(
        server,
        &format!("local r = {REC} local gone = not r.entity.valid mod('engineer').respawn({{force = game.forces.player, color = {{1, 1, 1}}, surface = game.surfaces[1]}}, r) rcon.print(helpers.table_to_json({{n = gone and 1 or 0, valid = r.entity.valid, surface = r.entity.surface.name, travel = r.travel ~= nil}}))"),
    )
    .await?;
    check!(
        T,
        back["n"] == json!(1)
            && back["surface"] == json!("nauvis")
            && back["travel"] == json!(false),
        "it comes back on nauvis, where it left from: {back}"
    );

    // Any other change of surface also takes the build-order state along (a script moved it; its home on the first surface stays there).
    server
        .lua("game.create_surface('aux') rcon.print(1)")
        .await?;
    m(server, &format!("{REC}.auto = {{home = {{x = 5, y = 6}}, fails = {{}}, skip = {{}}, skipped = {{}}}} mod('ship').sweep() rcon.print('{{}}')")).await?;
    server.lua("local e=game.surfaces[1].find_entities_filtered{type='character'}[1] e.teleport({0,0}, game.surfaces.aux) rcon.print(1)").await?;
    let moved = m(server, &format!("mod('ship').sweep() local r = {REC} rcon.print(helpers.table_to_json({{here = r.auto and r.auto.home, kept = r.auto_by_surface.nauvis.home, text = mod('memory').text(r)}}))")).await?;
    check!(
        T,
        moved["here"].is_null() && moved["kept"]["x"] == json!(5),
        "on another surface its home is its own (none yet) and nauvis' is kept: {moved}"
    );
    server.lua("local e=game.surfaces.aux.find_entities_filtered{type='character'}[1] e.teleport({0,0}, game.surfaces[1]) rcon.print(1)").await?;
    let back = m(server, &format!("mod('ship').sweep() local r = {REC} rcon.print(helpers.table_to_json({{here = r.auto and r.auto.home}}))")).await?;
    check!(
        T,
        back["here"]["x"] == json!(5),
        "and back on nauvis it is back: {back}"
    );

    // A task queued on Nauvis isn't run at the same coordinates on another surface, and the defense's remembered places are of the planet they were
    // seen on (fortify with no x, y builds "where it was last attacked").
    m(
        server,
        &format!("local r = {REC} r.defense = r.defense or {{}} r.defense.last = {{position = {{x = 40, y = 40}}, tick = game.tick, what = 'a test'}} mod('tasks').act(r.id, 'pause') mod('tasks').add(r.id, 'walk_to', {{x = 2, y = 2}}, 'walk', 'owner') rcon.print('{{}}')"),
    )
    .await?;
    server.lua("local e=game.surfaces[1].find_entities_filtered{type='character'}[1] e.teleport({0,0}, game.surfaces.aux) rcon.print(1)").await?;
    m(server, "mod('ship').sweep() mod('tasks').act(storage.engineers[mod('util').first_engineer(0)].id, 'resume') rcon.print('{}')").await?;
    tokio::time::sleep(std::time::Duration::from_secs(3)).await;
    let held = m(
        server,
        &format!("local r = {REC} local q = mod('tasks').list(r.id) rcon.print(helpers.table_to_json({{status = q.tasks[1] and q.tasks[1].status, last = r.defense and r.defense.last ~= nil}}))"),
    )
    .await?;
    check!(
        T,
        held["status"] == json!("queued") && held["last"] == json!(false),
        "on another surface the task waits and the old attack spot is not there: {held}"
    );
    server.lua("local e=game.surfaces.aux.find_entities_filtered{type='character'}[1] e.teleport({0,0}, game.surfaces[1]) rcon.print(1)").await?;
    m(server, "mod('ship').sweep() rcon.print('{}')").await?;
    server
        .until("the task to run on nauvis", 60.0, async || {
            let v = m(server, &format!("local r = {REC} local q = mod('tasks').list(r.id) rcon.print(helpers.table_to_json({{status = q.tasks[1] and q.tasks[1].status, last = r.defense and r.defense.last ~= nil}}))")).await?;
            Ok((v["status"] != json!("queued")).then_some(v))
        })
        .await?;
    let backd = m(server, &format!("local r = {REC} rcon.print(helpers.table_to_json({{last = r.defense and r.defense.last ~= nil}}))")).await?;
    check_eq!(
        T,
        backd["last"].clone(),
        json!(true),
        "back on nauvis, its attack spot is there again"
    );

    // An attack on this planet and the eighty damaged buildings it left say nothing of the next one: no wave is expected there by them, and
    // what is damaged there is marked for repair.
    let war = m(
        server,
        &format!(
            r#"local r, D, W = {REC}, mod('defense'), mod('defense_expect') local e, aux = r.entity, game.surfaces.aux
            local kept = r.defense r.defense = {{worst = {{attackers = 40, tick = game.tick, kinds = {{}}}}, shelled = {{x = 0, y = 0, tick = game.tick, units = 30, unit = 'small-biter'}}, repairs = {{[1] = e}}, repairs_n = 80}}
            local out = {{here = W.wave(r, {{x = 0, y = 0}}).n}} e.teleport({{0, 0}}, aux) mod('ship').sweep()
            local box = aux.create_entity{{name = 'iron-chest', position = {{6.5, 6.5}}, force = e.force}} box.health = 10 D.mark_damaged(box)
            out.there, out.marked = W.wave(r, {{x = 0, y = 0}}).n, r.defense.repairs ~= nil and r.defense.repairs[box.unit_number] == box
            box.destroy() e.teleport({{0, 0}}, game.surfaces[1]) mod('ship').sweep()
            out.back, out.count = W.wave(r, {{x = 0, y = 0}}).n, r.defense.repairs_n r.defense = kept rcon.print(helpers.table_to_json(out))"#
        ),
    )
    .await?;
    check!(
        T,
        war["here"].as_f64().is_some_and(|n| n >= 40.0)
            && war["there"] == json!(0)
            && war["marked"] == json!(true)
            && war["back"] == war["here"]
            && war["count"] == json!(80),
        "what it remembers of attacks stays with the planet: {war}"
    );
    Ok(())
}

/// The reason a trip that must be refused failed with.
async fn refused(server: &Server, args: Value, what: &str) -> R<String> {
    let n = count_ends(server).await?;
    tool_ok(server, "travel", args).await?;
    let ends = job_ends(server, what, n).await?;
    let reason = ends["failed"]
        .as_array()
        .and_then(|f| f.last())
        .and_then(|f| f["reason"].as_str())
        .ok_or_else(|| format!("{what}: it wasn't refused: {ends}"))?;
    Ok(reason.to_string())
}

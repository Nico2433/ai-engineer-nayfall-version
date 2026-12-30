//! The coal belt made longer over the coal, past what stands by the mine's drill: keep-busy's own chest goes, a goal's pole stays.
use super::{lua, order_over, until};
use crate::R;
use crate::server::Server;

/// A field of coal west of a belt end, the mine's drill and pole, and at (-1.5, 0.5) `WHAT`; then the planner's own list of what may go,
/// its drill spot, the steps clear_way makes of it, played: the plan and how the job ended.
async fn longer(server: &Server, case: &str, what: &str) -> R<(String, String)> {
    let scene = "clean_scene() e.teleport({4, 8}) \
        for x = -16, -4 do for y = -7, 7 do s.create_entity{name = 'coal', position = {x + 0.5, y + 0.5}, amount = 5000} end end \
        local function mine(name, p, dir) local x = s.create_entity{name = name, position = p, direction = dir, force = f} assert(x, name) rec.built[x.unit_number] = x return x end \
        mine('transport-belt', {0.5, 0.5}, 4) local drill = mine('electric-mining-drill', {-1.5, -1.5}, 8) local pole = mine('small-electric-pole', {1.5, -2.5}) \
        rec.auto = rec.auto or {} rec.auto.works = {works = true, surface = s.name, parts = {}} local P = mod('parts') WHAT \
        s.create_entity{name = 'electric-energy-interface', position = {4, -3}, force = f} \
        for n, c in pairs({['transport-belt'] = 50, ['electric-mining-drill'] = 5, ['small-electric-pole'] = 20}) do e.insert{name = n, count = c} end \
        t_belts = {{position = {x = 0.5, y = 0.5}, direction = 1}} t_plan = nil \
        t_removable = mod('autopilot_steam').drill_removable(rec, {poles = {pole, x.type == 'electric-pole' and x or nil}, mine_parts = {drill, x, pole}}) \
        t_at = x storage.events = {} rcon.print(1)";
    lua(server, &scene.replace("WHAT", what)).await?;
    let plan = until(
        server,
        "a drill's spot looked for",
        6000,
        "local looking for _ = 1, 30 do local p p, looking = mod('autopilot').belt_drill_spot(e, t_belts, 'coal', nil, 12, t_removable, rec) if p then t_plan = p end \
         if p or not looking then break end end rcon.print(t_plan and 'found' or (not looking and 'none' or ''))",
    )
    .await?;
    if plan == "none" {
        return Ok((plan, String::new()));
    }
    let steps = lua(
        server,
        "local places = {} for _, b in ipairs(t_plan.belts or {}) do places[#places + 1] = {'transport-belt', b} end \
         for _, p in ipairs(t_plan.line or {}) do places[#places + 1] = {t_plan.line_item or 'small-electric-pole', {position = p}} end \
         if t_plan.pole then places[#places + 1] = {'small-electric-pole', {position = t_plan.pole}} end \
         places[#places + 1] = {'electric-mining-drill', {position = t_plan.drill, direction = t_plan.dir}} \
         local steps = {} for _, pl in ipairs(places) do steps[#steps + 1] = {action = 'place', item = pl[1], x = pl[2].position.x, y = pl[2].position.y, direction = pl[2].direction, exact = true} end \
         steps = mod('autopilot_footprint').clear_way(rec, steps, places) local said = {} for _, st in ipairs(steps) do said[#said + 1] = st.action .. ' ' .. (st.item or '') .. ' ' .. st.x .. ',' .. st.y end \
         J.start(rec, 'steps', {steps = steps}) storage.events = {} rcon.print(table.concat(said, '; '))",
    )
    .await?;
    println!("  {case}, the steps: {steps}");
    let ended = order_over(server).await?;
    println!("  {case}: {ended}");
    Ok((plan, ended))
}

pub(super) async fn mine_chest(server: &Server) -> R<String> {
    let (plan, ended) = longer(
        server,
        "minechest",
        "local x = mine('wooden-chest', {-1.5, 0.5}) x.insert{name = 'coal', count = 100} P.bind(rec.id, rec.auto.works, x)",
    )
    .await?;
    let gone = lua(server, "rcon.print(tostring(not t_at.valid))").await?;
    lua(server, "rec.auto.works = nil rcon.print(1)").await?;
    Ok(match (ended.contains("job_done"), gone.as_str()) {
        (true, "true") => "built".to_string(),
        _ => format!("{plan}, chest gone {gone}: {ended}"),
    })
}

pub(super) async fn goal_pole(server: &Server) -> R<String> {
    let (plan, ended) = longer(
        server,
        "goalpole",
        "local goal = G.add(rec, 'iron-gear-wheel', 30, 'PLAYER') goal.status = 'PAUSED' local x = mine('small-electric-pole', {-1.5, 0.5}) P.bind(rec.id, goal, x)",
    )
    .await?;
    let stands = lua(server, "rcon.print(tostring(t_at.valid))").await?;
    lua(
        server,
        "storage.goals = {} rec.auto.works = nil rcon.print(1)",
    )
    .await?;
    Ok(
        match (
            plan == "none" || ended.contains("job_done"),
            stands.as_str(),
        ) {
            (true, "true") => "no job fails".to_string(),
            _ => format!("{plan}, pole stands {stands}: {ended}"),
        },
    )
}
/// A burner drill far from the network, an electric one to take its place: the way there takes more poles than one trip. Played until the
/// old one is out: what stands then.
pub(super) async fn long_pair(server: &Server) -> R<String> {
    lua(server, "clean_scene() e.teleport({70, 8}) for x = 68, 86 do for y = -8, 6 do s.create_entity{name = 'stone', position = {x + 0.5, y + 0.5}, amount = 5000} end end \
        local function mine(name, p, dir) local x = s.create_entity{name = name, position = p, direction = dir, force = f} assert(x, name) rec.built[x.unit_number] = x return x end \
        put('electric-energy-interface', -96, 0) mine('small-electric-pole', {-94.5, 0.5}) \
        local v = prototypes.entity['burner-mining-drill'].vector_to_place_result local d = mine('burner-mining-drill', {76, 0}, 0) local at = d.drop_position \
        local c = mine('wooden-chest', {math.floor(at.x) + 0.5, math.floor(at.y) + 0.5}) d.insert{name = 'coal', count = 20} \
        e.insert{name = 'small-electric-pole', count = 60} e.insert{name = 'electric-mining-drill', count = 2} e.insert{name = 'wooden-chest', count = 2} \
        t_auto, t_load = rec.auto, mod('power').load rec.auto = {home = {x = 70, y = 8}, fails = {}, skipped = {}, skip = {}, works = {works = true, surface = s.name, parts = {}}} \
        mod('power').load = function() return 0.1 end t_old, t_chest, t_job = d, c, nil storage.events = {} rcon.print(1)").await?;
    let mut word = String::new();
    for _ in 0..4 {
        let plan = until(server, "the electric drill planned", 6000,
        "local st = mod('autopilot_core').state(rec) st.fails = st.fails or {} st.skipped = st.skipped or {} st.skip = st.skip or {} st.home = st.home or {x = 70, y = 8} local a, why for _ = 1, 30 do a, why = mod('autopilot_steam').upgrade(rec, {burner_pairs = {{drill = t_old, chest = t_chest, ore = 'stone', kind = 'chest'}}, furnaces = {}, count = {}, poles = {}, labs = {}, unfed = {}, orphans = {}, loop_drills = {}, burners = {}}) \
         why = why and mod('words.init').say(why) if a or not (why and tostring(why):find('looking')) then break end end \
         if a and a.kind == 'steps' then t_job = a local n = {} for _, st in ipairs(a.args.steps) do local k = st.action .. ' ' .. (st.item or '') n[k] = (n[k] or 0) + 1 end rcon.print(#a.args.steps .. ' steps ' .. serpent.line(n)) \
         elseif a then rcon.print('') else rcon.print(why and tostring(why):find('looking') and '' or ('nothing: ' .. tostring(why))) end").await?;
        println!("  longpair, the trip: {plan}");
        if plan.starts_with("nothing") {
            break;
        }
        lua(server, "J.start(rec, 'steps', t_job.args) rcon.print(1)").await?;
        let ended = order_over(server).await?;
        println!(
            "  longpair: {}",
            ended.chars().take(300).collect::<String>()
        );
        word = lua(server, "local n = s.count_entities_filtered{name = 'electric-mining-drill'} rcon.print((t_old.valid and 'old one stands' or 'old one gone') .. ', new ones ' .. n .. ', poles ' .. s.count_entities_filtered{name = 'small-electric-pole'})").await?;
        println!("  longpair, now: {word}");
        if word.contains("gone") {
            break;
        }
    }
    lua(
        server,
        "rec.auto, mod('power').load = t_auto, t_load rcon.print(1)",
    )
    .await?;
    Ok(word)
}

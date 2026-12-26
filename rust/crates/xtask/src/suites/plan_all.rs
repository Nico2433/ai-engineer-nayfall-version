//! Every item and fluid some recipe of the loaded mods makes is planned once, as a goal for it would be: a plan or a reason why not, never an
//! error, it asks for no more of a raw than its own steps use, nor less, and no steps only hand things round. Space Age on each of its planets; with `FACTORIO_MODS=<mods folder>` that folder's mods instead (one command to try a pack), on
//! Nauvis or `PLANET=<name>`. With nothing researched and with everything. The five slowest are named; none may take LIMIT.
use crate::harness::with_server;
use crate::server::{Server, StartOptions};
use crate::suites::ports;
use crate::{R, check};
use std::collections::BTreeSet;
use std::path::PathBuf;
use std::time::{Duration, Instant};

/// The most one plan may take, its command's way there and back with it: measured again up to three times when it is over (a busy host).
const LIMIT: Duration = Duration::from_secs(2);

pub async fn run() -> R<()> {
    let mut o = StartOptions::port(ports::PLAN_ALL);
    if let Some(mods) = std::env::var_os("FACTORIO_MODS").map(PathBuf::from) {
        o.mods_from = Some(mods);
        o.ready_timeout = Some(Duration::from_secs(600));
    } else {
        o.space_age = true;
    }
    with_server("plan-all", o, body).await
}

const ITEMS: &str = "local items, seen = {}, {} plan_all_items = items \
    for _, r in pairs(prototypes.recipe) do if not r.hidden then for _, p in ipairs(r.products) do \
      if not seen[p.name] then seen[p.name] = true items[#items + 1] = p.name end end end end table.sort(items) ";

/// `round(p)`: recipes of running steps of `p` that together take again all they make, or nil. A step that gives a thing none of
/// the others takes, or takes one none gives, is no part of it; in what is left, one thing at a time is cancelled out.
const ROUND: &str = "local function round(p) local set = {} \
    for _, e in ipairs(p.recipes) do if e.crafts > 1e-6 then local net = {} \
      for _, x in ipairs(e.outs) do local k = x.kind .. ' ' .. x.name net[k] = (net[k] or 0) + x.amount end \
      for _, x in ipairs(e.ins) do local k = x.kind .. ' ' .. x.name net[k] = (net[k] or 0) - x.amount end \
      set[#set + 1] = {net = net, names = e.recipe} end end \
    local peeled = true while peeled do peeled = false local gives, takes = {}, {} \
      for _, r in ipairs(set) do for k, v in pairs(r.net) do if v > 1e-9 then gives[k] = true elseif v < -1e-9 then takes[k] = true end end end \
      for i = #set, 1, -1 do for k, v in pairs(set[i].net) do if v > 1e-9 and not takes[k] or v < -1e-9 and not gives[k] then \
        table.remove(set, i) peeled = true break end end end end \
    local things = {} for _, r in ipairs(set) do for k in pairs(r.net) do things[k] = true end end \
    for k in pairs(things) do local rest, up, down = {}, {}, {} \
      for _, r in ipairs(set) do local v = r.net[k] or 0 local to = v > 1e-9 and up or v < -1e-9 and down or rest to[#to + 1] = r end \
      for _, a in ipairs(up) do for _, b in ipairs(down) do local net, x, y = {}, -b.net[k], a.net[k] \
        for t, v in pairs(a.net) do net[t] = v * x end for t, v in pairs(b.net) do net[t] = (net[t] or 0) + v * y end \
        rest[#rest + 1] = {net = net, names = a.names .. ' + ' .. b.names} end end \
      set = rest end \
    return set[1] and set[1].names end ";

/// `off(p)`: what plan `p` asks of a raw that its steps don't take, or lacks, a minute; nil for a plan refused over its by-products (it isn't
/// sized). `spare`: the raws one of its steps also gives beside its own item, which nothing counts on (a fluid's by-products are balanced).
/// `cut`: the solids it is short of because the step that makes them was cut down to fit the fluid it makes beside (see goals_balance): named, and
/// a failure only when the plan doesn't say it (`p.short`).
const OFF: &str = "local function unsized(p) for _, b in ipairs(p.blockers) do if b.code == 'NO_OUTLET' or b.code == 'UNSUPPORTED_LOOP' then return true end end return false end \
    local function off(p) if unsized(p) then return nil end \
    local made, used, out, spare, beside, cut = {}, {}, {}, {}, {}, {} \
    used[(prototypes.item[p.item] and 'item ' or 'fluid ') .. p.item] = p.rate \
    for _, e in ipairs(p.recipes) do \
      if e.fluid_out or e.kind == 'fluid' then for _, x in ipairs(e.outs) do beside[x.kind .. ' ' .. x.name] = true end end \
      for _, x in ipairs(e.outs) do if x.amount < 0.001 then return nil end local k = x.kind .. ' ' .. x.name made[k] = (made[k] or 0) + x.amount * e.crafts end \
      for _, x in ipairs(e.ins) do local k = x.kind .. ' ' .. x.name used[k] = (used[k] or 0) + x.amount * e.crafts end end \
    local raw = {} for _, x in ipairs(p.raw) do raw[(x.fluid and 'fluid ' or 'item ') .. x.item] = true end \
    for k, u in pairs(used) do local m = made[k] or 0 \
      if p.recipe and not raw[k] and u - m > 1e-6 * math.max(1, u) then \
        if beside[k] and k:find('^item') then cut[#cut + 1] = k:sub(6) else out[#out + 1] = string.format('%s used %.4g, made %.4g', k, u, m) end end end \
    for _, x in ipairs(p.raw) do local k = (x.fluid and 'fluid ' or 'item ') .. x.item \
      local u, m = used[k] or 0, made[k] or 0 local d = x.rate - math.max(0, u - m) \
      if d > 1e-6 * math.max(1, u) and not x.fluid and m > 0 and x.rate <= u * (1 + 1e-6) then spare[#spare + 1] = x.item \
      elseif p.recipe and math.abs(d) > 1e-6 * math.max(1, u) then out[#out + 1] = string.format('%s asked for %.4g, used %.4g, made %.4g', k, x.rate, u, m) end end \
    local idle = round(p) if idle then out[#out + 1] = 'steps that only hand things round: ' .. idle end \
    if cut[1] and not idle then return nil, spare, cut end \
    if out[1] then local steps = {} for _, e in ipairs(p.recipes) do steps[#steps + 1] = string.format('%s x %.4g', e.recipe, e.crafts) end \
      out[#out + 1] = 'its steps a minute: ' .. table.concat(steps, ', ') end \
    return out[1] and table.concat(out, '; '), spare, cut end ";

async fn body(server: &Server) -> R<()> {
    // (The first command only warns about achievements.)
    server.lua("rcon.print(1)").await?;
    server.lua("rcon.print(1)").await?;
    let asked = crate::case::selector("PLANET");
    let planets = match (&asked, std::env::var_os("FACTORIO_MODS")) {
        (Some(planet), _) => planet.clone(),
        (None, Some(_)) => "nauvis".into(),
        (None, None) => {
            server
                .mod_lua("local out = {} for name in pairs(game.planets) do out[#out + 1] = name end rcon.print(table.concat(out, ' '))")
                .await?
        }
    };
    for planet in planets.split_whitespace() {
        for researched in [false, true] {
            plan_all(server, planet, researched).await?;
        }
    }
    Ok(())
}

/// Technologies researched by one command: a big pack's mods make each take tens of milliseconds, and all of them in one
/// command (`research_all_technologies`) holds the game for minutes, longer than an answer is waited for.
const SLICE: usize = 50;

/// Every enabled technology, a slice a command.
async fn research_all(server: &Server) -> R<()> {
    let n = server
        .mod_lua(
            "plan_all_techs = {} for name, t in pairs(game.forces.player.technologies) do \
               if t.enabled and not t.researched then plan_all_techs[#plan_all_techs + 1] = name end end rcon.print(#plan_all_techs)",
        )
        .await?;
    let n: usize = n
        .trim()
        .parse()
        .map_err(|_| format!("how many technologies: {n}"))?;
    for from in (1..=n).step_by(SLICE) {
        let to = n.min(from + SLICE - 1);
        server
            .mod_lua(&format!(
                "for i = {from}, {to} do game.forces.player.technologies[plan_all_techs[i]].researched = true end rcon.print(1)"
            ))
            .await?;
    }
    Ok(())
}

async fn plan_all(server: &Server, planet: &str, researched: bool) -> R<()> {
    let what = if researched {
        research_all(server).await?;
        "all researched"
    } else {
        server
            .mod_lua("game.forces.player.reset_technologies() rcon.print(1)")
            .await?;
        "nothing researched"
    };
    let n = server
        .mod_lua(&format!(
            "{ITEMS}local planet = game.planets['{planet}'] if not planet.surface then planet.create_surface() end \
             rcon.print(#items)"
        ))
        .await?;
    let n: usize = n
        .trim()
        .parse()
        .map_err(|_| format!("{planet}: how many: {n}"))?;
    let began = Instant::now();
    let (mut raised, mut unsettled, mut cut) = (vec![], vec![], vec![]);
    let (mut blocked, mut spare) = (0, BTreeSet::new());
    let mut slow: Vec<(Duration, String)> = vec![];
    for i in 1..=n {
        let asked = format!(
            "{ROUND}{OFF}local item = plan_all_items[{i}] local G, s, out = mod('goals'), game.planets['{planet}'].surface, {{}} \
             local ok, p = pcall(function() local g = G.game_graph(game.forces.player, s, {{x = 0, y = 0}}) \
               return G.resolve(g, item, 10, {{supplied = G.supplied_here(g, item)}}) end) \
             if not ok then out[1] = 'raised ' .. item .. ': ' .. (type(p) == 'table' and p.message or tostring(p)) \
             else if p.blockers[1] then out[1] = 'blocked ' .. item end \
               local wrong, also, short = off(p) for _, x in ipairs(also or {{}}) do out[#out + 1] = 'spare ' .. x end \
               for _, x in ipairs(short or {{}}) do out[#out + 1] = 'cut ' .. item .. ' (' .. x .. ')' end \
               if p.recipe and (short ~= nil and short[1] ~= nil) ~= (p.short ~= nil) and not unsized(p) then out[#out + 1] = 'off ' .. item .. ': made short: ' .. tostring(p.short and p.short.text or 'not said') end \
               if wrong then out[#out + 1] = 'off ' .. item .. ': ' .. wrong end end \
             out[#out + 1] = 'item ' .. item rcon.print(table.concat(out, '\\n'))"
        );
        let at = Instant::now();
        let out = server.mod_lua(&asked).await?;
        let mut took = at.elapsed();
        for _ in 0..3 {
            if took > LIMIT {
                let at = Instant::now();
                server.mod_lua(&asked).await?;
                took = took.min(at.elapsed());
            }
        }
        for line in out.trim().lines() {
            match line.split_once(' ') {
                Some(("item", x)) => slow.push((took, x.to_string())),
                Some(("blocked", _)) => blocked += 1,
                Some(("raised", x)) => raised.push(x.to_string()),
                Some(("off", x)) => unsettled.push(x.to_string()),
                Some(("spare", x)) => drop(spare.insert(x.to_string())),
                Some(("cut", x)) => cut.push(x.to_string()),
                _ => return Err(format!("{planet}: plan {i}: {out}")),
            }
        }
        // (A big pack takes many minutes.)
        if i % 500 == 0 && began.elapsed() > Duration::from_secs(30) {
            println!(
                "{planet}, {what}: {i} of {n}, {:.0} s",
                began.elapsed().as_secs_f64()
            );
        }
    }
    slow.sort_by(|a, b| b.cmp(a));
    slow.truncate(5);
    let slowest: Vec<String> = slow
        .iter()
        .map(|(t, x)| format!("{x} {:.2} s", t.as_secs_f64()))
        .collect();
    println!(
        "{planet}, {what}: {n} planned in {:.0} s, {blocked} of them with a reason why not yet, solid by-products not counted on: {}; the slowest: {}",
        began.elapsed().as_secs_f64(),
        spare.into_iter().collect::<Vec<_>>().join(", "),
        slowest.join(", ")
    );
    if !cut.is_empty() {
        println!(
            "  {} short of a solid whose step was cut down to fit its fluid: {}",
            cut.len(),
            cut.join(", ")
        );
    }
    check!(
        "plan-all",
        n > 100 && raised.is_empty(),
        "{planet}, {what}: {} of {n} plans raise an error:\n{}",
        raised.len(),
        raised.join("\n")
    );
    check!(
        "plan-all",
        unsettled.is_empty(),
        "{planet}, {what}: {} of {n} plans ask for more or less than their steps take:\n{}",
        unsettled.len(),
        unsettled.join("\n")
    );
    check!(
        "plan-all",
        slow.iter().all(|x| x.0 <= LIMIT),
        "{planet}, {what}: a plan takes over {LIMIT:?}: {}",
        slowest.join(", ")
    );
    Ok(())
}

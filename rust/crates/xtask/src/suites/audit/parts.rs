//! The audit's cases of "what a player takes out stays out" (knowledge/parts.lua), on goals made up round real
//! buildings: each kind's parts, lost against removed, put back, upgraded, and the pause when nothing comes of it.
use super::case;
use crate::R;
use crate::server::Server;

/// A goal of `kind` whose parts the engineer built: two machines, an inserter, the output chest and a pole. `said`
/// collects its news; `left()` is what a build of the goal would still place of them.
const GOAL: &str = r#"e.teleport({-18, -18}) storage.goals = {} storage.parts = nil
    for _, x in pairs(s.find_entities_filtered{area = {{-24, -24}, {24, 24}}}) do if x ~= e then x.destroy() end end
    local parts, goals, util = mod('parts'), mod('goals'), mod('util')
    local made = {asm = put("assembling-machine-1", 0.5, 0.5), asm2 = put("assembling-machine-1", 4.5, 0.5),
      chest = put("wooden-chest", 0.5, 3.5), pole = put("small-electric-pole", 2.5, 0.5)}
    local goal = {id = "g201", item = "iron-gear-wheel", recipe = "iron-gear-wheel", status = "ACTIVE", surface = s.name,
      origin = "PLAYER", trace = {}, made = 0, kind = "automate", rate = 30,
      tasks = {{id = "t1", kind = "BUILD", target = "iron-gear-wheel", count = 2, status = "AVAILABLE", depends = {}},
        {id = "t2", kind = "VERIFY", status = "BLOCKED", depends = {"t1"}}}, samples = {}, units = {}, created = game.tick,
      block = {placed = true, outputs = {{chest = {x = 0.5, y = 3.5}}}}}
    storage.goals[rec.id] = {next = 202, list = {goal}}
    local built, places = rec.built, {}
    rec.built = rec.built or {}
    for _, k in ipairs({"asm", "asm2", "chest", "pole"}) do
      rec.built[made[k].unit_number] = made[k]
      places[#places + 1] = {made[k].name, {position = made[k].position}}
    end
    parts.filter(rec, goal, places)
    local function left()
      local out = {}
      for _, pl in ipairs(parts.filter(rec, goal, places)) do
        if not util.standing(s, e.force, prototypes.item[pl[1]].place_result.name, pl[2].position) then out[#out + 1] = pl[1] end
      end
      return table.concat(out, " ")
    end
    local said = {}
    local news = goals.news
    goals.news = function(_, _, text) said[#said + 1] = text end
    local function take(k) parts.taken(made[k].unit_number) made[k].destroy() end
    -- (The parts' second on the clock.)
    local function second() parts.free_arms() goals.parts_watch() end
    local function quiet() goal.parts_news.tick = game.tick - 600 second() end
    local works = rec.auto and rec.auto.works
    local function done() goals.news = news storage.goals = {} storage.parts = nil if rec.auto then rec.auto.works = works end end
    "#;

pub(super) async fn cases(server: &Server) -> R<()> {
    let run = |name: &'static str, body: &'static str| {
        let code = [
            GOAL,
            "local ok, err = pcall(function()\n",
            body,
            "\nend) done() assert(ok, err)",
        ]
        .concat();
        async move { case(server, name, &code).await }
    };
    // Something of it destroyed, then its parts forgotten (planned anew): the mark goes with them, and nothing asks for it for ever.
    run(
        "lost_forgotten",
        r#"made.asm.die()
        assert(goal.lost and #parts.lost(goal) == 1, "not lost: " .. tostring(goal.lost))
        parts.forget(goal)
        assert(not goal.lost and #parts.lost(goal) == 0, "still marked")
        goal.lost = true -- (a save from before)
        local ok, err = pcall(mod('autopilot_upkeep').ammo_waits, rec)
        assert(ok, "a decision fails for it: " .. tostring(err))"#,
    )
    .await?;
    // Time it stood blocked, or was still going up, isn't time it gave nothing: built with the spot left empty, and judged then.
    run(
        "parts_waited",
        r#"take("pole") quiet()
        local function waited() goal.parts_out.tick = game.tick - 8000 second() end
        goal.status = "BLOCKED" waited() goal.status = "ACTIVE" second()
        assert(goal.status == "ACTIVE", "judged on the time it stood blocked: " .. goal.status)
        goal.block.placed = nil waited()
        assert(goal.status == "ACTIVE", "judged while it goes up: " .. goal.status)
        goal.block.placed = true waited()
        assert(goal.status == "ACTIVE", "judged the moment it is built: " .. goal.status)
        waited() assert(goal.status == "PAUSED_BY_OWNER", "never judged: " .. goal.status)"#,
    )
    .await?;
    // Taken out: left out of every build, the rest goes on, said once with counts.
    run(
        "part_taken",
        r#"take("asm") take("pole")
        assert(left() == "", "put back: " .. left())
        assert(goal.status == "ACTIVE", goal.status)
        quiet() second()
        assert(#said == 1, serpent.line(said))
        assert(said[1]:find("1 assembling-machine-1, 1 small-electric-pole", 1, true) and said[1]:find("resume goal g201", 1, true), said[1])
        goals.asked_again(rec.id, goal)
        assert(left() == "assembling-machine-1 small-electric-pole", "asked for again: " .. left())"#,
    )
    .await?;
    // Destroyed: built again, without a word.
    run(
        "part_died",
        r#"parts.died(made.asm) made.asm.destroy()
        assert(left() == "assembling-machine-1", "not rebuilt: " .. left())
        assert(not goal.parts_news and goal.status == "ACTIVE")"#,
    )
    .await?;
    // Every machine taken out: the goal pauses; one put back by hand and it goes on by itself.
    run(
        "part_vital",
        r#"take("asm") take("asm2")
        second()
        assert(goal.status == "PAUSED_BY_OWNER", goal.status)
        quiet()
        assert(said[1]:find("2 assembling-machine-1", 1, true) and said[1]:find("paused", 1, true), serpent.line(said))
        parts.built(put("assembling-machine-1", 0.5, 0.5))
        second()
        assert(goal.status == "PAUSED_BY_OWNER", "one is still out")
        parts.built(put("assembling-machine-1", 4.5, 0.5))
        second()
        assert(goal.status == "ACTIVE" and left() == "", goal.status .. " " .. left())"#,
    )
    .await?;
    // The pole that feeds it all: nothing is given for a while, so it is the reason.
    run(
        "part_stops_all",
        r#"take("pole") quiet()
        assert(goal.status == "ACTIVE", goal.status)
        goal.parts_out.tick = game.tick - 8000 second()
        assert(goal.status == "PAUSED_BY_OWNER", goal.status)
        assert(#said == 2 and said[2]:find("small-electric-pole", 1, true), serpent.line(said))"#,
    )
    .await?;
    // Paused for giving nothing, after the news was said: the part given back, it goes on.
    run(
        "part_given_back",
        r#"take("pole") quiet()
        goal.parts_out.tick = game.tick - 8000 second()
        assert(goal.status == "PAUSED_BY_OWNER", goal.status)
        second() second()
        parts.built(put("small-electric-pole", 2.5, 0.5))
        second()
        assert(goal.status == "ACTIVE" and left() == "", goal.status .. " " .. left())"#,
    )
    .await?;
    // Upgraded (the old one mined, another of its kind built at the spot): the new one is the part, never put back.
    run(
        "part_upgraded",
        r#"take("asm")
        local two = put("assembling-machine-2", 0.5, 0.5)
        parts.built(two)
        assert(not goal.parts_news, "said after an upgrade")
        parts.died(two) two.destroy()
        assert(left() == "assembling-machine-2", "rebuilt as: " .. left())"#,
    )
    .await?;
    // Marked for robots, and the engineer's own order: both are a person's hand. Cancelled: the entries go.
    run(
        "part_marked",
        r#"parts.marked(made.asm, 1) assert(storage.parts.marked[made.asm.unit_number] == 1)
        take("asm")
        assert(parts.removed(goal) == 1)
        goals.cancel(rec.id, goal)
        assert(not goal.parts and not next(storage.parts.units) and not next(storage.parts.tiles[s.name]), serpent.line(storage.parts))"#,
    )
    .await?;
    // Autopilot off and on, or a blocked goal of its own it tries again by itself: what was taken out stays out (25 poles of a line
    // taken down came back, 2027-01-01). Asked for, it comes back.
    run(
        "part_switch",
        r#"local A, busy = mod('autopilot'), storage.keep_busy
        local lamp = put("small-electric-pole", 8.5, 0.5)
        rec.auto = rec.auto or {}
        local mine = {works = true, status = "BUILT", owner = rec.id, surface = s.name, parts = {}}
        rec.auto.works = mine
        parts.bind(rec.id, mine, lamp) parts.taken(lamp.unit_number) lamp.destroy()
        assert(parts.removed(mine) == 1, "not taken out")
        goal.origin = "AUTONOMOUS" take("asm") goals.block(rec, goal, "EXECUTOR_ERROR", "the test")
        local ok, err = pcall(function()
          A.switch(rec.id, false) A.switch(rec.id, true)
          assert(parts.removed(mine) == 1 and #parts.lost(mine) == 0, "the works' pole is to be put back")
          assert(parts.removed(goal) == 1 and left() == "", "the goal's machine is to be put back: " .. left())
          assert(goal.status == "ACTIVE", "the goal wasn't tried again: " .. goal.status)
          take("asm2") take("chest") take("pole") goals.block(rec, goal, "EXECUTOR_ERROR", "the test")
          A.switch(rec.id, false) A.switch(rec.id, true)
          assert(goal.status == "BLOCKED" and parts.removed(goal) == 4, "taken down whole: " .. goal.status .. " " .. parts.removed(goal))
          local got = mod('tools_common').tools.goal(rec, {action = "resume", id = "works"})
          assert(#parts.lost(mine) == 1 and got.put_back == "1 small-electric-pole", serpent.line(got))
          local again, no = pcall(mod('tools_common').tools.goal, rec, {action = "resume", id = "works"})
          assert(not again and util.words(no):find("Nothing", 1, true), "nothing is out any more: " .. tostring(util.words(no)))
        end)
        storage.keep_busy = busy
        assert(ok, err)"#,
    )
    .await?;
    // A save from before: what each kind had bound is taken on, and nothing is removed by loading.
    run(
        "part_adopted",
        r#"goal.parts, storage.parts = nil, nil
        goal.outpost = {units = {made.asm.unit_number, made.chest.unit_number}}
        parts.adopt_saved()
        assert(table_size(goal.parts) == 2 and parts.removed(goal) == 0, serpent.line(goal.parts))
        take("asm") assert(parts.removed(goal) == 1)"#,
    )
    .await?;
    Ok(())
}

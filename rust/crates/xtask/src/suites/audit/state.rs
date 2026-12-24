//! What is kept in the save and beside it: one goal's error is its own, and nothing set for the length of a call outlives an error.
use super::case;
use crate::R;
use crate::server::Server;

pub(super) async fn state(server: &Server) -> R<()> {
    server.expect_fault("boom on purpose");
    // One goal that raises is blocked with the reason; the one behind it gets its turn. An item whose planning raised is passed over.
    case(
        server,
        "raises",
        r#"storage.goals = {}
        local cells, D = mod('production.cells'), mod('auto.autopilot_decide')
        local a, b = G.add(rec, "iron-gear-wheel", 30, "PLAYER"), G.add(rec, "copper-cable", 30, "PLAYER")
        assert(a.status == "ACTIVE" and b.status == "ACTIVE", a.status .. " " .. b.status)
        local decide = cells.decide
        cells.decide = function(_, _, goal) if goal == a then error("boom on purpose") end return {kind = "walk", args = {x = 1, y = 1}, describe = "for the other"} end
        local ok, action = pcall(D.decide, rec, mod('auto.autopilot_survey').survey(rec), false)
        cells.decide = decide
        assert(ok, "the error went up: " .. tostring(type(action) == "table" and action.message or action))
        assert(action and action.describe:find("for the other"), "the goal behind it wasn't asked: " .. serpent.line(action))
        assert(a.status == "BLOCKED" and a.reason:find("^EXECUTOR_ERROR: .*boom"), a.status .. " " .. tostring(a.reason))
        assert(b.status == "ACTIVE", "the other goal: " .. b.status)
        storage.goals = {}
        local first = G.next_autonomous(rec, false, false)
        G.pass_over(rec, first)
        local second = G.next_autonomous(rec, false, false)
        assert(first and second and first ~= second, tostring(first) .. " then " .. tostring(second))
        storage.goals[0].passed[first] = game.tick
        assert(G.next_autonomous(rec, false, false) == first, "tried again later")
        storage.goals = {}"#,
    )
    .await?;
    // What a module keeps for the length of a call is as before once the call raised: a player who joins later has no other value.
    case(
        server,
        "during",
        r##"local util, cells, A = mod('core.util'), mod('production.cells'), mod('auto.autopilot')
        storage.goals, storage.ai_turn = {}, nil
        G.add(rec, "iron-gear-wheel", 30, "PLAYER")
        rec.auto, rec.job, rec.crafting = nil, nil, nil
        local watch = cells.watch_piped
        cells.watch_piped = function() error("boom on purpose") end
        local ok2, err2 = pcall(A.tick)
        cells.watch_piped = watch
        assert(ok2, tostring(err2))
        assert(rec.auto.status and rec.auto.status:find("boom"), "it didn't raise in the decision: " .. tostring(rec.auto.status))
        assert(rawget(A, "deciding") == nil, "left behind by the error")
        rec.auto, storage.goals = nil, {}
        local t = {k = 1}
        local ok, err = pcall(util.during, t, "k", 2, function(x) assert(t.k == 2 and x == 3) error({message = "no"}) end, 3)
        assert(not ok and err.message == "no" and t.k == 1, "put back, and the same error: " .. serpent.line(err))
        assert(select("#", util.during(t, "k", 2, function() return nil, nil end)) == 2, "every result")"##,
    )
    .await?;
    // An index of what goals reserve is made a few goals a call, by their place in the list: one pruned meanwhile makes it skip no other.
    case(
        server,
        "pruned",
        r##"storage.goals, storage.layout_index = {}, nil
        local items = {"iron-gear-wheel", "copper-cable", "iron-stick", "pipe", "stone-brick", "iron-chest", "stone-furnace", "wooden-chest", "transport-belt"}
        for _, item in ipairs(items) do G.add(rec, item, 30, "PLAYER") end
        local list = G.list(0)
        for _, g in ipairs(list) do g.status = "ACTIVE" end
        assert(#list >= 8, "goals: " .. #list)
        list[2].status, list[2].cancelled_at, list[2].block, list[2].farm, list[2].outpost = "CANCELLED", game.tick - 6 * 3600, nil, nil, nil
        local surface = rec.entity.surface.name
        for _, g in ipairs(list) do g.surface = surface end
        storage.layout_index, storage.layout_work = nil, nil
        assert(not G.layout_ready(surface), "made at once: nothing to look at")
        local n = #list
        G.prune(rec, storage.goals[0])
        assert(#list == n - 1, "one pruned")
        local idx = G.layout_index(surface)
        for _, g in ipairs(list) do assert(idx.by_goal["0:" .. g.id], g.id .. " of " .. #list .. " was skipped: " .. serpent.line(idx.by_goal, {maxlevel = 1})) end
        storage.goals, storage.layout_index = {}, nil"##,
    )
    .await?;
    // A player called "3" isn't player 3; the owner repeating a guest's order makes it theirs; no table's address is kept as a reason.
    case(
        server,
        "names",
        r##"local util, memory = mod('core.util'), mod('crew.memory')
        local had, mem = storage.test_players, rec.memory
        storage.test_players = {{name = "3", index = 99, connected = true}, {name = "Cy", index = 3, connected = true}}
        assert(util.find_player(3).name == "Cy", "the number 3 found " .. util.find_player(3).name)
        assert(util.find_player("3").index == 99 and util.find_player("cy").index == 3 and util.find_player("99").index == 99, "by a text")
        rec.memory = nil
        local e = memory.add(rec, "order", "keep the lamps lit", nil, nil, "Cy")
        assert(rec.memory.entries[1].by_index == 3, "a guest's: " .. serpent.line(rec.memory.entries))
        memory.add(rec, "order", "keep the lamps lit")
        assert(#rec.memory.entries == 1 and rec.memory.entries[1].by == nil and memory.followed(rec, rec.memory.entries[1]), "the owner's now: " .. serpent.line(rec.memory.entries))
        storage.test_players, rec.memory = had, mem
        for _, x in ipairs({{status = "ACTIVE"}, {message = "no"}, "why"}) do assert(not util.words(x):find("table:", 1, true), util.words(x)) end"##,
    )
    .await?;
    super::kinds::kinds(server).await
}

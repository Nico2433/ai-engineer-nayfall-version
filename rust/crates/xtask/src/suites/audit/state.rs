//! What is kept in the save and beside it: one goal's error is its own, and nothing set for the length of a call outlives an error.
use super::case;
use crate::R;
use crate::server::Server;

pub(super) async fn state(server: &Server) -> R<()> {
    // One goal that raises is blocked with the reason; the one behind it gets its turn. An item whose planning raised is passed over.
    case(
        server,
        "raises",
        r#"storage.goals = {}
        local cells, D = mod('production.cells'), mod('auto.autopilot_decide')
        local a, b = G.add(rec, "iron-gear-wheel", 30, "PLAYER"), G.add(rec, "copper-cable", 30, "PLAYER")
        assert(a.status == "ACTIVE" and b.status == "ACTIVE", a.status .. " " .. b.status)
        local decide = cells.decide
        cells.decide = function(_, _, goal) if goal == a then error("boom") end return {kind = "walk", args = {x = 1, y = 1}, describe = "for the other"} end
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
        local t = {k = 1}
        local ok, err = pcall(util.during, t, "k", 2, function(x) assert(t.k == 2 and x == 3) error({message = "no"}) end, 3)
        assert(not ok and err.message == "no" and t.k == 1, "put back, and the same error: " .. serpent.line(err))
        assert(select("#", util.during(t, "k", 2, function() return nil, nil end)) == 2, "every result")
        storage.goals, storage.ai_turn = {}, nil
        G.add(rec, "iron-gear-wheel", 30, "PLAYER")
        rec.auto, rec.job, rec.crafting = nil, nil, nil
        local watch = cells.watch_piped
        cells.watch_piped = function() error("boom") end
        local ok2, err2 = pcall(A.tick)
        cells.watch_piped = watch
        assert(ok2, tostring(err2))
        assert(rec.auto.status and rec.auto.status:find("boom"), "it didn't raise in the decision: " .. tostring(rec.auto.status))
        assert(A.deciding == nil, "left behind by the error")
        rec.auto, storage.goals = nil, {}"##,
    )
    .await
}

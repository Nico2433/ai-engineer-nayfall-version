use super::{check, problems};

fn found(files: &[(&str, &str)]) -> Vec<(usize, String)> {
    let files: Vec<(String, String)> = files
        .iter()
        .map(|(n, s)| (n.to_string(), s.to_string()))
        .collect();
    check(&files).into_iter().map(|x| (x.1, x.2)).collect()
}

const LINES: &str = r#"local M = {}
local function lowest(x)
  if x then return x end
  return nil, {code = "line_lane_short", need = 1}
end
local function pick_belt(force)
  return lowest(force)
end
M.pick_belt = pick_belt
return M
"#;

#[test]
fn a_reason_joined_searched_or_formatted_is_found() {
    let user = r#"local lines = require("scripts.production.lines")
local function f(O, plan, t)
  local belt, bwhy, bcode = lines.pick_belt(O)
  if bcode == "NO_BELT" then bwhy = "no belt: " .. bwhy end
  local why = "a text"
  local _, why = lines.pick_belt(O)
  why = why .. " and more"
  log(plan.why .. ".")
  local parts = {}
  local _, one = lines.pick_belt(O)
  parts[#parts + 1] = one
  log(table.concat(parts, ", "))
  local _, w = lines.pick_belt(O)
  if w:find("x") or #w > 1 or w == "no room" then end
  log(string.format("%s", w) .. tostring(w) .. serpent.line(w) .. (w or "none"))
end
"#;
    let named: Vec<(usize, String)> = found(&[("lines", LINES), ("user", user)]);
    let at = |line: usize| named.iter().filter(|x| x.0 == line).count();
    for (line, n) in [(4, 1), (7, 1), (8, 1), (12, 1), (14, 3), (15, 4)] {
        assert_eq!(at(line), n, "line {line}: {named:?}");
    }
    assert_eq!(named.len(), 11, "{named:?}");
}

#[test]
fn a_reason_said_wrapped_asked_its_code_or_handed_on_passes() {
    let user = r#"local lines = require("scripts.production.lines")
local words = require("scripts.words.init")
local function f(O, goal)
  local belt, why = lines.pick_belt(O)
  if why and why.code == "x" then goal.why = why end
  log("it: " .. words.say(why) .. (why and (": " .. words.say(why)) or ""))
  local whole = words.wrap(why, {code = "w"})
  why = words.say(why)
  log(why .. ".")
  local _, other = lines.pick_belt(O)
  return nil, other or "x"
end
local function g(why) return why .. "." end
"#;
    assert_eq!(found(&[("lines", LINES), ("user", user)]), []);
}

#[test]
fn a_use_is_listed_or_a_problem_and_a_line_left_over_too() {
    let hit = vec![("a".to_string(), 3, "s.why".to_string(), "joined with `..`")];
    assert!(problems(&hit, "# x\na s.why: a sentence\n").is_empty());
    assert!(
        problems(&hit, "")
            .concat()
            .contains("mod/scripts/a.lua:3: `s.why`")
    );
    assert!(
        problems(&[], "a s.why: a sentence\n")
            .concat()
            .contains("take it out")
    );
}

#[test]
fn what_hands_a_reason_on_hands_it_out() {
    let user = r#"local function no(code, why) return nil, code, why end
local function kit(x)
  if x then return no("RATE_LIMIT", {code = "slow"}) end
  return no("NO_ROOM", "a text")
end
local function step()
  local ok, code, why = kit(1)
  if not ok then return nil, code, why end
end
local function f()
  local _, _, said = step()
  log("because " .. said)
end
"#;
    assert_eq!(found(&[("user", user)]), [(12, "said".to_string())]);
}

/// What a function handed to a wrapper answers with comes back out of the wrapper (`acquire`'s wait came this way, from a
/// drill's build under `util.during`, and was joined to words).
#[test]
fn a_reason_from_a_function_handed_to_a_wrapper_is_followed() {
    let user = r#"local util = require("scripts.core.util")
local lines = require("scripts.production.lines")
local function build(rec)
  return nil, {code = "no_room"}
end
local function outlet(rec)
  local action, why = util.during(rec, "planning", true, build, rec)
  return action, why
end
local function f(O)
  local _, why = outlet(O)
  log("needs: " .. why)
  local _, a = site.scanning(build, O)
  log(a .. ".")
  local ok, _, b = pcall(lines.pick_belt, O)
  log(b .. ".")
  local _, c = M.nested(O, function() return nil, {code = "x"} end)
  log(c .. ".")
  local _, _, d = xpcall(build, note, O)
  log(d .. ".")
  local ok2, e = pcall(build, O)
  log(tostring(ok2) .. e)
end
"#;
    let named = found(&[("lines", LINES), ("user", user)]);
    let lines: Vec<usize> = named.iter().map(|x| x.0).collect();
    assert_eq!(lines, [12, 14, 16, 18, 20], "{named:?}");
}

/// `rec.fuel_cycle.text` was a code and was joined to words in two other files.
#[test]
fn a_reason_kept_in_a_field_is_followed_to_where_it_is_read() {
    let writer = r#"local function f(rec, goal, b)
  local why = {code = "only_burns_itself"}
  rec.fuel_cycle = {item = b, text = why, tick = 1}
  goal.no_farm = why
  local x = {text = "plain"}
end
"#;
    let reader = r#"local words = require("scripts.words.init")
local function f(rec, goal, why, text, other)
  local c = rec.fuel_cycle
  log(text .. "; " .. c.text)
  log(rec.fuel_cycle.text .. ".")
  log(goal.no_farm .. ".")
  why = words.wrap(why, {code = "and_cycle", cycle = c.text})
  log(words.say(c.text) .. c.item .. other.text)
  c = other
  log(c.text .. ".")
end
"#;
    let template = r#"return {
  and_cycle = function(r, to, say)
    return say(r.because, to) .. "; " .. r.cycle
  end,
  fine = function(r, to, say) return say(r.cycle, to) .. r.name end,
}
"#;
    let named = found(&[
        ("writer", writer),
        ("reader", reader),
        ("words/x", template),
    ]);
    let lines: Vec<usize> = named.iter().map(|x| x.0).collect();
    // (`goal.no_farm` isn't in HELD: its write is what is said.)
    assert_eq!(lines, [4, 5, 3, 4], "{named:?}");
    assert_eq!(named[3].1, "goal.no_farm", "{named:?}");
}

//! Nothing changes the game without an engine (a part of `check`). `game_writes.txt` is what the game's API lets a script
//! write or call that changes something. Every such write or call in mod/scripts is one of three: covered by a row of
//! engines.rs or by hands.rs, a row here, or refused. A row here names the one engine of those names (none yet: ""); other
//! files' sites are counted in `changes.txt`, which may only shrink.
//!
//! Not seen: a write through a table key (`e[name] = v`) or a function held in a local; a call on a name a `require` made;
//! and, for the names the mod's own tables and functions use too (`SHARED_ATTRS`, `SHARED_CALLS`), a game object under a
//! name that isn't one of `OBJECTS`.
use super::engines::Row;
use crate::counted::{Of, Rule};
use crate::{R, server::root};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::LazyLock;

/// (what, the attributes and methods, a line it catches, the engine under mod/scripts, what is said of another file)
#[rustfmt::skip]
pub(super) const ROWS: &[Row] = &[
    ("stop-walking", "walking_state", "e.walking_state={walking=false}", "job/jobs_walking", "stopping is walking too: ask engineer.halt, or hand job/jobs_walking the step"),
    ("mining", "mining_state selected update_selected_entity", "e.selected=target", "crew/engineer_body", "the hand that mines is engineer.mine's (without a target it stops)"),
    ("spider-aim", "vehicle_automatic_targeting_parameters", "v.vehicle_automatic_targeting_parameters=was", "core/spider_aim", "a vehicle's own targeting is core/spider_aim's to set and put back"),
    ("artillery-auto", "artillery_auto_targeting", "a.artillery_auto_targeting=false", "combat/defense_artillery", "whether a gun fires by itself is combat/defense_artillery's"),
    ("turret-targets", "set_priority_target ignore_unprioritised_targets", "t.set_priority_target(1,nil)", "combat/defense_vehicle", "what a turret shoots first is combat/defense_vehicle's (set_target_filter)"),
    ("gunner", "driver_is_gunner driving", "v.driver_is_gunner=true", "crew/vehicle_route", "who drives and who shoots from a seat is crew/vehicle_route's"),
    ("filters", "use_filters inserter_filter_mode inserter_stack_size_override set_filter", "entity.use_filters=true", "", "no engine sets filters yet: don't add another place"),
    ("chest-bar", "set_bar", "i.set_bar(2)", "", "no engine sets a chest's bar yet: don't add another place"),
    ("splitter", "splitter_output_priority", "built.splitter_output_priority=side", "", "no engine sets a splitter's side yet: don't add another place"),
    ("stacks", "count", "st.count=st.count-n", "core/inventory", "a stack's items are moved by core/inventory"),
    ("insert", "insert", "e.insert{name=item}", "", "no engine says what is put into a thing yet: don't add another place"),
    ("equipment", "put move", "grid.put{name=item}", "combat/defense_equipment", "what a grid holds is combat/defense_equipment's"),
    ("repair", "health drain_durability", "target.health=max", "combat/mend", "repairing by hand is combat/mend's"),
    ("capsules", "use_capsule", "stack.use_capsule{}", "combat/capsule", "capsules are thrown by combat/capsule"),
    ("schedule", "go_to_station add_record remove_record", "schedule.add_record{}", "crew/ship", "a platform's schedule is crew/ship's"),
    ("blueprints", "build_blueprint", "ref.build_blueprint{}", "job/blueprint_place", "a blueprint is put down by job/blueprint_place"),
    ("chunks", "request_to_generate_chunks force_generate_chunk_requests", "surface.request_to_generate_chunks(p,2)", "crew/chart", "making the map is crew/chart's"),
    ("map-tag", "add_chart_tag", "force.add_chart_tag(s,t)", "crew/marks", "map tags are crew/marks'"),
    ("pin", "add_pin", "player.add_pin{}", "crew/pins", "pins are crew/pins'"),
    ("surface", "create_surface", "planet.create_surface()", "job/kind_travel", "a planet's surface is made for a trip by job/kind_travel"),
    ("camera", "set_controller zoom take_screenshot", "player.zoom=1", "ui/director", "a player's view is ui/director's"),
    ("burner", "currently_burning remaining_burning_fuel", "c.burner.remaining_burning_fuel=s", "job/shut_in", "what burns in a burner is the game's; job/shut_in alone puts it back"),
    ("drill-target", "drop_target", "drill.drop_target=e", "core/proto", "where a drill drops is core/proto's"),
    ("spill", "spill_item_stack", "surface.spill_item_stack{}", "", "no engine says what is dropped on the ground yet: don't add another place"),
    ("facing", "direction", "placed.direction=d", "job/build_site", "which way a building faces is job/build_site's, as it puts it down"),
    ("paste", "copy_settings", "mine.copy_settings(ghost)", "job/build_site", "a lost part's settings are copied by job/build_site, as it is put back"),
    ("color", "color", "entity.color=c", "crew/engineer_body", "the engineer's colour is crew/engineer_body's"),
    ("ghost-tags", "tags", "ghost.tags=t", "knowledge/parts", "a ghost's tags are knowledge/parts'"),
    ("compat-props", "temperature time_to_live time_to_next_effect rocket_parts", "heater.temperature=HOT", "compat/*", "what another mod's entity holds is its pack's (compat/)"),
];

/// Names the mod's own tables have fields of too: seen on a name in `OBJECTS` alone.
const SHARED_ATTRS: &str = "active admin ammo amount anchor energy speed color count destructible direction distance drop_position enabled entity filters force from group health hidden inventory items label left_top level locked mode name opened paused pickup_position position products_finished quality radius records right_bottom selected size state surface surface_index tag tags target temperature text to value width height character sprite set_filter";
/// The same of functions.
const SHARED_CALLS: &str =
    "add clear destroy find get insert move put remove reset revive take reload";
/// What the mod calls a game object.
const OBJECTS: &str = "e entity ghost placed player stack slot st vehicle turret target machine surface force drill arm inserter heater pipe chest recipe tech technology silo pod inv inventory grid guns ammo";

/// Data-stage files write prototypes, not the game.
fn data_stage(file: &str) -> bool {
    file.ends_with("_data") || file == "data"
}

/// The attributes and methods of `game_writes.txt`.
static API: LazyLock<(HashSet<&'static str>, HashSet<&'static str>)> = LazyLock::new(|| {
    let text = include_str!("../../game_writes.txt");
    let of = |kind: &str| {
        text.lines()
            .filter_map(|l| l.strip_prefix(kind))
            .collect::<HashSet<_>>()
    };
    (of("attr "), of("call "))
});

/// What each file binds with `require` (or takes from a shared table): a call on one of them is the mod's own.
static MODULES: LazyLock<HashMap<String, HashSet<String>>> = LazyLock::new(|| {
    crate::size::scripts(&root())
        .unwrap_or_default()
        .into_iter()
        .map(|(file, text)| {
            let bound = crate::js_regex!(r"local (\w+) *= *(?:require\(|shared\.\w)")
                .captures_iter(&text)
                .map(|c| c[1].to_string())
                .collect();
            (file, bound)
        })
        .collect()
});

/// A write or call of the game's: its name and where in the (blanked) line it is.
#[derive(Debug, PartialEq)]
struct Site<'a> {
    name: &'a str,
    span: (usize, usize),
}

/// Whether what stands before a `.name` starts a statement that assigns: nothing, or other targets of the same `=`.
fn starts_statement(before: &str) -> bool {
    crate::js_regex!(r"(?:^|\bthen |\belse |\bdo |;) *(?:[\w.\[\]]+,)*$").is_match(before)
}

/// Every write or call of the API's on `line`, a line of `file` with its strings emptied.
fn sites<'a>(file: &str, line: &'a str) -> Vec<Site<'a>> {
    if data_stage(file) || !line.contains('.') {
        return vec![];
    }
    let (attrs, calls) = &*API;
    let modules = MODULES.get(file);
    let shared = |list: &str, name: &str| list.split(' ').any(|n| n == name);
    let object = |receiver: &str| OBJECTS.split(' ').any(|o| o == receiver);
    let mut out = vec![];
    for c in crate::js_regex!(r"\.(\w+)").captures_iter(line) {
        let (dot, end) = (
            c.get(0).map_or(0, |m| m.start()),
            c.get(0).map_or(0, |m| m.end()),
        );
        let name = c.get(1).map_or("", |m| m.as_str());
        // (What the name is on: `a`, `b` of `a.b`, or the `)` or `]` of a call or an index.)
        let before = &line[..dot];
        let word = before.len()
            - before
                .trim_end_matches(|c: char| c.is_alphanumeric() || c == '_')
                .len();
        let receiver = match word {
            0 if before.ends_with([')', ']']) => &before[before.len() - 1..],
            n => &before[before.len() - n..],
        };
        if receiver.is_empty() {
            continue;
        }
        let rest = &line[end..];
        let call = rest.starts_with('(') || rest.starts_with('{');
        let found = if call {
            calls.contains(name)
                && !["table", "string", "math", "coroutine", "M", "shared"].contains(&receiver)
                && !modules.is_some_and(|m| m.contains(receiver))
                && (!shared(SHARED_CALLS, name) || object(receiver))
        } else {
            let assigned = rest.starts_with('=') && !rest.starts_with("==")
                || rest.starts_with(',')
                    && crate::js_regex!(r"^(?:,[\w.\[\]]+)+=(?:[^=]|$)").is_match(rest)
                    && starts_statement(
                        before
                            .trim_end_matches(|c: char| c.is_alphanumeric() || "_.[]".contains(c)),
                    );
            attrs.contains(name)
                && assigned
                && match name {
                    // (A record of the mod's holds a count far more often than a stack does.)
                    "count" => ["stack", "slot", "st"].contains(&receiver),
                    _ => !shared(SHARED_ATTRS, name) || object(receiver),
                }
        };
        if found {
            out.push(Site {
                name,
                span: (dot, end + 1),
            });
        }
    }
    out
}

/// Whether a row of engines.rs or hands.rs sees what is at `span` of `line`.
pub(super) fn covered(line: &str, span: (usize, usize)) -> bool {
    static ENGINES: LazyLock<Vec<regex::Regex>> =
        LazyLock::new(|| super::engines::compiled(super::engines::ROWS));
    ENGINES.iter().chain([crate::hands::moves()]).any(|r| {
        r.find_iter(line)
            .any(|m| m.start() < span.1 && m.end() > span.0)
    })
}

fn row_of(name: &str) -> Option<&'static Row> {
    ROWS.iter().find(|r| r.1.split(' ').any(|n| n == name))
}

/// The writes of `line` no other rule covers: (name, its row).
fn uncovered<'a>(file: &str, line: &'a str) -> Vec<(&'a str, Option<&'static Row>)> {
    sites(file, line)
        .into_iter()
        .filter(|s| !covered(line, s.span))
        .map(|s| (s.name, row_of(s.name)))
        .collect()
}

fn blanked(line: &str) -> std::borrow::Cow<'_, str> {
    crate::js_regex!(r#""(?:\\.|[^"\\])*""#).replace_all(line, "\"\"")
}

fn hits(file: &str, line: &str) -> Vec<&'static str> {
    uncovered(file, &blanked(line))
        .into_iter()
        .filter_map(|(_, row)| row)
        .filter(|r| !super::engines::owns(r.3, file))
        .map(|r| r.0)
        .collect()
}

pub const RULE: Rule = Rule {
    name: "nothing changes the game without an engine",
    command: "changes",
    list: "rust/crates/xtask/changes.txt",
    of: Of::Mod,
    hits,
    ask: |what| super::engines::ask(ROWS, what),
};

/// Writes of the API's that no row has: refused, never listed.
fn without_a_row(files: &[(String, String)]) -> Vec<String> {
    let mut bad = BTreeMap::new();
    for (file, text) in files {
        for (n, line) in (1..).zip(crate::text_views::lua_lines(text)) {
            for (name, row) in uncovered(file, &blanked(&line)) {
                if row.is_none() {
                    bad.entry((file.clone(), n, name.to_string())).or_insert(());
                }
            }
        }
    }
    bad.into_keys()
        .map(|(file, n, name)| {
            format!(
                "mod/scripts/{file}.lua:{n}: `{name}` changes the game and no engine has it: give it one (a row in rust/crates/xtask/src/check/changes.rs, and what it asks there), and ask that"
            )
        })
        .collect()
}

pub fn check() -> R<()> {
    let files = crate::size::scripts(&root())?;
    let bad = without_a_row(&files);
    if !bad.is_empty() {
        return Err(format!(
            "{}: {} problem(s)\n  {}",
            RULE.name,
            bad.len(),
            bad.join("\n  ")
        ));
    }
    RULE.check()
        .map_err(|e| format!("{e}\n  (Not seen: {NOT_SEEN})"))
}

/// Said with every failure, and in the doc above.
const NOT_SEEN: &str = "a write through a key or a held function, two engines that each go through their own row and still contradict each other, and, for names the mod's tables use too, a game object under an unusual name";

#[cfg(test)]
mod tests {
    use super::*;

    fn told(file: &str, text: &str) -> Vec<&'static str> {
        hits(file, &crate::text_views::lua_lines(text)[0])
    }

    #[test]
    fn every_row_sees_its_sample_outside_its_engine_and_not_inside() {
        let mut names = std::collections::BTreeSet::new();
        for &(what, list, sample, engine, ask) in ROWS {
            assert!(!ask.is_empty(), "{what}");
            assert!(told("zz/x", sample).contains(&what), "{what}: {sample}");
            for name in list.split(' ') {
                assert!(names.insert(name), "{name}: two rows");
                let known = API.0.contains(name) || API.1.contains(name);
                assert!(known, "{what}: {name} is no write of the API");
            }
            if !engine.is_empty() {
                let inside = engine.replace('*', "_part");
                assert!(!told(&inside, sample).contains(&what), "{what}: {inside}");
            }
        }
    }

    #[test]
    fn a_write_of_nobodys_is_refused_and_what_only_reads_passes() {
        let refused = without_a_row(&[("zz/x".into(), "e.force=other".into())]);
        assert!(
            refused.len() == 1 && refused[0].contains("`force`"),
            "{refused:?}"
        );
        for line in [
            "if e.selected==target then end",
            "local n=e.get_item_count(x)",
            "job.health,job.progress=health,game.tick",
            "out[#out+1]={direction=b.direction,position=b.position}",
            "table.insert(list,x)",
            "rec.color=color",
            "M.selected=body.selected",
            "log(\"e.selected=x\")",
            "-- e.selected = x",
        ] {
            let text = crate::text_views::lua_lines(line)[0].clone();
            assert_eq!(uncovered("zz/x", &blanked(&text)), vec![], "{line}");
        }
        // (At the end of a chain, and as a second target of the same `=`.)
        assert_eq!(told("zz/x", "rec.entity.insert(x)"), ["insert"]);
        assert_eq!(told("zz/x", "a.b,e.selected=1,t"), ["mining"]);
    }

    #[test]
    fn what_another_row_covers_is_not_counted_twice() {
        for line in [
            "e.walking_state={walking=true,direction=d}",
            "e.shooting_state={state=s}",
            "e.mining_state={mining=true}",
            "a.swap_stack(b)",
        ] {
            assert_eq!(told("zz/x", line), Vec::<&str>::new(), "{line}");
        }
        assert_eq!(
            told("zz/x", "e.walking_state={walking=false}"),
            ["stop-walking"]
        );
    }
}

//! Every other question and action that has an engine (a part of `check`): a row each, counted outside the files that own it
//! against `engines.txt` (counted.rs). A row with no line there is locked: nobody but its owners does it. A new row is a line
//! of `ROWS`; its sample is what shows the pattern sees anything.
//!
//! A pattern with a `"` in it reads strings, the others don't. Not seen, by any row: a thing done through a local or a
//! function of another name, and what `NOT_ASKED` cuts. A question only one row can't see is said at the row.
//!
//! Covered elsewhere, so no row: searches of the world (searches.txt), what takes items or mines, "Take from the force's
//! production" and a hand set mining (hands.txt), writes of `storage` and of a job (writers.txt), `util.standing`, a goal's
//! status. Left out as mostly noise: reads of `rec.job` that don't gate (the row "free" counts the ones that do), of a technology's `researched`, of a machine's fuel slot
//! (`get_fuel_inventory`), of the walking and shooting states, `insert`, `set_filter`/`set_bar`, `game.players` (who is
//! there, not who may). Judged and left out, their lines all right for one reason: single reads of `held_order`, and of
//! `keep_busy` (their writes are kept.rs's), of `rec.owner` (only the owner may, asked of the record), of a fuel's value.
use crate::counted::{Of, Rule};
use crate::{R, server::root};
use std::sync::LazyLock;

/// (what, pattern, a line it catches, the owners under mod/scripts (`*`: a prefix), what is said of another file)
pub(super) type Row = (
    &'static str,
    &'static str,
    &'static str,
    &'static str,
    &'static str,
);

#[rustfmt::skip]
pub(super) const ROWS: &[Row] = &[
    // What the players and the map set.
    ("setting", r"\bsettings\.(?:global|startup|player|player_default)\b|\bget_player_settings\b", "local s=settings.global", "compat/* core/access auto/pollution crew/chart crew/roster job/jobs_walking job/base_supply net/bridge_ops tool/tools_cheat", "a map setting is read by the one file it is about: ask that"),
    ("set-access", r#"\["ai-engineer-(?:access|whitelist|blacklist)"\]"#, r#"s["ai-engineer-access"]"#, "core/access", "ask access.may_talk or access.may_use"),
    ("set-cheats", r#"\["ai-engineer-allow-cheats"\]"#, r#"s["ai-engineer-allow-cheats"]"#, "tool/tools_cheat", "whether cheats are allowed is tools_cheat's to say"),
    ("set-pollution", r#"\["ai-engineer-respect-pollution"\]"#, r#"s["ai-engineer-respect-pollution"]"#, "auto/pollution", "ask auto/pollution"),
    ("set-chart", r#"\["ai-engineer-chart-around-engineers"\]"#, r#"s["ai-engineer-chart-around-engineers"]"#, "crew/chart", "ask crew/chart"),
    ("set-limit", r#"\["ai-engineer-max-per-player"\]"#, r#"s["ai-engineer-max-per-player"]"#, "crew/roster", "ask roster.cap"),
    ("set-stuck", r#"\["ai-engineer-teleport-when-stuck"\]"#, r#"s["ai-engineer-teleport-when-stuck"]"#, "job/jobs_walking", "ask job/jobs_walking"),
    // An engineer's switches.
    ("kit-on", r"\.kit_on=[^=t]", "d.kit_on=false", "combat/defense_status", "the kit is turned off or set by what was asked in combat/defense_status alone"),
    ("stop-mark", r"\brec\.still\b", "rec.still=nil", "crew/stopped", "what a Stop holds is crew/stopped's: ask holds, or say hold, asked or let_go"),
    ("stay-in", r"\.stay_in=[^=n]", "rec.stay_in=v", "combat/vehicle", "that it stays in the vehicle is set by combat/vehicle alone"),
    ("hold-fire", r"\.hold_gun=[^=]", "job.hold_gun=true", "crew/engineer_reflex", "ask engineer.lock"),
    // The queue: what it is at and what waits.
    ("job-chain", r"\bjob=job\.(?:aside|aside_upkeep|then_job)\b|\brec\.job\.(?:aside|aside_upkeep|then_job)\b", "job=job.aside", "job/jobs* core/job_chain", "what waits under an engineer's job is walked by core/job_chain and written by job/jobs"),
    ("tasks", r"\bstorage\.tasks\b", "for _,q in pairs(storage.tasks)do", "job/tasks", "the task list is job/tasks'"),
    ("free", r"\b(?:starter|held_order) or (?:not )?rec\.(?:starter|held_order)\b|\brec\.job or rec\.(?:starter|held_order)\b|\bnot rec\.job(?:[^\w.]|$)|\bif rec\.job then return\b|\bfree_hands\b", "if rec.job or rec.starter then return end", "job/jobs* crew/crafts", "who gets a free engineer is jobs.may_break's to say (job/jobs_break.lua): ask it by name"),
    // Attacks and what is put up for them: one record a place, one engine (the hunt's own list is combat/sally's until it joins it).
    ("guard", r"\.attacks\b|\b(?:d|defense)\.repairs\b|\bstorage\.sally\b|\bp\.guards\b", "s.attacks={}", "combat/guards*", "what was attacked and who sees to it is combat/guards': ask it (its record is knowledge/guard_places)"),
    // Where an item is had: one choice, supply's. What still asks a chooser beside it goes a step at a time.
    ("where-from", r"\bsupply\.(?:plan|find|take_steps|stock|left|upto)\(|\b(?:base|base_supply)\.(?:find|available|chests_holding|holders|source_near|before_drills|far|going|worth|pads)\(|\b(?:allowed_chests|given_chests|given_machines|machines_with|take_from|starter_takes|in_stock|fetch_steps|stocked)\(|\bsupply_given\.(?:list|holdings)\(|\bchest_spare\.(?:counter|half)\(|\bchoice\.pick\(|\bown_sources\(", "supply.find(rec,item,q,n,o)", "job/supply* job/base_supply* job/jobs_own_stock job/jobs_chests job/chest_spare knowledge/supply_choice core/containers", "where an item is had is supply's to say: ask supply"),
    // "Not read yet" is never "none": who counts the base either waits for the look or says why it needn't (job/look).
    ("raw-count", r"\b(?:base|base_supply)\.available\(|\bstocked\(|\bto_hand\(|\bsupply\.stock\(", "local n=stocked(rec)", "job/base_supply*", "a count that says 0 while the base isn't read: ask supply.count (it refuses) or supply.so_far"),
    ("look-clock", r"\bbase_ready\(|\bbase_supply\.ready\(|\bLOOK_TICKS\b|\bSUPPLY_SCAN_TICKS\b", "if base_supply.ready(rec) then", "job/base_supply*", "how long a look is waited for is supply.look_over's to say"),
    ("count", r"\bsupply\.(?:count|take_steps)\(|\b(?:kit|M)\.at_hand\(|\bfetch_steps\(", "supply.count(rec,o)", "job/base_supply*", "refused while the base isn't read: give the line its reason, `door <tool>`, `pass` or `part`"),
    ("so-far", r"\.so_far\(|\bpart\s*=\s*true\b", "local some=supply.so_far(rec,o)", "job/base_supply*", "it goes on with what shows so far: give the line why it may not wait"),
    ("stock-key", r#"\b(?:item_key|key_item)\b|\bquality(?:\.name)? ?\.\. ?"/"|"/" ?\.\. ?(?:\w+\.)*quality\b|[:.](?:match|find)\("[^"]*/\(\.[+*]\)"#, r#"k=name.."/"..quality"#, "job/base_supply*", "the stock's \"item/quality\" key stays inside base_supply: take `item` and `quality` from what it gives"),
    ("supply-table", r#""scripts\.job\.supply_decide"|\bsupply(?:_decide)?\.ROWS\b"#, "local row=supply.ROWS.order", "job/supply* job/base_supply_view", "who takes from where is supply's table: ask supply"),
    // A trip that feeds machines: the round's. What makes such a list beside it is counted, and may only shrink.
    ("feed-trip", r#"\baction\s*=\s*"insert""#, r#"{action="insert",item=i}"#, "auto/autopilot_actions", "a list of machines to feed is walked by the round (auto/autopilot_actions.round): give it the visits"),
    // The body.
    ("walking", r"\.walking_state=[^=]", "e.walking_state={walking=true}", "crew/motion", "how a body moves is written by crew/motion: ask motion.step, job/jobs_walking for a walk, engineer.halt to stop"),
    ("steps", r"\bmotion\.(?:step|along)\(", "motion.step(rec,d)", "job/jobs_walking job/shut_in combat/clear_* combat/defense_reaction crew/engineer_body", "a walk is asked of job/jobs_walking (engineer.halt stops): only a fight or a box it can't path out of steps by itself"),
    ("shooting", r"\.shooting_state=[^=]", "e.shooting_state={state=s}", "crew/engineer_reflex", "the trigger has one writer: ask engineer.aim"),
    ("gun-in-hand", r"\.selected_gun_index=[^=]", "e.selected_gun_index=i", "crew/engineer_reflex", "the gun in hand has one writer: ask engineer.aim"),
    ("gun-slot", r"\bmove_items\([^\n]*\b(?:character_ammo|character_guns)\b", "util.move_items(m,e.get_inventory(defines.inventory.character_ammo),a)", "combat/wear", "what is loaded in a gun has one hand: a fight tells it what it holds (kit.hold)"),
    // (A "nearest" loop written by hand isn't seen: rows siege_off and hunt are held by defense/whofires.)
    ("target", r"\bthreat\.priority\(|\barms_line\.(?:blocked|first_hit)\(", "threat.priority(list,p)", "crew/shot", "what is fired at is crew/shot's: ask shot.choose"),
    ("blast", r"\b(?:own_near|blast_hit|unload_unsafe)\(", "arms.own_near(e,at,r)", "crew/shot knowledge/arms*", "may a blast fire here is one rule: ask shot.clear_to_fire (aim_may_fire for a vehicle's own aim)"),
    ("gear-choice", r"\barms\.(?:pick|supply|craftable|makeable|in_chests|gun_value|crowd_value)[({]", "arms.pick{cats=c}", "combat/gear* knowledge/arms", "which gun and which ammo is GEAR's to say: ask combat/gear"),
    ("feed-table", r"\bfeed_decide\b", "require(x.feed_decide)", "job/feed*", "the working-out is asked through job/feed alone"),
    // Which fuel a burner is given: FEED's. What a plan counts on and a vehicle's own choice are counted.
    ("fuel-choice", r"\b(?:best_fuel|held_fuel|carried_fuel)\(|\breach\.fuels\(", "reach.held_fuel(burner,e)", "job/feed*", "which fuel a machine gets is FEED's to say: ask feed.choose or feed.wants"),
    ("gear-table", r"\bgear_decide\b", "require(x.gear_decide)", "combat/gear*", "the working-out is asked through combat/gear alone"),
    ("turret-ammo", r"\bfeed_turret\([^)]", "util.feed_turret(e,inv,a,n)", "combat/defense_upkeep", "a turret is loaded by the upkeep: tell it the turret, the rounds and the number (defense.load_turret)"),
    ("teleport", r"[.:]teleport\(", "e.teleport(spot)", "job/jobs_walking", "moving without walking is job/jobs_walking's"),
    ("driving", r"\.(?:riding_state|autopilot_destination)=[^=]|[.:]add_autopilot_destination\b", "v.riding_state={}", "crew/motion", "how a vehicle moves is written by crew/motion: ask motion.pedals, stop, stopped, send or keep"),
    ("seat", r"[.:](?:set_driver|set_passenger)\b", "v.set_driver(nil)", "crew/vehicle_route", "who sits where is crew/vehicle_route's: ask route.seat, or engineer.leave_vehicle"),
    ("evade", r#"\bkind="evade""#, r#"{kind="evade"}"#, "combat/defense_reaction", "getting out of a fight is the reaction's to start: ask it (defense.look, defense.fall_back)"),
    ("refuge", r"\bsafe_spot\(|\brefuge\((?:rec|e)\b", "job.safe=safe_spot(rec)", "knowledge/refuge", "where to run from what is on the engineer is knowledge/refuge's to say: ask refuge.of"),
    ("path", r"\brequest_path\b", "s.request_path{}", "crew/motion", "a path is asked by crew/motion (motion.ask), for job/jobs_walking's walks and crew/vehicle_route's drives"),
    ("walk-no", r#"\b(?:refused_by_gun|guns_refused)\b|[:.](?:find|match)\([^\n]*["'][^\n]*(?:reaches (?:that place|the way)|too dangerous for|too close to build|No path to|couldn't walk)"#, r#"why:find("reaches the way",1,true)"#, "job/jobs_walking", "why a walk was refused is in its no (util.walk_no, job.no): read its code, never its words"),
    // Building and taking down.
    ("ground", r"\bgeometry\.in_the_way\(|\bgoals\.reservation\(", "goals.reservation(rec,s,box)", "job/ground", "what keeps a building from a spot is GROUND's to say: ask ground.at"),
    ("put-down", r"\bshut_in\.stand\(|\bnext_in_the_way\(|\bbuild_site\.place\(", "shut_in.stand(e,box)", "job/put_down", "who walks to a spot, clears it, steps out of the way and builds is job/put_down: hand it the part. build_site.place puts up at once, within reach, for what has no time for that"),
    // (Not seen: a plan's parts got by get_items or gather beside the stage, whose lists look like any other.)
    ("stage", r"=\s*(?:\w+\.)*clear_way\(", "s=f.clear_way(rec,s,p)", "auto/autopilot_place", "a plan's trip (cleared, got, placed) is the stage's: ask h.stage"),
    ("create", r"\bcreate_entity\b", "s.create_entity{}", "job/build_site", "a building is put down by job/build_site, with every hook a player's build has"),
    ("can-place", r"\bcan_place_entity\b", "s.can_place_entity{}", "core/util", "ask util.can_build"),
    ("set-recipe", r"[.:]set_recipe\b", "m.set_recipe(r)", "core/proto core/smelter", "set a recipe through core/proto's set_recipe"),
    ("revive", r"[.:]revive\b", "g.revive{}", "job/build_site", "a ghost is built on by the hand: ask build_site.revive"),
    ("destroy", r"[.:]destroy\b", "e.destroy()", "ui/*", "destroying takes from the world what nobody gets back: say what it is"),
    ("orders", r"\b(?:order_deconstruction|order_upgrade|cancel_deconstruction|cancel_upgrade|deconstruct_area|upgrade_area|cancel_deconstruct_area)\b", "t.order_deconstruction(f)", "tool/tools_deconstruct", "marking for the robots is tool/tools_deconstruct's"),
    ("machine-off", r"\.(?:disabled_by_script|custom_status)=[^=]", "e.disabled_by_script=true", "production/machine_off", "whether a machine is off is production/machine_off's to decide: ask its hold, and free when your reason is over"),
    ("flags", r"\.(?:minable|operable|destructible|rotatable)=[^=]", "e.minable=false", "", "locking an entity: say who unlocks it"),
    ("damage", r"[.:](?:damage|die)\(", "e.die()", "", "nothing harms an entity by script"),
    ("fluid", r"\b(?:insert_fluid|remove_fluid|clear_fluid_inside|set_fluid)\b", "e.insert_fluid(f)", "", "nothing makes or voids fluid by script"),
    ("platform", r"\b(?:launch_rocket|create_space_platform|create_cargo_pod|apply_starter_pack)\b|\.cargo_pod_destination=[^=]", "silo.launch_rocket()", "job/kind_travel crew/ship", "space travel is job/kind_travel's and crew/ship's"),
    ("chart", r"[.:](?:chart|rechart|chart_all|unchart_chunk)\(", "f.chart(s,a)", "crew/chart", "revealing the map is crew/chart's"),
    // Crafting and research.
    ("crafting", r"\.crafting_queue\b|\b(?:begin_crafting|cancel_crafting)\b", "e.begin_crafting{}", "crew/crafts", "hand-crafting has one queue: crew/crafts"),
    ("research", r"\b(?:add_research|research_queue|cancel_current_research)\b|\.current_research=[^=]", "f.add_research(t)", "production/research_own", "the research queue is production/research_own's"),
    ("researched", r"\.researched=[^=]|\bresearch_all_technologies\b", "tech.researched=true", "crew/triggers", "a technology is given by its trigger alone (crew/triggers)"),
    // Power and robots.
    ("powered", r"\belectric_network_id\b", "p.electric_network_id", "knowledge/poles", "which network it is: ask knowledge/poles"),
    ("robots", r"\blogistic_network\b|\bfind_(?:closest_)?logistic_network", "s.find_logistic_networks_by_construction_area(p,f)", "job/jobs_ghost_rules", "what robots do without it is job/jobs_ghost_rules'"),
    // Recipes and fuel. (An item's recipe is seen only where the key says item: `name` and `x.name` are a recipe's here.)
    ("item-recipe", r"force\.recipes\[(?:(?:\w+_)?item(?:_name)?|[\w.]+\.item)\]", "force.recipes[item]", "core/handcraft", "an item's recipe need not bear its name: ask handcraft.item_recipe or enabled_for"),
    ("first-product", r"\bproducts\[1\]|\bmain_product\b", "r.products[1]", "core/handcraft core/proto", "what a recipe makes is not its first product: ask core/handcraft"),
    ("fuel-kind", r"\.fuel_category\b|\bfuel_categories\[", "b.fuel_categories[c]", "core/proto knowledge/reach*", "whether a burner takes it: ask reach.burns or core/proto"),
    ("coal", r#""coal"|\bitem\.coal\b"#, r#"item="coal""#, "auto/autopilot* auto/pollution knowledge/fuel knowledge/power knowledge/sources core/proto production/goals_capabilities", "coal isn't every world's fuel: ask goals.burner_fuel or goals.carried_fuel"),
    // Whose it is, who may ask, who is an enemy.
    ("last-user", r"\bmay_use\([\w.]+,[\w.]*\.last_user\b", "util.may_use(rec,e.last_user)", "core/access", "may it work this building: ask access.may_work"),
    ("admin", r"\.admin\b", "if player.admin then", "core/access", "who may is core/access's"),
    ("enemy", r"\b(?:is_enemy|is_friend|get_friend|set_friend|get_cease_fire|set_cease_fire)\b", "f.is_enemy(g)", "core/enemies", "who is an enemy: ask core/enemies"),
    // Words, and the game around the mod.
    ("print", r#"[\w\]][.:]print\(""#, r#"p.print("x")"#, "events/* ui/*", "a player is told localised text, or by util.say"),
    ("events", r"\bscript\.on_(?:event|nth_tick|init|load|configuration_changed)\b|\bcommands\.add_command\b|\bremote\.add_interface\b", "script.on_nth_tick(60,f)", "core/guard", "register through core/guard, which catches what a handler raises"),
    ("mods", r"\bscript\.active_mods\b", "if script.active_mods[n]then", "compat/*", "what another mod changes is its pack's (compat/)"),
];

/// Cut before a line is read: a command's answer to the console, and the engines' own names for a recipe's setting and a ghost's building.
const NOT_ASKED: &str =
    r"\brcon\.print\(|\b(?:core_proto|proto)\.set_recipe\b|\bbuild_site\.revive\b";

pub(super) fn owns(owners: &str, file: &str) -> bool {
    owners
        .split_whitespace()
        .any(|o| match o.strip_suffix('*') {
            Some(start) => file.starts_with(start),
            None => file == o,
        })
}

pub(super) fn compiled(rows: &[Row]) -> Vec<regex::Regex> {
    rows.iter()
        .map(|r| regex::Regex::new(r.1).expect("a valid pattern"))
        .collect()
}

/// The `what` of every hit of a row on `line`, a line of a file the row's owners don't include.
pub(super) fn seen(
    rows: &[Row],
    patterns: &[regex::Regex],
    file: &str,
    line: &str,
) -> Vec<&'static str> {
    let code = crate::js_regex!(r#""(?:\\.|[^"\\])*""#).replace_all(line, "\"\"");
    let mut out = vec![];
    for (&(what, pattern, _, owners, _), found) in rows.iter().zip(patterns) {
        if !owns(owners, file) {
            let text = if pattern.contains('"') { line } else { &code };
            out.extend(found.find_iter(text).map(|_| what));
        }
    }
    out
}

pub(super) fn ask(rows: &[Row], what: &str) -> &'static str {
    rows.iter().find(|r| r.0 == what).map_or("", |r| r.4)
}

/// An owner that no file answers to (renamed or gone): its row would count the new one.
fn gone(rows: &[Row], files: &[(String, String)]) -> Vec<String> {
    rows.iter()
        .flat_map(|r| r.3.split_whitespace().map(move |o| (r.0, o)))
        .filter(|(_, o)| !files.iter().any(|(f, _)| owns(o, f)))
        .map(|(what, o)| format!("row {what}: no file answers to its owner {o}"))
        .collect()
}

/// A table's `check`: its owners are all there, then its count.
pub(super) fn check_table(rule: &Rule, rows: &[Row]) -> R<()> {
    let gone = gone(rows, &rule.of.files(&root())?);
    if !gone.is_empty() {
        return Err(format!("{}:\n  {}", rule.name, gone.join("\n  ")));
    }
    rule.check()
}

fn hits(file: &str, line: &str) -> Vec<&'static str> {
    static PATTERNS: LazyLock<Vec<regex::Regex>> = LazyLock::new(|| compiled(ROWS));
    let line = crate::js_regex!(NOT_ASKED).replace_all(line, "");
    seen(ROWS, &PATTERNS, file, &line)
}

pub const RULE: Rule = Rule {
    name: "what has an engine is asked of it",
    command: "engines",
    list: "rust/crates/xtask/engines.txt",
    of: Of::Mod,
    hits,
    ask: |what| ask(ROWS, what),
};

pub fn check() -> R<()> {
    check_table(&RULE, ROWS)
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    /// Each row has its own name, sees its sample in a file of nobody's and not in an owner's.
    pub fn every_row_sees_its_sample(rows: &[Row], counted: fn(&str, &str) -> Vec<&'static str>) {
        let mut names = std::collections::BTreeSet::new();
        for &(what, _, sample, owners, ask) in rows {
            assert!(names.insert(what), "{what}: two rows");
            assert!(
                what.chars().all(|c| c.is_ascii_lowercase() || c == '-'),
                "{what}: not a name a list line can hold"
            );
            assert!(!ask.is_empty(), "{what}: nothing to ask instead");
            assert!(counted("zz/x", sample).contains(&what), "{what}: {sample}");
            for owner in owners.split_whitespace() {
                let file = owner.replace('*', "_part");
                assert!(!counted(&file, sample).contains(&what), "{what}: {file}");
            }
        }
    }

    fn counted(file: &str, line: &str) -> Vec<&'static str> {
        hits(file, &crate::text_views::lua_lines(line)[0])
    }

    #[test]
    fn every_row_sees_its_sample_outside_its_owners_and_not_inside() {
        every_row_sees_its_sample(ROWS, counted);
    }

    #[test]
    fn comments_strings_and_the_engines_own_names_are_not_counted() {
        for line in [
            "-- e.walking_state = {walking = false}",
            "log(\"e.walking_state = x\")",
            "if e.walking_state == nil then",
            "rcon.print(\"done\")",
            "core_proto.set_recipe(target, recipe)",
            "local r = e.force.recipes[name]",
        ] {
            assert_eq!(counted("zz/x", line), Vec::<&str>::new(), "{line}");
        }
        assert_eq!(
            counted(
                "zz/x",
                "a.walking_state = {walking = true} c.walking_state = {walking = true}"
            ),
            ["walking", "walking"]
        );
        assert_eq!(
            counted("zz/x", "e.walking_state = {walking = false}"),
            ["walking"]
        );
        for key in ["item", "item_name", "ore_item", "step.item"] {
            let line = format!("force.recipes[{key}]");
            assert_eq!(counted("zz/x", &line), ["item-recipe"], "{line}");
        }
        assert_eq!(
            counted("zz/x", "s[\"ai-engineer-whitelist\"]"),
            ["set-access"]
        );
    }

    #[test]
    fn a_count_s_reason_names_what_keeps_it_from_an_unread_base() {
        let read = |p: &str| std::fs::read_to_string(root().join(p)).expect("a file of the tree");
        let door = read("mod/scripts/combat/door.lua");
        for line in read(RULE.list).lines() {
            let Some((head, why)) = line.split_once(": ") else {
                continue;
            };
            let mut words = head.split(' ').skip(1);
            if words.next() != Some("count") {
                continue;
            }
            let file = read(&format!(
                "mod/scripts/{}.lua",
                words.next().expect("a file")
            ));
            let held = if let Some(tool) = why.strip_prefix("door ") {
                let tool = tool.split([':', ' ']).next().expect("a tool");
                door.contains(&format!("  {tool} = function("))
            } else if why.starts_with("pass") {
                file.contains("supply.look_over(")
            } else {
                why.starts_with("part") && file.contains("part = true")
            };
            assert!(held, "{line}");
        }
    }

    #[test]
    fn an_owner_that_is_gone_is_told() {
        let files = |f: &str| vec![(f.to_string(), String::new())];
        assert!(!gone(ROWS, &files("job/jobs_walking")).is_empty());
        let all: Vec<_> = ROWS
            .iter()
            .flat_map(|r| r.3.split_whitespace())
            .map(|o| (o.replace('*', ""), String::new()))
            .collect();
        assert_eq!(gone(ROWS, &all), Vec::<String>::new());
    }
}

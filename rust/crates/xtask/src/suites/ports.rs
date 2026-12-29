//! The ports the suites ask for, in one place. A port is where the server's search for a free one starts (`StartOptions::port`; a taken port
//! moves it on), so suites that could run at the same time keep to their own range and the same number in two suites is only a clash when
//! they run together. Defense cases each have their own, as do the planet and outpost suites.

pub const GOALS: u16 = 34420;
pub const WEAR_ENDS: u16 = 34426;
pub const BASE_LABS: u16 = 34422;
pub const FAR_STOCK: u16 = 34424;
pub const IMPORTS: u16 = 34423;
pub const BUS: u16 = 34430;
pub const AUDIT: u16 = 34428;
pub const POLLUTION: u16 = 34430;
pub const BUS_TURNED: u16 = 34432;
pub const BUS_PACK: u16 = 34542;
pub const SMELTER: u16 = 34434;
pub const LAYOUT_DIR: u16 = 34436;
pub const GROW: u16 = 34438;
pub const CORPSE: u16 = 34440;
pub const ROUTE: u16 = 34440;
pub const DEFENSE_BODY: u16 = 34442;
pub const DEFENSE_LIGNUMIS: u16 = 34444;
pub const DEFENSE_LOADOUT: u16 = 34446;
pub const LINES_RACE: u16 = 34446;
pub const COMBAT_DUMP: u16 = 34448;
pub const DEFENSE_CLEAR: u16 = 34448;
pub const DEFENSE_GLEBA: u16 = 34449;
pub const DEFENSE_THREAT: u16 = 34450;
pub const DIAG_2: u16 = 34450;
pub const STASH: u16 = 34450;
pub const DEFENSE_COMBAT: u16 = 34451;
pub const DEFENSE_CAPSULES: u16 = 34452;
pub const DEFENSE_FIGHTS: u16 = 34453;
pub const DEFENSE_MIXED: u16 = 34454;
pub const DEFENSE_AIM: u16 = 34455;
pub const DEFENSE_GRENADES: u16 = 34456;
pub const DIAG: u16 = 34456;
pub const DEFENSE_DISCHARGE: u16 = 34457;
pub const DEFENSE_ARMCHESTS: u16 = 34458;
pub const DIAG_3: u16 = 34458;
pub const DEFENSE_ROAMERS: u16 = 34459;
pub const DEFENSE_PRIORITY: u16 = 34460;
pub const DIAG_4: u16 = 34460;
pub const ORDER: u16 = 34460;
pub const TASKS: u16 = 34460;
pub const DEFENSE_RESEARCH: u16 = 34461;
pub const DEFENSE_OUTMATCHED: u16 = 34462;
pub const DIAG_5: u16 = 34462;
pub const DIAG_6: u16 = 34464;
pub const DEFENSE_BASEDRIVE: u16 = 34463;
pub const DEFENSE_TARGET: u16 = 34464;
pub const DEFENSE_LAYERS: u16 = 34465;
pub const DEFENSE_SIEGE: u16 = 34466;
pub const DEFENSE_CHOICE: u16 = 34467;
pub const DEFENSE_ATOMIC: u16 = 34468;
pub const DEFENSE_GRIDKEEP: u16 = 34469;
pub const DEFENSE_RELOAD: u16 = 34470;
pub const MEMORY: u16 = 34470;
pub const DEFENSE_LAYERS_GUN: u16 = 34471;
pub const DEFENSE_SPACING: u16 = 34472;
pub const MEMORY_2: u16 = 34472;
pub const DEFENSE_COMBATFIX: u16 = 34473;
pub const DEFENSE_C79: u16 = 34474;
pub const DEFENSE_GUARD: u16 = 34476;
pub const DEFENSE_MENDS: u16 = 34565;
pub const DEFENSE_BYSTANDERS: u16 = 34567;
pub const DEFENSE_FLEE: u16 = 34568;
pub const DEFENSE_PERF: u16 = 34475;
pub const DEFENSE_PERFCHART: u16 = 34476;
pub const DEFENSE_SLOTS: u16 = 34477;
pub const DEFENSE_DAMAGESCOPE: u16 = 34478;
pub const DEFENSE_KEEPWAIT: u16 = 34479;
pub const DEFENSE_AUDIT: u16 = 34702;
pub const DEFENSE_BYNAME: u16 = 34704;
pub const DEFENSE_REMOTE: u16 = 34700;
pub const MIGRATION: u16 = 34480;
pub const MIGRATION_2: u16 = 34482;
pub const MIGRATION_3: u16 = 34484;
pub const ENGINEER_IDS: u16 = 34486;
pub const ENGINEER_IDS_2: u16 = 34488;
pub const LINES: u16 = 34490;
pub const MODAPI: u16 = 34490;
pub const MULTI_ENGINEER: u16 = 34490;
pub const STARTUP: u16 = 34490;
pub const MULTI_ENGINEER_2: u16 = 34492;
pub const RELOAD: u16 = 34492;
pub const RELOAD_2: u16 = 34494;
pub const EVAL: u16 = 34500;
pub const PLANETS: u16 = 34500;
pub const PLANET_GOALS: u16 = 34500;
pub const ROSTER: u16 = 34500;
pub const ROSTER_STRIPPED: u16 = 34504;
pub const MODELS: u16 = 34510;
pub const OUTPOSTS: u16 = 34600;
pub const OUTPOSTS_2: u16 = 34620;
pub const FLUID_LINES: u16 = 34640;
pub const COLD: u16 = 34660;
pub const PLANNER: u16 = 34660;
pub const PLANNER_2: u16 = 34670;
pub const PLANNER_3: u16 = 34671;
pub const TRAVEL: u16 = 34482;
pub const TRAVEL_2: u16 = 34484;
pub const BUS_TAP: u16 = 34524;
pub const BLOCK_FACTS: u16 = 34527;
pub const BLOCK_CHECK: u16 = 34529;
pub const BLOCK_GREEN: u16 = 34531;
pub const BLOCK_OWNER: u16 = 34533;
pub const BLOCK_BUILD: u16 = 34535;
pub const BLOCK_BUS: u16 = 34539;
pub const IMPROVE: u16 = 34537;
pub const BUS_PROOF: u16 = 34541;
pub const PARTS: u16 = 34543;
pub const PARTS_2: u16 = 34545;
pub const PLAYERS: u16 = 34553;
pub const TRAVEL_FLIGHT: u16 = 34486;
pub const JOIN: u16 = 34488;
pub const JOIN_2: u16 = 34490;
pub const SEARCH: u16 = 34492;
pub const TWO_PLANETS: u16 = 34547;
pub const TWO_PLANETS_2: u16 = 34549;
pub const KEEP_FED: u16 = 34551;
pub const BELTS: u16 = 34553;
pub const PLAN_ALL: u16 = 34555;
pub const WHERE_IS_IT: u16 = 34557;
pub const OBTAIN: u16 = 34559;
pub const GEAR: u16 = 34561;
pub const FEED: u16 = 34563;
pub const BUILDING: u16 = 34569;

#[cfg(test)]
mod tests {
    /// Every entry of the table starts a search inside the range the server hands out (from 34398; the free-port search of the
    /// lifecycle test uses 36100 and up).
    #[test]
    fn ports_are_in_the_suite_range() {
        let mut n = 0;
        for line in include_str!("ports.rs").lines() {
            if let Some(rest) = line.strip_prefix("pub const ") {
                let v: u16 = rest
                    .rsplit(" = ")
                    .next()
                    .unwrap()
                    .trim_end_matches(';')
                    .parse()
                    .unwrap();
                assert!((34398..36100).contains(&v), "{line}");
                n += 1;
            }
        }
        assert!(n > 50, "{n}");
    }
}

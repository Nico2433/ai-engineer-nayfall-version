//! At a chest for something it needs the engineer fills up with that raw material: a working stock, out of half of what lies there.
use super::super::util::wait_ticks;
use crate::server::Server;
use crate::{R, check, check_eq};
use serde_json::{Value, json};

/// A clean field and `put`, `fed(x, y, item, n)`: a chest an inserter fills off a belt.
pub(super) const FIELD: &str = concat!(
    "__ai-engineer-nayfall__ settings.global['ai-engineer-use-force-production']={value=true} ",
    "local s=game.surfaces[1] local f=game.forces.player local rec=storage.engineers[0] local e=rec.entity ",
    "for _,g in ipairs(mod('goals').list(rec.id)) do if g.status~='CANCELLED' then mod('goals').cancel(rec.id,g) end end ",
    "for _,x in pairs(s.find_entities_filtered{area={{-700,-100},{200,100}}}) do if x.type~='character' then x.destroy() end end ",
    "rec.memory=nil rec.job=nil rec.crafts=nil rec.starter=nil rec.given_view=nil rec.own_view=nil rec.auto=nil storage.base_supply=nil storage.find_index=nil storage.pads=nil storage.standing=nil storage.keep_busy={} ",
    "storage.sources_seen=nil storage.events={} e.clear_items_inside() e.teleport({0,0}) ",
    "local function put(name,x,y,dir) local b=s.create_entity{name=name,position={x,y},direction=dir,force=f} assert(b,name) return b end ",
    "local function fed(x,y,item,n) put('transport-belt',x-2,y) put('burner-inserter',x-1,y,defines.direction.west) ",
    "local c=put('steel-chest',x,y) c.insert{name=item,count=n} return c end ",
);

// (Beside each chest in turn, `need` plates wanted: how many a visit brings, and with what in the pack or around.)
const VISITS: &str = concat!(
    "local B=mod('base_supply') local function visit(item,lies,need,before) e.clear_items_inside() local c=fed(4.5,10.5,item,lies) ",
    "local foe=before and before() local got=B.withdraw(rec,{entity=c,unit=c.unit_number,kind='chest'},item,'normal',need) if foe then foe.destroy() end ",
    "for _,x in pairs(s.find_entities_filtered{position={3.5,10.5},radius=1.6,force=f}) do if x.type~='character' then x.destroy() end end return got and got.taken end ",
    "local o={} o.plenty=visit('iron-plate',2000,4) o.scarce=visit('iron-plate',45,4) o.more=visit('iron-plate',2000,300) ",
    "o.part=visit('electronic-circuit',2000,4) ",
    "o.held=visit('iron-plate',2000,4,function() e.insert{name='iron-plate',count=199} end) ",
    "o.full=visit('iron-plate',2000,4,function() local m=e.get_main_inventory() for i=1,#m-6 do m[i].set_stack{name='wood',count=100} end end) ",
    "o.enemy=visit('iron-plate',2000,4,function() return s.create_entity{name='small-worm-turret',position={30.5,10.5},force='enemy'} end) ",
    "o.hit=visit('iron-plate',2000,4,function() rec.defense=rec.defense or {} rec.defense.hit={tick=game.tick} end) rec.defense.hit=nil ",
    "local W=mod('working_stock') o.raw={} for n in pairs(prototypes.item) do if W.raw(n) then o.raw[#o.raw+1]=n end end table.sort(o.raw) ",
    "rcon.print(helpers.table_to_json(o))",
);

// (A chest it was given to build from, `FEEDS` beside it an inserter into a machine that uses the plates.)
const GIVEN: &str = concat!(
    "local c=put('steel-chest',20.5,0.5) c.insert{name='iron-plate',count=2000} mod('memory').designate(rec,c,'build') ",
    "if FEEDS then put('burner-inserter',21.5,0.5,defines.direction.west) local m=put('assembling-machine-1',23.5,0.5) m.set_recipe('iron-gear-wheel') end rcon.print(1)",
);

/// (Item, how many stay on it, whether storage puts the rest away.) An ore only machines take: none; a fuel out of a patch: four
/// stacks; what hands craft with, or a tree gives: two. What no patch or tree gives, a plate or holmium ore, storage leaves alone.
const KEPT: [(&str, u64, bool); 9] = [
    ("iron-ore", 0, true),
    ("copper-ore", 0, true),
    ("uranium-ore", 0, true),
    ("coal", 200, true),
    ("stone", 100, true),
    ("wood", 200, true),
    ("iron-plate", 200, false),
    ("steel-plate", 200, false),
    ("stone-brick", 200, false),
];
const KEPT_SPACE_AGE: [(&str, u64, bool); 4] = [
    ("calcite", 100, true),
    ("tungsten-ore", 0, true),
    ("scrap", 100, true),
    ("holmium-ore", 100, false),
];

/// How many of each stay on it, by its prototype alone; storage puts away exactly what is past that.
async fn kept(server: &Server) -> R<()> {
    let mut table = KEPT.to_vec();
    if std::env::var("TEST_SPACE_AGE").is_ok_and(|v| v == "1") {
        table.extend(KEPT_SPACE_AGE);
    }
    let mut wrong = Vec::new();
    let fluid = server
        .lua("__ai-engineer-nayfall__ rcon.print(tostring(mod('working_stock').raw('water')))")
        .await?;
    if fluid.trim() != "false" {
        wrong.push(format!("water is no raw material: {fluid}"));
    }
    for (item, keep, stored) in table {
        let seen = server
            .lua_json(&format!(
                "{FIELD}local n=e.insert{{name='{item}',count=900}} local spare=mod('stash').spare(rec) e.clear_items_inside() \
                 rcon.print(helpers.table_to_json({{keep=mod('working_stock').keep('{item}'),spare=spare[1] and n-spare[1][2] or -1,kinds=#spare}}))"
            ))
            .await?;
        println!("kept, {item}: {seen}");
        let left = if stored { json!(keep) } else { json!(-1) };
        if seen["keep"] != json!(keep) || seen["spare"] != left {
            wrong.push(format!("{item}: {seen}, not {keep}, stored {stored}"));
        }
    }
    check!(
        "far-stock/working",
        wrong.is_empty(),
        "what stays on it, by the prototypes: {wrong:?}"
    );
    Ok(())
}

async fn craft_gears(server: &Server, setup: &str) -> R<(u64, u64)> {
    let game = server.game("test-app");
    super::halt(server).await?;
    server.lua(&format!("{FIELD}{setup}")).await?;
    wait_ticks(server, 120).await?;
    let mut held = Value::Null;
    let mut first = 0;
    for turn in 0..2 {
        game.tool_ok("craft", json!({"recipe":"iron-gear-wheel","count":2}))
            .await?;
        for _ in 0..20 {
            wait_ticks(server, 120).await?;
            held = server.lua_json("__ai-engineer-nayfall__ local e=storage.engineers[0].entity rcon.print(helpers.table_to_json({gears=e.get_item_count('iron-gear-wheel'),left=game.surfaces[1].find_entity('steel-chest',{20.5,0.5}).get_item_count('iron-plate')}))").await?;
            if held["gears"].as_u64() >= Some(2 * (turn + 1)) {
                break;
            }
        }
        check_eq!(
            "far-stock/working",
            held["gears"],
            json!(2 * (turn + 1)),
            "the gears are made"
        );
        if turn == 0 {
            first = held["left"].as_u64().unwrap_or(0);
        }
    }
    Ok((first, held["left"].as_u64().unwrap_or(0)))
}

pub(super) async fn cases(server: &Server) -> R<()> {
    let got = server.lua_json(&format!("{FIELD}{VISITS}")).await?;
    println!("working stock: {got}");
    let raw = got["raw"].as_array().cloned().unwrap_or_default();
    for item in ["iron-plate", "copper-plate", "steel-plate", "coal", "stone"] {
        check!(
            "far-stock/working",
            raw.contains(&json!(item)),
            "{item} is a raw material by its prototype: {raw:?}"
        );
    }
    check!(
        "far-stock/working",
        [
            "electronic-circuit",
            "iron-gear-wheel",
            "copper-cable",
            "spoilage"
        ]
        .iter()
        .all(|i| !raw.contains(&json!(i)))
            && raw.len() < 12,
        "few are: {raw:?}"
    );
    for (what, want) in [
        ("plenty", 100),
        ("scarce", 20),
        ("more", 300),
        ("part", 4),
        ("held", 4),
        ("full", 4),
        ("enemy", 4),
        ("hit", 4),
    ] {
        check_eq!(
            "far-stock/working",
            got[what],
            json!(want),
            "{what}: a stack, at most half of what lies there, the need alone where nothing more is right ({got})"
        );
    }
    kept(server).await?;
    let fed = "fed(20.5,0.5,'iron-plate',2000) rcon.print(1)".to_string();
    for (label, setup, want) in [
        ("the base's chest", fed, (1900, 1900)),
        (
            "a given chest",
            GIVEN.replace("FEEDS", "false"),
            (1900, 1900),
        ),
        // (The machine's half stays: the other half fills the engineer up like any chest's.)
        (
            "a given chest that feeds a machine",
            GIVEN.replace("FEEDS", "true"),
            (1900, 1900),
        ),
    ] {
        let seen = craft_gears(server, &setup).await?;
        println!("working stock, {label}: {seen:?}");
        // (The machine that is fed takes a few for itself.)
        check!(
            "far-stock/working",
            seen == want || label.ends_with("machine") && seen.0 <= want.0 && seen.1 >= want.1 - 20,
            "{label}: what lies there after the first two gears and after the next two: one trip, unless a machine lives on it ({seen:?})"
        );
    }
    Ok(())
}

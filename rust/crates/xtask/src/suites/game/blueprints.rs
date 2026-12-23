//! The `blueprint` tool in the game suite (the one that covers ghosts): a held blueprint, direction, one in a chest it may use (and one it
//! may not), a book, the library shelves (a headless game can't create a record: stand-ins for the shelves, read through the same
//! calls), a blocked area (a building in the way, water, the same blueprint placed twice), missing materials, a planner, nothing
//! held, and circuit wires.
use super::Ctx;
use super::tools::{POSITION, done, parsed, refused};
use crate::suites::util::text;
use crate::{R, check, check_eq, check_match};
use serde_json::{Value, json};

/// The helpers every snippet starts with: the engineer, flat ground, a blueprint made from a layout at 100..125 x 100..115 (the layout
/// is destroyed again) into any inventory, and the engineer's items set exactly.
const PRELUDE: &str = r###"local s=game.surfaces[1] local rec=storage.engineers[0] local e=rec.entity local inv=e.get_main_inventory()
local function flat(x0,y0,x1,y1) for _,o in pairs(s.find_entities_filtered{area={{x0,y0},{x1,y1}}}) do if o.type~="character" then o.destroy() end end local t={} for x=x0,x1 do for y=y0,y1 do t[#t+1]={name="grass-1",position={x,y}} end end s.set_tiles(t) end
local LAYOUT = {smelter = function() local l = {{"stone-furnace",105,105},{"assembling-machine-1",109.5,105.5,0,"iron-gear-wheel"},{"wooden-chest",106.5,102.5}} for x=104,110 do l[#l+1]={"transport-belt",x+0.5,108.5,defines.direction.east} end return l end,
  chests = function() return {{"stone-furnace",105,105},{"wooden-chest",106.5,102.5},{"steel-chest",108.5,102.5}} end,
  belts20 = function() local l = {} for y=104.5,106.5 do for x=100.5,119.5 do l[#l+1]={"transport-belt",x,y,defines.direction.east} end end return l end,
  rails = function() return {{"straight-rail",105,105,0},{"straight-rail",105,107,0},{"straight-rail",105,109,0}} end,
  railchest = function() return {{"straight-rail",105,105,0},{"straight-rail",105,107,0},{"wooden-chest",107.5,104.5}} end,
  one = function() return {{"stone-furnace",105,105}} end,
  row5 = function() local l = {} for x=104.5,108.5 do l[#l+1]={"transport-belt",x,104.5,defines.direction.east} end return l end,
  wires = function() return {{"small-lamp",105.5,105.5},{"constant-combinator",107.5,105.5}} end}
local function make(label, into, layout, wired) flat(100,100,125,115)
  local made = {} for _,p in ipairs(LAYOUT[layout]()) do made[#made+1] = s.create_entity{name=p[1],position={p[2],p[3]},direction=p[4],force="player",recipe=p[5]} end
  if wired then made[1].get_wire_connector(defines.wire_connector_id.circuit_red, true).connect_to(made[2].get_wire_connector(defines.wire_connector_id.circuit_red, true)) end
  local st = into.find_empty_stack("blueprint") st.set_stack{name="blueprint"}
  st.create_blueprint{surface=s,force="player",area={{99,99},{126,116}}} st.label = label flat(100,100,125,115) return st end
local function give(t) for n,c in pairs(t) do e.remove_item{name=n,count=100000} if c>0 then e.insert{name=n,count=c} end end end
local function ghosts(x0,y0,x1,y1) return s.count_entities_filtered{name="entity-ghost",area={{x0,y0},{x1,y1}}} end
local function strip() for _,n in pairs({"blueprint","blueprint-book","deconstruction-planner","upgrade-planner"}) do e.remove_item{name=n,count=100000} end end
"###;

/// What the smelter blueprint costs, held.
const SMELTER: &str = r###"give({["stone-furnace"]=1,["assembling-machine-1"]=1,["transport-belt"]=7,["wooden-chest"]=1})"###;
const LINE: &str = r###"give({["transport-belt"]=200})"###;
const FURNACES: &str = r###"give({["stone-furnace"]=4})"###;
const ROW: &str = r###"give({["transport-belt"]=12})"###;
/// Clean ground for the building, the engineer beside it.
const SITE: &str = r###"flat(130,100,175,140) e.teleport({150,115})"###;

/// The snippet's printed JSON.
async fn lua(c: &Ctx<'_>, body: &str) -> R<Value> {
    parsed(&c.modlua(&format!("{PRELUDE} {body}")).await?)
}

/// A snippet that only prepares the world and prints `{}`: anything else is the Lua error.
async fn setup(c: &Ctx<'_>, body: &str) -> R<()> {
    let out = c
        .modlua(&format!("{PRELUDE} {body} rcon.print('{{}}')"))
        .await?;
    check_eq!(
        "game/blueprint-setup",
        out.trim(),
        "{}",
        "the setup ran: {out}"
    );
    Ok(())
}

fn names(rows: &Value, key: &str) -> Vec<String> {
    rows.as_array()
        .into_iter()
        .flatten()
        .map(|r| text(&r[key]).to_string())
        .collect()
}

fn built(r: &Value) -> Vec<String> {
    r["data"]["result"]["built"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|b| format!("{} {}", text(&b["name"]), b["count"]))
        .collect()
}

pub async fn run(c: &Ctx<'_>) -> R<()> {
    let before = c.lua(POSITION).await?;
    held_and_direction(c).await?;
    chest(c).await?;
    book(c).await?;
    shelves(c).await?;
    blocked(c).await?;
    materials(c).await?;
    nothing_to_build(c).await?;
    existing(c).await?;
    beside(c).await?;
    rails(c).await?;
    wires(c).await?;
    ghosts_for_robots(c).await?;
    c.lua(&format!(r#"game.surfaces[1].find_entities_filtered{{type="character"}}[1].teleport({{{}}}) rcon.print(1)"#, before.trim())).await?;
    Ok(())
}

/// A blueprint held: listed with its size and contents, built where asked (only its own ghosts, a decoy ghost beside it left), the item
/// kept; then turned east.
async fn held_and_direction(c: &Ctx<'_>) -> R<()> {
    let case = "game/blueprint-held";
    setup(
        c,
        &format!(
            r###"strip() make("Smelter", inv, "smelter") {SMELTER} {SITE} s.create_entity{{name="entity-ghost",inner_name="wooden-chest",position={{170.5,135.5}},force="player"}}"###
        ),
    )
    .await?;
    let list = c.tool("blueprint", json!({})).await?;
    let row = &list["blueprints"][0];
    check_eq!(case, list["total"], json!(1), "one blueprint: {list}");
    check!(
        case,
        row["name"] == json!("Smelter")
            && row["from"] == json!("held")
            && row["entities"] == json!(10)
            && text(&row["size"]).contains('x')
            && text(&row["contents"]).contains("transport-belt 7"),
        "the list says name, where, entities, size and contents: {row}"
    );
    let started = c
        .tool("blueprint", json!({"name":"smelter","x":150,"y":120}))
        .await?;
    check_eq!(
        case,
        started["blueprint"]["ghosts"],
        json!(10),
        "ghosts placed: {started}"
    );
    check!(
        case,
        started["missing_materials"].is_null() && started["cannot_be_had"].is_null(),
        "nothing missing: {started}"
    );
    let r = done(c, case, 180_000).await?;
    check_eq!(
        case,
        built(&r),
        [
            "assembling-machine-1 1",
            "stone-furnace 1",
            "transport-belt 7",
            "wooden-chest 1"
        ]
        .map(String::from)
        .to_vec(),
        "the blueprint's entities built: {r}"
    );
    check_eq!(
        case,
        r["data"]["result"]["blueprint"],
        json!({"name":"Smelter","ghosts":10,"built":10}),
        "the job names the blueprint"
    );
    let world = lua(
        c,
        r###"local a=s.find_entities_filtered{name="assembling-machine-1",area={{140,110},{160,130}}}[1] local east=0 for _,b in pairs(s.find_entities_filtered{name="transport-belt",area={{140,110},{160,130}}}) do if b.direction==defines.direction.east then east=east+1 end end rcon.print(helpers.table_to_json({recipe=a and a.get_recipe() and a.get_recipe().name or "none", east=east, left=ghosts(140,110,160,130), decoy=ghosts(165,130,175,140), blueprints=e.get_item_count("blueprint")}))"###,
    )
    .await?;
    check_eq!(
        case,
        world,
        json!({"recipe":"iron-gear-wheel","east":7,"left":0,"decoy":1,"blueprints":1}),
        "recipe kept, belts east, the decoy ghost beside it untouched, the blueprint still held"
    );
    // Turned east: the belts end up facing south.
    setup(c, &format!("{SITE} {SMELTER}")).await?;
    let turned = c
        .tool("blueprint", json!({"x":150,"y":120,"direction":1}))
        .await?;
    check_eq!(
        case,
        turned["blueprint"]["name"],
        json!("Smelter"),
        "no name: the one held, {turned}"
    );
    done(c, case, 180_000).await?;
    let south = lua(
        c,
        r###"local n=0 for _,b in pairs(s.find_entities_filtered{name="transport-belt",area={{140,110},{160,130}}}) do if b.direction==defines.direction.south then n=n+1 end end rcon.print(helpers.table_to_json({south=n}))"###,
    )
    .await?;
    check_eq!(
        case,
        south["south"],
        json!(7),
        "turned east, the belts face south"
    );
    Ok(())
}

/// A blueprint in a chest the engineer may use (one in its memory) is listed and built from, left where it was; a chest it has no right
/// to is not read.
async fn chest(c: &Ctx<'_>) -> R<()> {
    let case = "game/blueprint-chest";
    setup(
        c,
        &format!(
            r###"strip() for _,x in pairs(s.find_entities_filtered{{area={{{{126,100}},{{129,106}}}},type="container"}}) do x.destroy() end
            local ok = s.create_entity{{name="wooden-chest",position={{127.5,101.5}},force="player"}} local no = s.create_entity{{name="wooden-chest",position={{127.5,104.5}},force="player"}}
            make("Chest plan", ok.get_inventory(defines.inventory.chest), "smelter") make("Hidden plan", no.get_inventory(defines.inventory.chest), "smelter")
            mod("memory").designate(rec, ok, "storage") {SMELTER} {SITE}"###
        ),
    )
    .await?;
    let list = c.tool("blueprint", json!({})).await?;
    check_eq!(
        case,
        names(&list["blueprints"], "name"),
        vec!["Chest plan".to_string()],
        "only the chest it may use: {list}"
    );
    check_match!(
        case,
        text(&list["blueprints"][0]["from"]),
        r"^in the chest at \(127\.5,101\.5\)$",
        "says which chest: {list}"
    );
    refused(
        c,
        case,
        "blueprint",
        json!({"name":"hidden plan"}),
        "No blueprint named 'hidden plan'",
    )
    .await?;
    c.tool("blueprint", json!({"name":"chest plan","x":150,"y":120}))
        .await?;
    let r = done(c, case, 180_000).await?;
    check_eq!(
        case,
        r["data"]["result"]["blueprint"]["built"],
        json!(10),
        "built from the chest: {r}"
    );
    let left = lua(
        c,
        r###"local ch = s.find_entities_filtered{name="wooden-chest",position={127.5,101.5},radius=0.5}[1] rcon.print(helpers.table_to_json({kept=ch.get_item_count("blueprint")}))"###,
    )
    .await?;
    check_eq!(
        case,
        left["kept"],
        json!(1),
        "the blueprint stays in the chest"
    );
    setup(c, r###"for _,x in pairs(s.find_entities_filtered{area={{126,100},{129,106}},type="container"}) do x.destroy() end"###).await?;
    Ok(())
}

/// A book held: its blueprints listed with the book's name, one built by name, the book's name giving the candidates, `pick` choosing.
async fn book(c: &Ctx<'_>) -> R<()> {
    let case = "game/blueprint-book";
    setup(
        c,
        &format!(
            r###"strip() local b = inv.find_empty_stack("blueprint-book") b.set_stack{{name="blueprint-book"}} b.label = "Starter"
            local bi = b.get_inventory(defines.inventory.item_main)
            for _,l in pairs({{"Alpha","Beta"}}) do local st = make(l, inv, "smelter") bi.insert{{name="blueprint"}} bi[#bi].set_stack(st) st.clear() end
            {SMELTER} {SITE}"###
        ),
    )
    .await?;
    let list = c.tool("blueprint", json!({"action":"list"})).await?;
    let rows = list["blueprints"].as_array().cloned().unwrap_or_default();
    let by = |n: &str| {
        rows.iter()
            .find(|r| r["name"] == n)
            .cloned()
            .unwrap_or(Value::Null)
    };
    check_eq!(
        case,
        by("Starter")["entries"],
        json!(2),
        "the book and its size: {list}"
    );
    check_eq!(
        case,
        by("Beta")["in"],
        json!("Starter"),
        "its blueprints say the book: {list}"
    );
    let r = c.game.tool("blueprint", json!({"name":"starter"})).await?;
    check!(case, !r.ok, "the book's name means two blueprints");
    check_match!(
        case,
        r.error,
        r"'starter' matches 2 blueprints: \d+\) 'Alpha'.*\d+\) 'Beta'.*pick",
        "the candidates are named: {}",
        r.error
    );
    c.tool(
        "blueprint",
        json!({"pick": by("Beta")["n"], "x":150,"y":120}),
    )
    .await?;
    let r = done(c, case, 180_000).await?;
    check_eq!(
        case,
        r["data"]["result"]["blueprint"]["name"],
        json!("Beta"),
        "pick chose Beta: {r}"
    );
    Ok(())
}

/// The libraries. A headless game has none and can't make one (no API adds a record), so the shelves are stand-ins with the record's
/// own calls over a real blueprint: the game's shared one with a good record and a preview; and, by `libraries` itself, whose shelves are read.
async fn shelves(c: &Ctx<'_>) -> R<()> {
    let case = "game/blueprint-library";
    check_eq!(
        case,
        c.lua("rcon.print(#game.blueprints)").await?.trim(),
        "0",
        "the real shared library is empty in a headless game"
    );
    setup(
        c,
        &format!(
            r###"strip() local S = mod("blueprint_source") S.kept = S.kept or S.libraries
            storage.test_bp_inv = storage.test_bp_inv or game.create_inventory(2)
            local st = make("Shelf plan", storage.test_bp_inv, "smelter")
            local good = {{object_name="LuaRecord", type="blueprint", label="Shelf plan", is_preview=false, is_blueprint_setup=function() return st.is_blueprint_setup() end, get_blueprint_entities=function() return st.get_blueprint_entities() end, get_blueprint_tiles=function() return st.get_blueprint_tiles() end, cost_to_build=st.cost_to_build, build_blueprint=function(p) return st.build_blueprint(p) end}}
            local preview = {{object_name="LuaRecord", type="blueprint", label="Preview plan", is_preview=true}}
            S.libraries = function() return {{{{from="the game's shared library", records={{good, preview}}}}}}, "the game's shared library only" end
            {SMELTER} {SITE}"###
        ),
    )
    .await?;
    let list = c.tool("blueprint", json!({})).await?;
    let rows = list["blueprints"].as_array().cloned().unwrap_or_default();
    check_eq!(
        case,
        rows.iter()
            .map(|r| (text(&r["name"]).to_string(), text(&r["from"]).to_string()))
            .collect::<Vec<_>>(),
        vec![
            (
                "Shelf plan".to_string(),
                "the game's shared library".to_string()
            ),
            (
                "Preview plan".to_string(),
                "the game's shared library".to_string()
            )
        ],
        "the shared library's records: {list}"
    );
    check_match!(
        case,
        text(&rows[1]["note"]),
        "preview",
        "a preview says so: {list}"
    );
    check_eq!(
        case,
        list["reading"],
        json!("the game's shared library only"),
        "the list says which libraries it came from: {list}"
    );
    refused(
        c,
        case,
        "blueprint",
        json!({"name":"preview plan"}),
        "only a preview",
    )
    .await?;
    c.tool("blueprint", json!({"name":"shelf plan","x":150,"y":120}))
        .await?;
    let r = done(c, case, 180_000).await?;
    check_eq!(
        case,
        r["data"]["result"]["blueprint"]["built"],
        json!(10),
        "built from the shelf: {r}"
    );
    // Whose shelves are read: the game's and the library of the one who asks. A guest's own, never the owner's; the owner's own, never
    // the guest's; with nobody certain (a guest spoke and it lapsed) neither.
    let who = lua(
        c,
        r###"local S = mod("blueprint_source") local real = S.kept
        local function p(i, n) return {index=i, name=n, blueprints={}} end
        local function froms(w) local libs, view, note = real(rec, w) local f = {} for _,l in ipairs(libs) do f[#f+1] = l.from end return {from=f, view=view, note=note ~= nil} end
        local out = {guest = froms({player=p(5,"Friend"), state="guest"}), owner = froms({player=p(rec.owner,"Owner"), state="owner"}), lapsed = froms({state="lapsed"})}
        local P = mod("jobs_policy")
        rec.speaker = {index = 999, tick = game.tick} local _, st = P.asking(rec) out.speaker_gone = st
        rec.speaker = nil local _, st2 = P.asking(rec) out.nobody = st2
        S.libraries = real S.kept = nil storage.test_bp_inv.destroy() storage.test_bp_inv = nil
        rcon.print(helpers.table_to_json(out))"###,
    )
    .await?;
    check_eq!(
        case,
        who,
        json!({
            "guest": {"from":["the game's shared library","Friend's library"],"view":"the game's shared library and Friend's library","note":false},
            "owner": {"from":["the game's shared library","your owner's library"],"view":"the game's shared library and your owner's library","note":false},
            "lapsed": {"from":["the game's shared library"],"view":"the game's shared library only","note":true},
            "speaker_gone":"lapsed","nobody":"owner"}),
        "the guest sees theirs and not the owner's, the owner theirs and not the guest's, nobody certain only the shared one"
    );
    // A list made for one reader, then `pick` when another is reading: refused, listed again.
    setup(
        c,
        &format!(r###"strip() make("Smelter", inv, "smelter") {SMELTER} {SITE}"###),
    )
    .await?;
    c.tool("blueprint", json!({})).await?;
    setup(c, "rec.speaker = {index = 999, tick = game.tick}").await?;
    refused(
        c,
        case,
        "blueprint",
        json!({"pick":1,"x":150,"y":120}),
        "made from other libraries than the ones I read now",
    )
    .await?;
    setup(c, "rec.speaker = nil").await?;
    c.tool("blueprint", json!({"pick":1,"x":150,"y":120}))
        .await?;
    done(c, case, 180_000).await?;
    Ok(())
}

/// A building in the way (named), water (named), the same blueprint placed twice: nothing is placed, nothing marked for deconstruction.
async fn blocked(c: &Ctx<'_>) -> R<()> {
    let case = "game/blueprint-blocked";
    setup(
        c,
        &format!(
            r###"strip() make("Smelter", inv, "smelter") {SMELTER} {SITE} s.create_entity{{name="stone-wall",position={{150.5,123.5}},force="player"}}"###
        ),
    )
    .await?;
    let said = refused(
        c,
        case,
        "blueprint",
        json!({"x":150,"y":120}),
        r"doesn't fit there: 1 of its 10 entities can't be placed: transport-belt at \(150\.5,123\.5\) \(stone-wall \(x 150 to 151, y 123 to 124\)\)\. Nothing was placed",
    )
    .await?;
    let state = lua(
        c,
        r###"local marked=0 for _,o in pairs(s.find_entities_filtered{area={{130,100},{175,140}}}) do if o.to_be_deconstructed() then marked=marked+1 end end rcon.print(helpers.table_to_json({ghosts=ghosts(130,100,175,140), wall=s.count_entities_filtered{name="stone-wall",area={{130,100},{175,140}}}, marked=marked}))"###,
    )
    .await?;
    check_eq!(
        case,
        state,
        json!({"ghosts":0,"wall":1,"marked":0}),
        "nothing placed, the wall stands, nothing marked: {said}"
    );
    // Water under the furnace.
    setup(c, r###"flat(130,100,175,140) local w={} for x=146,148 do for y=119,121 do w[#w+1]={name="water",position={x,y}} end end s.set_tiles(w)"###).await?;
    refused(
        c,
        case,
        "blueprint",
        json!({"x":150,"y":120}),
        r"stone-furnace at \(148,120\) \(water\)",
    )
    .await?;
    // Placed twice: the second finds its own ghosts there.
    setup(c, &format!("{SITE} {SMELTER}")).await?;
    c.tool("blueprint", json!({"x":150,"y":120})).await?;
    refused(
        c,
        case,
        "blueprint",
        json!({"x":150,"y":120}),
        // (A ghost the engineer has built meanwhile is an entity standing there: said first.)
        r"can't be placed there: the place holds .*9 ghosts already there|of its entities already standing there",
    )
    .await?;
    done(c, case, 180_000).await?;
    Ok(())
}

/// Materials: what is short is said up front; what nothing here can make (an unresearched steel chest) too, and again at the end,
/// the rest built.
async fn materials(c: &Ctx<'_>) -> R<()> {
    let case = "game/blueprint-materials";
    setup(
        c,
        &format!(
            r###"strip() make("Chests", inv, "chests") give({{["stone-furnace"]=1,["wooden-chest"]=1,["steel-chest"]=0}}) {SITE}"###
        ),
    )
    .await?;
    let started = c
        .tool("blueprint", json!({"name":"chests","x":150,"y":120}))
        .await?;
    check_eq!(
        case,
        started["missing_materials"],
        json!([{"item":"steel-chest","short":1}]),
        "what is short is said up front: {started}"
    );
    check_match!(
        case,
        text(&started["cannot_be_had"][0]["why"]),
        "no steel-chest to be had here",
        "and that it can't be had: {started}"
    );
    let r = done(c, case, 180_000).await?;
    let res = &r["data"]["result"];
    check_eq!(
        case,
        built(&r),
        vec!["stone-furnace 1".to_string(), "wooden-chest 1".to_string()],
        "the rest built: {r}"
    );
    check!(
        case,
        res["skipped"].as_array().is_some_and(|s| s.len() == 1
            && s[0]["name"] == "steel-chest"
            && text(&s[0]["why"]).contains("no steel-chest to be had here")),
        "the missing one is reported at the end: {r}"
    );
    check_eq!(
        case,
        res["blueprint"],
        json!({"name":"Chests","ghosts":3,"built":2}),
        "the end says how much of it stands"
    );
    Ok(())
}

/// A planner is refused politely, an empty blueprint says so, nothing held and nothing anywhere says that.
async fn nothing_to_build(c: &Ctx<'_>) -> R<()> {
    let case = "game/blueprint-none";
    setup(
        c,
        r###"strip() e.insert{name="deconstruction-planner",count=1}"###,
    )
    .await?;
    let list = c.tool("blueprint", json!({})).await?;
    check_match!(
        case,
        text(&list["blueprints"][0]["note"]),
        "planner",
        "a planner is listed as one: {list}"
    );
    refused(
        c,
        case,
        "blueprint",
        json!({"action":"build"}),
        "deconstruction planner: I only build from blueprints",
    )
    .await?;
    setup(c, r###"strip() e.insert{name="blueprint",count=1}"###).await?;
    refused(
        c,
        case,
        "blueprint",
        json!({"action":"build"}),
        "empty blueprint",
    )
    .await?;
    setup(c, "strip()").await?;
    refused(
        c,
        case,
        "blueprint",
        json!({"name":"anything"}),
        "No blueprint named 'anything'",
    )
    .await?;
    refused(
        c,
        case,
        "blueprint",
        json!({"action":"build"}),
        "You hold no blueprint",
    )
    .await?;
    let none = c.tool("blueprint", json!({"action":"list"})).await?;
    check_eq!(case, none["total"], json!(0), "the list is empty: {none}");
    check!(
        case,
        none["hint"]
            .as_str()
            .is_some_and(|h| h.contains("ask for one to be handed to me")),
        "and says what to do: {none}"
    );
    Ok(())
}

/// Circuit wires: what the ghosts keep when the game revives them.
async fn wires(c: &Ctx<'_>) -> R<()> {
    let case = "game/blueprint-wires";
    setup(
        c,
        &format!(r###"strip() make("Wired", inv, "wires", true) give({{["small-lamp"]=1,["constant-combinator"]=1}}) {SITE}"###),
    )
    .await?;
    c.tool("blueprint", json!({"x":150,"y":120})).await?;
    let r = done(c, case, 120_000).await?;
    check_eq!(
        case,
        r["data"]["result"]["blueprint"]["built"],
        json!(2),
        "both built: {r}"
    );
    let wired = lua(
        c,
        r###"local l=s.find_entities_filtered{name="small-lamp",area={{140,110},{160,130}}}[1] local k=s.find_entities_filtered{name="constant-combinator",area={{140,110},{160,130}}}[1] local con=l and l.get_wire_connector(defines.wire_connector_id.circuit_red,false) rcon.print(helpers.table_to_json({wires=con and con.connection_count or 0, to_the_combinator=con and con.is_connected_to(k.get_wire_connector(defines.wire_connector_id.circuit_red,false)) or false}))"###,
    )
    .await?;
    check_eq!(
        case,
        wired,
        json!({"wires":1,"to_the_combinator":true}),
        "the red wire between the two came with the ghosts"
    );
    Ok(())
}

/// A blueprint is never pasted over buildings it could change: a blocked place with an assembler of another recipe and a belt facing
/// another way keeps both (nothing placed, nothing marked, the wall stands) and the answer says what already stands; `pick` with a
/// name that no longer fits is refused.
async fn existing(c: &Ctx<'_>) -> R<()> {
    let case = "game/blueprint-existing";
    setup(
        c,
        &format!(r###"strip() make("Smelter", inv, "smelter") {SMELTER} {SITE}"###),
    )
    .await?;
    refused(
        c,
        case,
        "blueprint",
        json!({"pick":1,"name":"nothing like it","x":150,"y":120}),
        "Number 1 is now 'Smelter', not 'nothing like it'",
    )
    .await?;
    c.tool("blueprint", json!({"x":150,"y":120})).await?;
    done(c, case, 180_000).await?;
    // Another recipe, one belt turned, one belt replaced by a wall.
    setup(
        c,
        r###"local a=s.find_entities_filtered{name="assembling-machine-1",area={{140,110},{160,130}}}[1] a.set_recipe("copper-cable")
        local belts=s.find_entities_filtered{name="transport-belt",area={{140,110},{160,130}}} table.sort(belts,function(p,q) return p.position.x<q.position.x end)
        belts[1].direction=defines.direction.south local at=belts[3].position belts[3].destroy() s.create_entity{name="stone-wall",position=at,force="player"}"###,
    )
    .await?;
    let said = refused(c, case, "blueprint", json!({"x":150,"y":120}), r"assembling-machine-1 at .*pasting over them could change their recipe, direction or settings, so I didn't paste\. Nothing was placed").await?;
    let state = lua(
        c,
        r###"local a=s.find_entities_filtered{name="assembling-machine-1",area={{140,110},{160,130}}}[1] local south=0 for _,b in pairs(s.find_entities_filtered{name="transport-belt",area={{140,110},{160,130}}}) do if b.direction==defines.direction.south then south=south+1 end end local marked=0 for _,o in pairs(s.find_entities_filtered{area={{130,100},{175,140}}}) do if o.to_be_deconstructed() then marked=marked+1 end end rcon.print(helpers.table_to_json({recipe=a.get_recipe().name, south=south, belts=s.count_entities_filtered{name="transport-belt",area={{140,110},{160,130}}}, wall=s.count_entities_filtered{name="stone-wall",area={{140,110},{160,130}}}, ghosts=ghosts(130,100,175,140), marked=marked}))"###,
    )
    .await?;
    check_eq!(
        case,
        state,
        json!({"recipe":"copper-cable","south":1,"belts":6,"wall":1,"ghosts":0,"marked":0}),
        "nothing of it changed: {said}"
    );
    Ok(())
}

/// What stands next to where a blueprint goes is no hindrance (a 20x3 belt line beside belts already built, the same turned; machines of
/// the same kind one tile away or touching), but overlapping by one entity is refused and nothing of it changes.
async fn beside(c: &Ctx<'_>) -> R<()> {
    let case = "game/blueprint-beside";
    setup(
        c,
        &format!(r###"strip() make("Line", inv, "belts20") {LINE} {SITE}"###),
    )
    .await?;
    for (args, what) in [
        (json!({"x":150,"y":120}), "the first line"),
        (json!({"x":150,"y":123}), "a second line touching it"),
        (
            json!({"x":138,"y":120,"direction":1}),
            "a turned line against its end",
        ),
    ] {
        let started = c.tool("blueprint", args).await?;
        check_eq!(
            case,
            started["blueprint"]["ghosts"],
            json!(60),
            "{what}: {started}"
        );
        done(c, case, 240_000).await?;
    }
    let all = lua(c, r###"rcon.print(helpers.table_to_json({belts=s.count_entities_filtered{name="transport-belt",area={{130,100},{175,140}}}, ghosts=ghosts(130,100,175,140)}))"###).await?;
    check_eq!(
        case,
        all,
        json!({"belts":180,"ghosts":0}),
        "all three built"
    );
    // Machines: the same kind touching, and one tile apart.
    setup(
        c,
        &format!(r###"strip() make("One", inv, "one") {FURNACES} {SITE}"###),
    )
    .await?;
    for (x, what) in [
        (150, "the first"),
        (152, "one touching it"),
        (155, "one a tile apart"),
    ] {
        let started = c.tool("blueprint", json!({"x":x,"y":120})).await?;
        check_eq!(
            case,
            started["blueprint"]["ghosts"],
            json!(1),
            "{what}: {started}"
        );
        done(c, case, 120_000).await?;
    }
    // Overlapping by one belt: refused, the belts it would have changed are as they were.
    setup(
        c,
        &format!(r###"strip() make("Row", inv, "row5") {ROW} {SITE}"###),
    )
    .await?;
    c.tool("blueprint", json!({"x":150,"y":120})).await?;
    done(c, case, 120_000).await?;
    setup(c, r###"for _,b in pairs(s.find_entities_filtered{name="transport-belt",area={{130,100},{175,140}}}) do b.direction=defines.direction.south end"###).await?;
    let said = refused(c, case, "blueprint", json!({"x":154,"y":120}), r"has 1 of its entities already standing there: transport-belt at \(152\.5,120\.5\).*I didn't paste").await?;
    let state = lua(c, r###"local south=0 for _,b in pairs(s.find_entities_filtered{name="transport-belt",area={{130,100},{175,140}}}) do if b.direction==defines.direction.south then south=south+1 end end local marked=0 for _,o in pairs(s.find_entities_filtered{area={{130,100},{175,140}}}) do if o.to_be_deconstructed() then marked=marked+1 end end rcon.print(helpers.table_to_json({south=south, belts=s.count_entities_filtered{name="transport-belt",area={{130,100},{175,140}}}, ghosts=ghosts(130,100,175,140), marked=marked}))"###).await?;
    check_eq!(
        case,
        state,
        json!({"south":5,"belts":5,"ghosts":0,"marked":0}),
        "nothing changed: {said}"
    );
    // The prediction held for every paste above.
    check_eq!(
        case,
        c.modlua("rcon.print(tostring(storage.blueprint_snap_off == nil or next(storage.blueprint_snap_off) == nil))")
            .await?
            .trim(),
        "true",
        "the snap model never missed"
    );
    Ok(())
}

const RAILS: &str = r###"give({["rail"]=40,["wooden-chest"]=2,["transport-belt"]=12})"###;

/// Rails snap to a 2-tile grid: the prediction is the game's (every shape, turn and position compared with a real paste), a rail
/// blueprint goes beside rails and over none, overlapping one is refused; a wrong prediction (forced) is remembered for that kind of
/// content only (the old whole-save flag is dropped), and the table stays small.
async fn rails(c: &Ctx<'_>) -> R<()> {
    let case = "game/blueprint-rails";
    setup(c, &format!(r###"strip() make("Rails", inv, "rails") make("RailChest", inv, "railchest") {RAILS} {SITE}"###)).await?;
    let compared = lua(
        c,
        r###"local P = mod("blueprint_place") local bad, n = {}, 0
        for i = 1, #inv do local st = inv[i]
          if st.valid_for_read and st.is_blueprint then
            for turns = 0, 3 do for _, pos in ipairs({{150,120},{150.5,120.5},{151,121},{152,122},{153,123},{151.5,121.5},{154.3,125.8}}) do
              local at = P.predicted({ref = st}, {x = pos[1], y = pos[2]}, turns)
              if not at then bad[#bad+1] = st.label .. " no prediction" else
                local want = {} for _, q in ipairs(at) do want[q.name .. "@" .. q.x .. "," .. q.y] = true end
                local g = st.build_blueprint{surface = s, force = "player", position = {x = pos[1], y = pos[2]}, direction = turns * 4}
                for _, x in ipairs(g) do n = n + 1 if not want[x.ghost_name .. "@" .. x.position.x .. "," .. x.position.y] then bad[#bad+1] = st.label .. " d" .. turns .. " " .. pos[1] .. "," .. pos[2] .. " " .. x.ghost_name .. "@" .. x.position.x .. "," .. x.position.y end x.destroy() end
              end
            end end
          end
        end
        rcon.print(helpers.table_to_json({bad = bad, checked = n}))"###,
    )
    .await?;
    check!(
        case,
        compared["bad"] == json!({}) && compared["checked"].as_i64().is_some_and(|n| n > 100),
        "every rail paste landed where predicted: {compared}"
    );
    // Beside rails (touching, then two tiles on) and over some.
    let first = c
        .tool("blueprint", json!({"name":"rails","x":150,"y":120}))
        .await?;
    check_eq!(
        case,
        first["blueprint"]["ghosts"],
        json!(3),
        "three rails: {first}"
    );
    done(c, case, 120_000).await?;
    let beside = c
        .tool("blueprint", json!({"name":"rails","x":153,"y":120}))
        .await?;
    check_eq!(
        case,
        beside["blueprint"]["ghosts"],
        json!(3),
        "rails beside rails: {beside}"
    );
    done(c, case, 120_000).await?;
    let said = refused(
        c,
        case,
        "blueprint",
        json!({"name":"rails","x":151,"y":124}),
        r"has 1 of its entities already standing there: straight-rail at .*I didn't paste",
    )
    .await?;
    let state = lua(c, r###"rcon.print(helpers.table_to_json({rails = s.count_entities_filtered{name="straight-rail",area={{130,100},{175,140}}}, ghosts = ghosts(130,100,175,140)}))"###).await?;
    check_eq!(
        case,
        state,
        json!({"rails": 6, "ghosts": 0}),
        "nothing placed or changed: {said}"
    );
    // A wrong prediction, forced, is remembered for that kind of content only; the old flag is dropped.
    setup(c, &format!(r###"strip() make("Rails", inv, "rails") make("Row", inv, "row5") {RAILS} {SITE} mod("blueprint_place").predict_shift = 1 storage.blueprint_snap_off = true"###)).await?;
    c.tool("blueprint", json!({"name":"rails","x":150,"y":120}))
        .await?;
    done(c, case, 120_000).await?;
    let missed = lua(c, r###"mod("blueprint_place").predict_shift = nil local P = mod("blueprint_place") local o = {} for i = 1, #inv do local st = inv[i] if st.valid_for_read and st.is_blueprint then o[st.label] = P.predicted({ref = st}, {x = 150, y = 120}, 0) ~= nil end end local keys = {} for k in pairs(storage.blueprint_snap_off) do keys[#keys+1] = k end rcon.print(helpers.table_to_json({predicts = o, missed = keys}))"###).await?;
    check_eq!(
        case,
        missed,
        json!({"predicts": {"Rails": false, "Row": true}, "missed": ["straight-rail"]}),
        "only the rail blueprint is careful now"
    );
    // The table doesn't grow without limit: the oldest go first.
    let cap = lua(c, r###"storage.blueprint_snap_off = {} local P = mod("blueprint_place") for i = 1, 32 do storage.blueprint_snap_off["old" .. i] = i end P.note_miss("newest") local n = 0 for _ in pairs(storage.blueprint_snap_off) do n = n + 1 end rcon.print(helpers.table_to_json({n = n, newest = storage.blueprint_snap_off["newest"] ~= nil, oldest_gone = storage.blueprint_snap_off["old1"] == nil}))"###).await?;
    check_eq!(
        case,
        cap,
        json!({"n": 32, "newest": true, "oldest_gone": true}),
        "bounded"
    );
    setup(c, "storage.blueprint_snap_off = nil").await?;
    Ok(())
}

/// Ghosts left for robots: `ghosts: true` places them and starts no job, a single ghost is placed where asked, and a roboport with
/// robots over the place leaves a plain build to them.
async fn ghosts_for_robots(c: &Ctx<'_>) -> R<()> {
    let case = "game/blueprint-ghosts";
    let no_job = r###"rcon.print(helpers.table_to_json({job = rec.job and rec.job.kind or false, ghosts = ghosts(130,100,175,140)}))"###;
    setup(
        c,
        &format!(r###"strip() make("Smelter", inv, "smelter") {SMELTER} {SITE}"###),
    )
    .await?;
    let r = c
        .tool(
            "blueprint",
            json!({"name":"smelter","x":150,"y":120,"ghosts":true}),
        )
        .await?;
    check_eq!(
        case,
        r["blueprint"]["ghosts"],
        json!(10),
        "the ghosts are placed: {r}"
    );
    check_match!(
        case,
        text(&r["note"]),
        "construction robots",
        "it says robots build them: {r}"
    );
    check_eq!(
        case,
        lua(c, no_job).await?,
        json!({"job":false,"ghosts":10}),
        "ghosts stand and no job runs"
    );
    // One building as a ghost, no item needed.
    setup(c, &format!("strip() {SITE} give({{}})")).await?;
    let g = c
        .tool(
            "blueprint",
            json!({"action":"ghost","name":"wooden-chest","x":150.5,"y":120.5}),
        )
        .await?;
    check_eq!(
        case,
        g["at"],
        json!({"x":150.5,"y":120.5}),
        "the ghost is where asked: {g}"
    );
    check_eq!(
        case,
        lua(c, no_job).await?,
        json!({"job":false,"ghosts":1}),
        "one ghost, no job"
    );
    // A roboport with robots over the place: a plain build leaves the ghosts to them.
    setup(
        c,
        &format!(
            r###"strip() make("Smelter", inv, "smelter") {SMELTER} {SITE} local rp=s.create_entity{{name="roboport",position={{140,130}},force="player"}} rp.insert{{name="construction-robot",count=4}} local st=s.create_entity{{name="storage-chest",position={{136,130}},force="player"}} for _,n in pairs({{"stone-furnace","assembling-machine-1","transport-belt","wooden-chest"}}) do st.insert{{name=n,count=50}} end"###
        ),
    )
    .await?;
    let r = c
        .tool("blueprint", json!({"name":"smelter","x":150,"y":120}))
        .await?;
    check_match!(
        case,
        text(&r["note"]),
        "construction robots",
        "the robots get them: {r}"
    );
    let state = lua(c, no_job).await?;
    check_eq!(case, state["job"], json!(false), "no walking job: {state}");
    // build_ghosts over the same cover: left to the robots too, unless asked by hand.
    let r = c
        .tool("build_ghosts", json!({"x":150,"y":120,"radius":20}))
        .await?;
    check_eq!(
        case,
        r["started"],
        json!(false),
        "build_ghosts leaves them to the robots: {r}"
    );
    check_eq!(
        case,
        lua(c, no_job).await?["job"],
        json!(false),
        "and starts no job"
    );
    // A ghost the robots revived while the job walked: counted as built by robots, not "nothing built".
    setup(
        c,
        &format!(
            r###"strip() {SITE} give({{["wooden-chest"]=2}}) for _,x in ipairs({{150.5,160.5}}) do s.create_entity{{name="entity-ghost",inner_name="wooden-chest",position={{x,120.5}},force="player"}} end"###
        ),
    )
    .await?;
    c.tool("build_ghosts", json!({"x":150,"y":120,"radius":20}))
        .await?;
    setup(c, r###"for _,g in pairs(s.find_entities_filtered{name="entity-ghost",position={160.5,120.5},radius=0.5}) do g.revive() end"###).await?;
    let r = done(c, case, 180_000).await?;
    check_eq!(
        case,
        r["data"]["result"]["built_by_robots"],
        json!([{"name":"wooden-chest","count":1}]),
        "the revived one counts as built by robots: {r}"
    );
    check!(
        case,
        r["data"]["result"]["nothing_built"].is_null(),
        "not nothing built: {r}"
    );
    // The personal roboport with its energy drained doesn't count: the job walks. Recharged, it hands the rest over.
    setup(
        c,
        &format!(
            r###"strip() {SITE} give({{["wooden-chest"]=2,["construction-robot"]=4}}) local arm=e.get_inventory(defines.inventory.character_armor) arm.clear() arm.insert{{name="modular-armor"}} local grid=arm[1].grid grid.put{{name="personal-roboport-equipment"}} grid.put{{name="battery-equipment"}} for _,q in pairs(grid.equipment) do if q.type=="roboport-equipment" then q.energy=0 end end for _,x in ipairs({{150.5,160.5}}) do s.create_entity{{name="entity-ghost",inner_name="wooden-chest",position={{x,120.5}},force="player"}} end"###
        ),
    )
    .await?;
    let r = c
        .tool("build_ghosts", json!({"x":150,"y":120,"radius":20}))
        .await?;
    check!(
        case,
        r["started"].is_string(),
        "a drained personal roboport: it builds by hand: {r}"
    );
    setup(c, r###"for _,q in pairs(e.grid.equipment) do if q.type=="roboport-equipment" then q.energy=q.max_energy end end"###).await?;
    let r = done(c, case, 180_000).await?;
    let res = &r["data"]["result"];
    check!(
        case,
        res["left_to_robots"].is_number()
            || res["built_by_robots"].is_array()
            || res["built"].is_array(),
        "the recharged roboport takes the rest (or the work was done): {r}"
    );
    setup(c, r###"e.get_inventory(defines.inventory.character_armor).clear() e.remove_item{name="construction-robot",count=100}"###).await?;
    setup(c, &format!("{SITE}")).await?;
    Ok(())
}

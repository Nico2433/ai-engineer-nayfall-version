//! Blueprints held, kept in chests and books, and shelved.
use super::*;

/// A blueprint held: listed with its size and contents, built where asked (only its own ghosts, a decoy ghost beside it left), the item
/// kept; then turned east.
pub(super) async fn held_and_direction(c: &Ctx<'_>) -> R<()> {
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
pub(super) async fn chest(c: &Ctx<'_>) -> R<()> {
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
pub(super) async fn book(c: &Ctx<'_>) -> R<()> {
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
pub(super) async fn shelves(c: &Ctx<'_>) -> R<()> {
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

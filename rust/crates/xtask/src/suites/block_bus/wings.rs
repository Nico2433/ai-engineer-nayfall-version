//! Parts a block makes in wings beside it (production/block_aside.lua): military science from a bus of plates, coal and brick,
//! which one head can't make. Built through the real pipeline on buses of all four headings, laid on the other side of each,
//! on a line too thin for one machine, and a save of the mod before wings loaded by this one.
use super::super::block_build::{ITEMS, goal, remember, wait};
use super::super::block_world::FIRST_MACHINE;
use super::super::util::modj;
use super::side::fresh;
use super::{APP, CASES, Case, T, ended, ends, later, mark, packs, spot, world};
use crate::harness::Session;
use crate::server::{Server, StartOptions, private_dir, root};
use crate::suites::ports;
use crate::suites::util::OwnSave;
use crate::{R, check};
use serde_json::{Value, json};

/// The mod as it stood before a block had wings.
pub(super) const BEFORE: &str = "08b9eccc6";
pub(super) const MILITARY: &str = "military-science-pack";
const LINES: &[(i64, &str)] = &[
    (0, "iron-plate"),
    (1, "copper-plate"),
    (2, "steel-plate"),
    (3, "coal"),
    (4, "stone-brick"),
];
/// East, west, south, north, each with the side it is built on (1: right of the flow): two of them on the mirrored frame.
const HEADINGS: [(u8, i64); 4] = [(1, 1), (3, -1), (2, 1), (0, -1)];

pub(super) const fn military(dir: u8, side: i64) -> Case {
    Case {
        name: "a part made beside it",
        goal: MILITARY,
        dir,
        side,
        lines: LINES,
    }
}

const RECIPES: &str = "for _, n in ipairs({'military-science-pack', 'piercing-rounds-magazine', 'firearm-magazine', 'grenade', 'stone-wall'}) do game.forces.player.recipes[n].enabled = true end rcon.print('{}')";
/// (Taps past four lines take more of these than the other blocks'.)
const TAPS: &str = "local e = storage.engineers[storage.who].entity e.insert{name = 'splitter', count = 10} e.insert{name = 'underground-belt', count = 80} rcon.print('{}')";

pub(super) async fn stage(server: &Server, case: &Case) -> R<()> {
    server.lua("rcon.print(1)").await?;
    modj(server, &world(case)).await?;
    modj(server, RECIPES).await?;
    modj(server, FIRST_MACHINE).await?;
    server
        .game(APP)
        .test_spawn(Some(spot(case, -4.0, 24.0 * case.side as f64)), None, None)
        .await?;
    modj(
        server,
        "storage.who = mod('util').engineer_order()[1] game.speed = 30 rcon.print('{}')",
    )
    .await?;
    modj(server, ITEMS).await?;
    modj(server, TAPS).await?;
    later(server, 3600).await
}

pub(super) async fn ask(server: &Server, case: &Case) -> R<Value> {
    let (x, y) = mark(case);
    let added = goal(
        server,
        json!({"item": case.goal, "x": x, "y": y, "per_minute": 12}),
    )
    .await?;
    remember(server, &added["id"]).await?;
    Ok(added["id"].clone())
}

/// On each heading: built, tapped, at least 95% of what was planned over four game minutes, every line still full to its end.
/// (A world each: a block cancelled in one would still be putting its lines back while the next is laid.)
pub(super) async fn built(s: &Session) -> R<()> {
    for (dir, side) in HEADINGS {
        let case = military(dir, side);
        s.server(
            StartOptions::port(ports::BLOCK_BUS),
            async |server: &Server| built_one(server, &case, dir).await,
        )
        .await?;
    }
    Ok(())
}

async fn built_one(server: &Server, case: &Case, dir: u8) -> R<()> {
    stage(server, case).await?;
    println!("  bus heading {dir}");
    let id = ask(server, case).await?;
    wait(server, "the block measured", |s| {
        s["phase"] == json!("measure") || s["phase"] == json!("done")
    })
    .await?;
    let told = ended(server, &id).await?;
    println!("  told: {}", told["reason"]);
    let block = modj(server, "local b = mod('block_build').get(storage.block) rcon.print(helpers.table_to_json({rate = b.block.rate, side = b.site.side, wings = #(b.block.wings or {}), w = b.block.w, h = b.block.h, machines = b.machines}))").await?;
    println!("  {block}");
    check!(
        T,
        told["status"] == json!("COMPLETE")
            && told["reason"]
                .as_str()
                .is_some_and(|w| w.contains("beside it")),
        "heading {dir}: done, and it says what it made beside it: {told}"
    );
    check!(
        T,
        block["side"] == json!(case.side) && block["wings"].as_i64() >= Some(1),
        "heading {dir}: on the marked side, with wings: {block}"
    );
    let planned = block["rate"].as_f64().unwrap_or(0.0);
    let of = |v: &Value, k: &str| v[k].as_f64().unwrap_or(0.0);
    let a = modj(server, &packs(case)).await?;
    later(server, 14400).await?;
    let b = modj(server, &packs(case)).await?;
    let rate = (of(&b, "n") - of(&a, "n")) * 60.0 / (of(&b, "tick") - of(&a, "tick"));
    println!("  built: {rate:.3}/s of {planned:.3}/s planned");
    check!(
        T,
        planned > 0.0 && rate >= planned * 0.95,
        "heading {dir}: {rate:.3}/s of {planned:.3}"
    );
    let got = modj(server, &ends(case)).await?;
    check!(
        T,
        got.as_array().is_some_and(
            |l| l.len() == LINES.len() && l.iter().all(|x| x["n"].as_i64().unwrap_or(0) > 0)
        ),
        "heading {dir}: every line still carries to its end: {got}"
    );
    Ok(())
}

/// Its ghosts down and its taps planned on the other side of each heading: the frame mirrored.
pub(super) async fn other_sides(server: &Server) -> R<()> {
    for (n, (dir, side)) in HEADINGS.into_iter().enumerate() {
        let case = military(dir, -side);
        if n == 0 {
            stage(server, &case).await?;
        } else {
            fresh(server, &case).await?;
            modj(server, TAPS).await?;
        }
        ask(server, &case).await?;
        wait(server, "its ghosts", |s| s["phase"] == json!("build")).await?;
        let got = modj(server, "local b = mod('block_build').get(storage.block) local s = game.surfaces[1] local missing, unmet = 0, 0 \
            for _, t in ipairs(b.todo) do if not (s.find_entity(t.name, t.position) or s.count_entities_filtered{position = t.position, type = 'entity-ghost'} > 0) then missing = missing + 1 end end \
            for k, branch in ipairs(b.block.branches) do local l = b.site.taps.branches[k].lanes if l.left ~= branch.item and l.right ~= branch.item then unmet = unmet + 1 end end \
            rcon.print(helpers.table_to_json({side = b.site.side, missing = missing, unmet = unmet, moved = b.resited or false, parts = #b.todo, wings = #(b.block.wings or {}), branches = #b.block.branches}))").await?;
        println!("  bus heading {dir}, the other side: {got}");
        check!(
            T,
            got["side"] == json!(case.side)
                && got["missing"] == json!(0)
                && got["unmet"] == json!(0)
                && got["moved"] == json!(false)
                && got["wings"].as_i64() >= Some(1),
            "heading {dir}: every ghost stands and every branch meets its line: {got}"
        );
    }
    Ok(())
}

/// A steel line that gives a fifth of what one final machine's wings take: the smallest block all the same, and said.
pub(super) async fn thin(server: &Server) -> R<()> {
    let case = military(1, 1);
    stage(server, &case).await?;
    let (x, y) = mark(&case);
    let (on_x, on_y) = spot(&case, 0.5, 0.5);
    modj(server, &format!("storage.block = mod('block_build').start(storage.engineers[storage.who], {{item = '{MILITARY}', x = {x}, y = {y}, on = {{x = {on_x}, y = {on_y}}}, \
        room = {{['iron-plate'] = 10, ['copper-plate'] = 10, ['steel-plate'] = 0.005, coal = 10, ['stone-brick'] = 10}}}}) rcon.print('{{}}')")).await?;
    wait(server, "its ghosts", |s| s["phase"] == json!("build")).await?;
    let got = modj(server, "local b = mod('block_build').get(storage.block) rcon.print(helpers.table_to_json({part = b.block.part, wings = #(b.block.wings or {}), said = b.warning}))").await?;
    println!("  {got}");
    let part = got["part"]["part"].as_f64().unwrap_or(0.0);
    check!(
        T,
        got["wings"].as_i64() >= Some(1)
            && got["part"]["limit"] == json!("steel-plate")
            && part > 0.15
            && part < 0.25
            && got["said"]
                .as_str()
                .is_some_and(|w| w.contains("steel-plate has at most")
                    && w.contains(
                        "enough to keep the smallest block of military-science-pack busy"
                    )),
        "the scarce line is named, and how busy it keeps the block: {got}"
    );
    Ok(())
}

/// The mod before wings saves a block half built and one asking what to put on the bus; this one loads them: the first goes
/// on, the second looks again and gets wings.
pub(super) async fn older(s: &Session) -> R<()> {
    let old = crate::suites::migration::old_mod_dir(
        &root(),
        &private_dir(&[".local", "old-mod"])?,
        BEFORE,
    )?;
    let save = OwnSave::new("block-wings")?;
    let mut o = StartOptions::port(ports::BLOCK_BUS);
    o.mod_dir = Some(old);
    s.server(o, async |server: &Server| {
        stage(server, &military(1, 1)).await?;
        let (x, y) = mark(&military(1, 1));
        let first = goal(server, json!({"item": CASES[0].goal, "x": x, "y": y})).await?;
        remember(server, &first["id"]).await?;
        wait(server, "the first block building", |s| s["phase"] == json!("build")).await?;
        // (Held where it asks, until the save.)
        modj(server, "mod('block_advice').step = function() end rcon.print('{}')").await?;
        let second = goal(server, json!({"item": MILITARY, "x": x, "y": y, "per_minute": 12})).await?;
        modj(server, &format!("storage.second = mod('goals').get(storage.who, {}).hung.block rcon.print('{{}}')", second["id"])).await?;
        server
            .until("the second to ask", 300.0, async || {
                let v = modj(server, "rcon.print(helpers.table_to_json({phase = mod('block_build').get(storage.second).phase}))").await?;
                Ok((v["phase"] == json!("advice")).then_some(()))
            })
            .await?;
        server.keep_save(&save).await
    })
    .await?;
    let mut o = StartOptions::port(ports::BLOCK_BUS);
    o.save = Some(save.to_path_buf());
    o.mod_version = Some("99.0.0".into());
    s.server(o, async |server: &Server| {
        modj(server, "game.speed = 30 rcon.print('{}')").await?;
        wait(server, "the first block whole", |s| {
            s["phase"] == json!("measure") || s["phase"] == json!("done")
        })
        .await?;
        let got = server
            .until("the second to get its wings", 400.0, async || {
                let v = modj(server, "local b = mod('block_build').get(storage.second) rcon.print(helpers.table_to_json({phase = b.phase, why = b.why, aside = b.found and b.found.aside, wings = b.block and b.block.wings and #b.block.wings}))").await?;
                let far = ["ghosts", "build", "taps", "measure", "done", "blocked"];
                Ok((v["phase"].as_str().is_some_and(|p| far.contains(&p))).then_some(v))
            })
            .await?;
        println!("  the one that asked: {got}");
        check!(
            T,
            got["phase"] != json!("blocked") && got["wings"].as_i64() >= Some(1),
            "looked at again, and made beside it: {got}"
        );
        Ok(())
    })
    .await
}

/// A block asked on `lines`, heading east, as far as its first look at what it makes: `then` is done to it there.
async fn measuring(server: &Server, case: &Case, then: &str) -> R<Value> {
    stage(server, case).await?;
    let id = ask(server, case).await?;
    wait(server, "the block measured", |s| {
        s["phase"] == json!("measure")
    })
    .await?;
    server
        .until("its first look", 300.0, async || {
            let v = modj(server, "rcon.print(helpers.table_to_json({looked = mod('block_build').get(storage.block).sample ~= nil}))").await?;
            Ok((v["looked"] == json!(true)).then_some(()))
        })
        .await?;
    modj(server, then).await?;
    let told = ended(server, &id).await?;
    println!("  told: {}", told["reason"]);
    Ok(told)
}

/// Lua: `names` gone from every belt and out of the machines, so that no stock hides what stopped.
fn cleared(names: &str) -> String {
    format!(
        "local s = game.surfaces[1] for _, n in ipairs({{{names}}}) do \
         for _, e in ipairs(s.find_entities_filtered{{type = {{'transport-belt', 'underground-belt', 'splitter'}}}}) do for k = 1, e.get_max_transport_line_index() do e.get_transport_line(k).remove_item{{name = n, count = 100}} end end \
         for _, m in ipairs(s.find_entities_filtered{{type = 'assembling-machine'}}) do for _, i in ipairs({{defines.inventory.crafter_input, defines.inventory.crafter_output}}) do m.get_inventory(i).remove{{name = n, count = 1000}} end end end "
    )
}

/// A wing's machines switched off while the block is measured: its item is named, not a line of the bus.
pub(super) async fn stands_still(server: &Server) -> R<()> {
    let stop = format!(
        "for _, m in ipairs(game.surfaces[1].find_entities_filtered{{type = 'assembling-machine'}}) do if m.get_recipe().name == 'grenade' then m.disabled_by_script = true end end {}rcon.print('{{}}')",
        cleared("'grenade'")
    );
    let told = measuring(server, &military(1, 1), &stop).await?;
    let why = told["reason"].as_str().unwrap_or("");
    check!(
        T,
        told["status"] == json!("COMPLETE")
            && why.contains("the block's own grenade machines give")
            && !why.contains("iron-plate line"),
        "the wing that stands is named: {told}"
    );
    Ok(())
}

const WALLS: &[(i64, &str)] = &[
    (0, "iron-plate"),
    (1, "copper-plate"),
    (2, "steel-plate"),
    (3, "coal"),
    (4, "stone-wall"),
];

/// Of the two branches of iron, the wing's stops bringing: iron is named, though the other one stands full.
pub(super) async fn one_branch(server: &Server) -> R<()> {
    let case = Case {
        lines: WALLS,
        ..military(1, 1)
    };
    // (The wing's is the one further along. Its splitter made to send only wood that way.)
    let shut = format!(
        "local b = mod('block_build').get(storage.block) local steps, far, at = {{}}, nil, nil \
         for _, st in ipairs(b.site.taps.steps) do if st.priority then steps[#steps + 1] = st end end \
         for k, branch in ipairs(b.block.branches) do if branch.item == 'iron-plate' and (not far or branch.x > far) then far, at = branch.x, steps[k] end end \
         local sp = game.surfaces[1].find_entities_filtered{{type = 'splitter', position = at.position}}[1] \
         sp.splitter_output_priority = sp.splitter_output_priority == 'left' and 'right' or 'left' sp.splitter_filter = {{name = 'wood'}} {}rcon.print('{{}}')",
        cleared("'iron-plate', 'firearm-magazine', 'piercing-rounds-magazine'")
    );
    let told = measuring(server, &case, &shut).await?;
    let why = told["reason"].as_str().unwrap_or("");
    check!(
        T,
        told["status"] == json!("COMPLETE") && why.contains("the iron-plate line"),
        "the dry branch of iron is named: {told}"
    );
    Ok(())
}

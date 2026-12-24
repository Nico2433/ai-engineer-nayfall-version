//! What can be made on each planet, and uranium.
use super::*;

// What reach.makeable (the mod's) says at the start, per case: `yes`/`no` items asserted, `show` printed. `locked`: recipes that must
// still be locked at the start (why an item is `no` in the planet's real mechanics). `water`: also assert fluid_makeable("water")
// equals whether the offshore pump's recipe is enabled. `stage`: an entity some ruin breaks down into, which must count as present
// through that ruin.
pub(super) struct Makeable {
    pub(super) yes: &'static [&'static str],
    pub(super) no: &'static [&'static str],
    pub(super) show: &'static [&'static str],
    pub(super) locked: &'static [&'static str],
    pub(super) water: bool,
    pub(super) stage: Option<&'static str>,
}

pub(super) fn makeable_of(name: &str) -> Makeable {
    let m = |yes, no, show, locked, water, stage| Makeable {
        yes,
        no,
        show,
        locked,
        water,
        stage,
    };
    match name {
        "nauvis" => m(
            &[
                "iron-plate",
                "copper-plate",
                "stone-brick",
                "iron-gear-wheel",
            ],
            &[],
            &[],
            &[],
            true,
            None,
        ),
        "gleba" | "gleba-reborn" => m(
            &["iron-plate", "copper-plate", "iron-ore"],
            &[],
            &[],
            &[],
            false,
            None,
        ),
        // Gold ore from stromatolites, smelted; no iron on Lignumis (it's brought from Nauvis).
        "lignumis" => m(
            &["gold-plate", "gold-ore"],
            &["iron-plate"],
            &[],
            &[],
            false,
            None,
        ),
        // Rock bacteria by hand from the rock trees; smelting them into plates (iron-bacteria-raw) needs research first.
        "obsidiax" => m(
            &["iron-rock-bacteria", "stone"],
            &["iron-plate"],
            &[],
            &["iron-bacteria-raw"],
            false,
            None,
        ),
        // Scrap by hand, stone and copper cable from the ruins; iron and solid fuel only through scrap recycling, unlocked by
        // mining the vault (research).
        "fulgora" => m(
            &["scrap", "stone", "copper-cable"],
            &["iron-plate", "solid-fuel"],
            &[],
            &["scrap-recycling"],
            false,
            None,
        ),
        // Fulgora Extended's ruins give iron plates and solid fuel by hand (scrap recycling is still locked).
        _ => m(
            &["scrap", "solid-fuel", "iron-plate"],
            &[],
            &["ice", "explosives", "stone"],
            &["scrap-recycling"],
            false,
            Some("fulgoran-ruin-vault"),
        ),
    }
}

pub(super) async fn check_makeable(name: &str, w: &World<'_>) -> R<String> {
    let case = "planets/makeable";
    let want = makeable_of(name);
    let items: Vec<&str> = want
        .yes
        .iter()
        .chain(want.no)
        .chain(want.show)
        .copied()
        .collect();
    let pre = format!(
        r##"__ai-engineer-nayfall__ local R = mod('reach') local f, s = game.forces.player, game.surfaces["{}"] local c = f.get_spawn_position(s) local items = helpers.json_to_table('{}') "##,
        w.surface,
        json!(items)
    );
    // A profile's worth of questions on a new context: first with nothing built yet (prototype tables, map scans), then again with
    // the map answers cached in storage (as every later profile is).
    let run = r##"local ctx = R.context(f, s, c, {fluids = true}) local res = {} for _, i in ipairs(items) do res[i] = R.makeable(ctx, i) end "##;
    let water = if want.water {
        r##"extra.water = R.fluid_makeable(ctx, "water") extra.pump = f.recipes["offshore-pump"].enabled "##
    } else {
        ""
    };
    let stage = match want.stage {
        Some(st) => tpl(
            r##"local ok, rem = pcall(function() return prototypes.entity["@T@"].remains_when_mined end) local child = ok and rem and rem[1] and rem[1].name extra.stage = child extra.stage_on_map = child and s.count_entities_filtered{name = child, position = c, radius = 256} extra.ruin_on_map = s.count_entities_filtered{name = "@T@", position = c, radius = 256} extra.stage_present = child and R.present(ctx, child) "##,
            &[("T", &st)],
        ),
        None => String::new(),
    };
    let code = format!(
        r##"{pre}local p1 = helpers.create_profiler() {run} p1.stop() local p2 = helpers.create_profiler() {run} p2.stop() local extra = {{}} {water}extra.locked = {{}} for _, r in ipairs(helpers.json_to_table('{}') or {{}}) do extra.locked[r] = f.recipes[r] and f.recipes[r].enabled end {stage}local more = {{}} for _, i in ipairs(items) do more[#more + 1] = i end for _, i in ipairs({{"iron-gear-wheel", "stone-furnace", "burner-mining-drill", "electronic-circuit", "wood", "spoilage", "nutrients", "iron-ore", "copper-ore"}}) do more[#more + 1] = i end extra.order = {{}} local function both_ways(list, tag, shallow) local fw, bw = R.context(f, s, c, {{fluids = true}}), R.context(f, s, c, {{fluids = true}}) local a, b = {{}}, {{}} for _, i in ipairs(list) do a[i] = R.makeable(fw, i) end for k = #list, 1, -1 do b[list[k]] = R.makeable(bw, list[k]) end for _, i in ipairs(list) do local alone = shallow and R.makeable(R.context(f, s, c, {{fluids = true}}), i) if (shallow and alone and not (a[i] and b[i])) or (not shallow and a[i] ~= b[i]) then extra.order[#extra.order + 1] = tag .. i .. ": " .. tostring(a[i]) .. " forwards, " .. tostring(b[i]) .. " backwards, " .. tostring(alone) .. " alone" end end end both_ways(more, "") extra.asked = #more local depth = R.MAX_DEPTH R.MAX_DEPTH = 2 local ok, err = pcall(both_ways, {{"burner-mining-drill", "stone-furnace", "iron-gear-wheel", "iron-plate", "copper-plate", "iron-ore", "stone"}}, "depth 2: ", true) R.MAX_DEPTH = depth if not ok then extra.order[#extra.order + 1] = tostring(err) end rcon.print(helpers.table_to_json({{res = res, extra = extra}})) rcon.print({{"", "cold ", p1}}) rcon.print({{"", "warm ", p2}})"##,
        json!(want.locked)
    );
    let out = w.lua(&code).await?;
    let lines: Vec<&str> = out.split('\n').collect();
    let got = parse(lines[0])?;
    let timing = lines[1..]
        .iter()
        .map(|l| l.replace("Duration: ", ""))
        .collect::<Vec<_>>()
        .join(", ");
    let ex = &got["extra"];
    let verdict = async {
        check_eq!(case, values(&ex["order"]), Vec::<Value>::new(), "{name}: the same answers whatever order they're asked in (at depth 2: never false where the question alone is true)");
        for i in want.yes {
            check_eq!(case, got["res"][*i], json!(true), "{name}: {i} makeable");
        }
        for i in want.no {
            check_eq!(case, got["res"][*i], json!(false), "{name}: {i} not makeable at the start");
        }
        for (r, on) in ex["locked"].as_object().into_iter().flatten() {
            check_eq!(case, on, &json!(false), "{name}: {r} still locked at the start (why the \"no\" items are no)");
        }
        if want.water {
            check_eq!(case, ex["water"], ex["pump"], "{name}: water makeable exactly when the offshore pump's recipe is enabled ({})", ex["pump"]);
        }
        if let Some(st) = want.stage {
            check!(case, !falsy(&ex["stage"]) && ex["ruin_on_map"].as_f64().is_some_and(|n| n > 0.0), "{st} near spawn breaks down into something");
            check_eq!(case, ex["stage_present"], json!(true), "{} ({} on the map) counts as present through {st}", ex["stage"], ex["stage_on_map"]);
        }
        Ok::<(), String>(())
    }
    .await;
    if verdict.is_err() {
        eprintln!("{name}: makeable: {got}");
    }
    verdict?;
    let shown = got["res"]
        .as_object()
        .into_iter()
        .flatten()
        .map(|(i, ok)| format!("{i} {}", if *ok == json!(true) { "yes" } else { "no" }))
        .collect::<Vec<_>>()
        .join(", ");
    let water_text = if ex.get("water").is_some() {
        format!(
            ", water {}",
            if ex["water"] == json!(true) {
                "yes"
            } else {
                "no"
            }
        )
    } else {
        String::new()
    };
    let stage_text = if !falsy(&ex["stage"]) {
        format!(
            "; {} present via {} ({} itself on the map)",
            wire::display(ex.get("stage")),
            want.stage.unwrap_or(""),
            ex["stage_on_map"]
        )
    } else {
        String::new()
    };
    Ok(format!(
        "makeable: {shown} ({} asked both ways, same answers){water_text}{stage_text}; time {timing}",
        ex["asked"]
    ))
}

// Uranium ore needs sulfuric acid to mine: with a patch at spawn and the electric drill and circuits unlocked (makeable by hand),
// it's still not makeable while the acid isn't, with fluids counted or not.
pub(super) async fn check_uranium(w: &World<'_>) -> R<String> {
    let out = w
        .lua(&tpl(
            r##"__ai-engineer-nayfall__ local R = mod('reach') local f, s = game.forces.player, game.surfaces["@S@"] local c = f.get_spawn_position(s) for x = 0, 3 do for y = 0, 3 do s.create_entity{name = "uranium-ore", position = {c.x + 20 + x, c.y + 20 + y}, amount = 1000} end end for _, n in ipairs({"electric-mining-drill", "electronic-circuit", "copper-cable"}) do f.recipes[n].enabled = true end local fl, it = R.context(f, s, c, {fluids = true}), R.context(f, s, c) rcon.print(helpers.table_to_json({present = R.present(fl, "uranium-ore"), drill = R.makeable(fl, "electric-mining-drill"), acid = R.fluid_makeable(fl, "sulfuric-acid"), with_fluids = R.makeable(fl, "uranium-ore"), items_only = R.makeable(it, "uranium-ore")}))"##,
            &[("S", &w.surface)],
        ))
        .await?;
    let u = parse(&out)?;
    check_eq!(
        "planets/uranium",
        u,
        json!({"present": true, "drill": true, "acid": false, "with_fluids": false, "items_only": false}),
        "uranium ore present and an electric drill makeable, but no sulfuric acid: not makeable (got {out})"
    );
    Ok("uranium ore: present, electric drill makeable, no sulfuric acid -> not makeable".into())
}

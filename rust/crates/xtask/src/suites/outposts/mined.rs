//! An outpost whose ore is used up says so (production/mined_out.lua): some drills dry, all dry, asked for again; and
//! dry while it is still being verified.
use super::*;

/// Ore under the outpost's drill `@i@` down to one a tile, so it has mined it all in a moment.
const DRAIN: &str = r#"local p = O.drills[@i@] local n = 0 for _, r in pairs(s.find_entities_filtered{type = "resource", area = {{p.x - 0.9, p.y - 0.9}, {p.x + 0.9, p.y + 0.9}}}) do r.amount = 1 n = n + 1 end rcon.print(n)"#;

/// The MINED_OUT messages among the events after `after`.
async fn news(w: &World<'_>, after: &mut i64, out: &mut Vec<String>) -> R<()> {
    let poll = w.game.poll(*after).await?;
    for item in poll["items"].as_array().into_iter().flatten() {
        *after = (*after).max(item["id"].as_i64().unwrap_or(0));
        let text = item["data"]["result"].as_str().unwrap_or("");
        if text.starts_with("MINED_OUT") {
            out.push(text.to_string());
        }
    }
    Ok(())
}

async fn drain(w: &World<'_>, id: &str, drill: u32) -> R<()> {
    let n = in_goal(w, id, DRAIN, &[("i", &drill)]).await?;
    check!(
        "outposts/mined",
        number(&n) > 0.0,
        "ore under drill {drill}: {n}"
    );
    Ok(())
}

/// The status once the drills have had time to run out and the goal has looked.
async fn after_a_minute(w: &World<'_>, id: &str) -> R<Value> {
    w.lua("game.speed=20").await?;
    tokio::time::sleep(Duration::from_secs(5)).await;
    w.lua("game.speed=1").await?;
    status(w, id).await
}

pub(super) async fn mined(w: &World<'_>) -> R<String> {
    let c = "outposts/mined";
    let (x, y) = block_with_kits(w).await?;
    let want = json!({"resource": "iron-ore", "per_second": 0.5, "x": x, "y": y});
    let (id, _) = mine(c, w, want.clone()).await?;
    let g = until(w, &id).await?;
    check!(
        c,
        g["status"] == "COMPLETE",
        "{} {}",
        show(&g["status"]),
        show(&g["reason"])
    );
    let (mut after, mut said) = (0, Vec::new());
    news(w, &mut after, &mut said).await?;

    drain(w, &id, 1).await?;
    let one = after_a_minute(w, &id).await?;
    check!(
        c,
        one["status"] == "COMPLETE"
            && one["operating"] == "MINED_OUT"
            && one["measured_per_second"].is_null(),
        "one drill dry: {one}"
    );
    check_match!(
        c,
        text(&one["reason"]),
        r"MINED_OUT: the iron-ore under 1 of 2 drills at \(",
        "which, where"
    );
    drain(w, &id, 2).await?;
    let all = after_a_minute(w, &id).await?;
    check_match!(c, text(&all["reason"]), r"under all 2 drills", "both");
    news(w, &mut after, &mut said).await?;
    check!(
        c,
        said.len() == 1 && said[0].contains("ask for it again"),
        "said once: {said:?}"
    );

    // Asked for again: planned anew, on ore that is left.
    let (again, _) = mine(c, w, want).await?;
    check!(c, again != id, "planned again, not the same goal: {again}");
    check!(
        c,
        status(w, &id).await?["status"] == "CANCELLED",
        "the old one is let go"
    );
    Ok(format!(
        "one of two dry said once ({}), asked again planned anew, the old one let go",
        cut(&said[0], 80)
    ))
}

/// Run dry before it was ever measured: blocked with the reason, not ACTIVE for ever.
pub(super) async fn mined_verifying(w: &World<'_>) -> R<String> {
    let c = "outposts/mined-verifying";
    let (x, y) = block_with_kits(w).await?;
    let (id, _) = mine(
        c,
        w,
        json!({"resource": "iron-ore", "per_second": 0.5, "x": x, "y": y}),
    )
    .await?;
    let v = until_stop(w, &id, |g| {
        stringify(g).contains("[verifying]") || g["status"] != "ACTIVE"
    })
    .await?;
    check!(c, v["status"] == "ACTIVE", "being verified: {v}");
    drain(w, &id, 1).await?;
    drain(w, &id, 2).await?;
    let dry = after_a_minute(w, &id).await?;
    check!(
        c,
        dry["status"] == "BLOCKED" && text(&dry["reason"]).starts_with("MINED_OUT"),
        "dry while verifying: {} {}",
        show(&dry["status"]),
        show(&dry["reason"])
    );
    Ok(format!("blocked: {}", cut(text(&dry["reason"]), 90)))
}

/// A built burner outpost of two drills, and what was asked for.
async fn built(c: &str, w: &World<'_>) -> R<(String, Value)> {
    let (x, y) = block_with_kits(w).await?;
    let want = json!({"resource": "iron-ore", "per_second": 0.5, "x": x, "y": y});
    let (id, _) = mine(c, w, want.clone()).await?;
    let g = until(w, &id).await?;
    check!(
        c,
        g["status"] == "COMPLETE",
        "{} {}",
        show(&g["status"]),
        show(&g["reason"])
    );
    Ok((id, want))
}

async fn goals_count(w: &World<'_>) -> R<f64> {
    Ok(number(
        &in_mod(w, "rcon.print(#storage.goals[0].list)").await?,
    ))
}

/// What an outpost that knows its ore is gone says.
fn says_dry(c: &str, g: &Value, what: &str) -> R<()> {
    ensure(
        c,
        g["operating"] == "MINED_OUT" && g["measured_per_second"].is_null(),
        format!("{what}: {g}"),
    )
}

/// A player asks again with some drills dry: with enough left the old one and nothing new, with too few a second one,
/// the first staying and the answer saying what it still gives. (A planned outpost has no spare drill, so "enough left"
/// is made by lowering what it was asked for.)
pub(super) async fn mined_again(w: &World<'_>) -> R<String> {
    let c = "outposts/mined-again";
    let (id, want) = built(c, w).await?;
    drain(w, &id, 1).await?;
    says_dry(c, &after_a_minute(w, &id).await?, "one dry")?;
    let before = goals_count(w).await?;

    in_goal(w, &id, "O.rate_s = 0.2 rcon.print(1)", &[]).await?;
    let (same, _) = mine(c, w, want.clone()).await?;
    check!(c, same == id, "enough left: the old one, got {same}");
    check_eq!(c, goals_count(w).await?, before, "enough left: nothing new");

    in_goal(w, &id, "O.rate_s = 0.5 rcon.print(1)", &[]).await?;
    let (second, said) = mine(c, w, want).await?;
    check!(c, second != id, "too few left: a second one, got {second}");
    check_match!(
        c,
        text(&said["beside"]),
        &format!("goal {id} still gives about 0.25 iron-ore/s .* and stays"),
        "how much the first gives"
    );
    let first = status(w, &id).await?;
    check!(c, first["status"] == "COMPLETE", "the first stays: {first}");
    let g = until(w, &second).await?;
    check!(c, g["status"] == "COMPLETE", "the second runs: {g}");
    Ok(format!("enough left: {id}; too few: {second} beside it"))
}

/// Paused while its ore runs out: told once, and no rate from before when it goes on.
pub(super) async fn mined_paused(w: &World<'_>) -> R<String> {
    let c = "outposts/mined-paused";
    let (id, _) = built(c, w).await?;
    let (mut after, mut said) = (0, Vec::new());
    news(w, &mut after, &mut said).await?;
    let p = goal_action(w, "pause", &id).await?;
    check!(c, p.ok, "pause: {}", p.error);
    drain(w, &id, 1).await?;
    drain(w, &id, 2).await?;
    let paused = after_a_minute(w, &id).await?;
    check!(
        c,
        paused["status"] == "PAUSED" && paused["measured_per_second"].is_null(),
        "no old rate while paused: {paused}"
    );
    let r = goal_action(w, "resume", &id).await?;
    check!(c, r.ok, "resume: {}", r.error);
    let g = after_a_minute(w, &id).await?;
    says_dry(c, &g, "taken up again")?;
    check_match!(
        c,
        text(&g["reason"]),
        r"MINED_OUT: .* under all 2 drills",
        "why"
    );
    news(w, &mut after, &mut said).await?;
    check!(c, said.len() == 1, "said once: {said:?}");
    Ok("dry while paused: said once, no old rate".into())
}

/// The engineer on another surface while the ore runs out: told once all the same.
pub(super) async fn mined_away(w: &World<'_>) -> R<String> {
    let c = "outposts/mined-away";
    let (id, _) = built(c, w).await?;
    let (mut after, mut said) = (0, Vec::new());
    news(w, &mut after, &mut said).await?;
    drain(w, &id, 1).await?;
    drain(w, &id, 2).await?;
    in_mod(
        w,
        r#"local s = game.create_surface("aie-away") s.request_to_generate_chunks({0, 0}, 2) s.force_generate_chunk_requests() assert(storage.engineers[0].entity.teleport({0, 0}, s)) rcon.print(1)"#,
    )
    .await?;
    w.lua("game.speed=20").await?;
    tokio::time::sleep(Duration::from_secs(5)).await;
    w.lua("game.speed=1").await?;
    // (The news before any look at the goal: the engineer's owner is told without asking.)
    news(w, &mut after, &mut said).await?;
    check!(c, said.len() == 1, "told without asking, once: {said:?}");
    let g = status(w, &id).await?;
    says_dry(c, &g, "asked from another planet")?;
    Ok("dry while the engineer was away: said once, no old rate".into())
}

/// An electric outpost on a pole line, its patch dry: told once, no old rate, and asked again it goes to another patch.
pub(super) async fn mined_electric(w: &World<'_>) -> R<String> {
    let c = "outposts/mined-electric";
    println!("  {}", fixture(w, "a 30x24 block", BLOCK).await?);
    println!("  {}", powered(w, 22.0, -22.0).await?);
    enable_fast_inserter(w).await?;
    give(w, json!({"electric-mining-drill": 8, "transport-belt": 200, "fast-inserter": 8, "inserter": 8, "wooden-chest": 6, "small-electric-pole": 80})).await?;
    let want = json!({"resource": "iron-ore", "drills": 4});
    let (id, _) = mine(c, w, want.clone()).await?;
    let g = until(w, &id).await?;
    check!(c, g["status"] == "COMPLETE", "{g}");
    check_eq!(c, state(w, &id).await?["mode"], json!("electric"), "mode");
    let (mut after, mut said) = (0, Vec::new());
    news(w, &mut after, &mut said).await?;
    // (Ore only under the drills, one a tile, in what each can reach; then another patch south of home.)
    in_goal(
        w,
        &id,
        concat!(
            r#"for _, r in pairs(s.find_entities_filtered{name = "iron-ore"}) do local near = false for _, p in ipairs(O.drills) do if math.abs(r.position.x - p.x) < 2.5 and math.abs(r.position.y - p.y) < 2.5 then near = true end end "#,
            r#"if near then r.amount = 1 else r.destroy() end end local o = rec.entity.position for x = 0, 29 do for y = 0, 23 do local at = {math.floor(o.x) + 30 + x + 0.5, math.floor(o.y) + 20 + y + 0.5} "#,
            r#"s.create_entity{name = "iron-ore", position = at, amount = 20000} end end storage.sources_seen = nil rcon.print(1)"#,
        ),
        &[],
    )
    .await?;
    wait_for(w, "all four drills dry", 120.0, async || {
        Ok(text(&status(w, &id).await?["reason"])
            .contains("under all 4 drills")
            .then_some(()))
    })
    .await?;
    let dry = status(w, &id).await?;
    says_dry(c, &dry, "the patch dry")?;
    news(w, &mut after, &mut said).await?;
    check!(c, said.len() == 1, "said once: {said:?}");
    let (again, _) = mine(c, w, want).await?;
    check!(c, again != id, "planned again: {again}");
    let g = until(w, &again).await?;
    check!(c, g["status"] == "COMPLETE", "on the other patch: {g}");
    let south = in_goal(
        w,
        &again,
        "local n = 0 for _, p in ipairs(O.drills) do if p.y > O.home.y + 10 then n = n + 1 end end rcon.print(n)",
        &[],
    )
    .await?;
    check_eq!(c, number(&south), 4.0, "all on the other patch");
    Ok(format!("{id} dry said once, {again} on another patch"))
}

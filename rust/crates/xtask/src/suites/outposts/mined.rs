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

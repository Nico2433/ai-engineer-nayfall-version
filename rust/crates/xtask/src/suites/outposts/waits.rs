use super::*;

/// The tick the goal's site was chosen on, waited for, and the layout.
async fn chosen(c: &str, w: &World<'_>, id: &str, since: f64) -> R<(f64, String)> {
    loop {
        let now = tick(w).await?;
        let got = places_of(w, id).await?;
        if !list(&got["parts"]).is_empty() {
            return Ok((now - since, stringify(&got["parts"])));
        }
        check!(
            c,
            now - since < 12000.0,
            "no site after {} ticks",
            now - since
        );
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

/// How long a player waits from asking for an outpost to its site being chosen, alone and two asked at once: the search
/// takes its share every tick the budget has room, not only when the engineer decides.
pub(super) async fn waits(w: &World<'_>) -> R<String> {
    let c = "outposts/waits";
    let (x, y) = block_with_kits(w).await?;
    w.lua("game.speed = 5 rcon.print(1)").await?;
    let t0 = tick(w).await?;
    let (a, _) = mine(
        c,
        w,
        json!({"resource": "iron-ore", "drills": 2, "x": x, "y": y}),
    )
    .await?;
    let (one, plan) = chosen(c, w, &a, t0).await?;
    println!("  one asked: its site after {one} ticks: {plan}");
    goal_action(w, "cancel", &a).await?;
    let t0 = tick(w).await?;
    let (a, _) = mine(
        c,
        w,
        json!({"resource": "iron-ore", "drills": 2, "x": x, "y": y}),
    )
    .await?;
    let (b, _) = mine(
        c,
        w,
        json!({"resource": "iron-ore", "drills": 3, "x": x + 6.0, "y": y + 6.0}),
    )
    .await?;
    let (first, pa) = chosen(c, w, &a, t0).await?;
    let (second, pb) = chosen(c, w, &b, t0).await?;
    println!("  two asked at once: {first} ticks: {pa}\n  and {second} ticks: {pb}");
    check!(c, one < 900.0, "one search waits {one} ticks");
    check!(
        c,
        first < 1500.0 && second < 1500.0,
        "two searches wait {first} and {second} ticks"
    );
    Ok(format!(
        "{one} ticks alone, {first} and {second} for two at once"
    ))
}

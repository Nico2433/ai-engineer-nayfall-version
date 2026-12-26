//! Who a pairing code goes to, and letting a pairing go.
use super::*;

/// Who may take or let go of an app (0.2.79: a friend typing `/ai-pair` took the host's waiting app and its models):
/// no code only for an admin alone in the game with one app waiting, wrong codes are limited, `/ai-unpair` (own app; an admin names
/// another player) and the app's own `unpair` op release only what they name, the engineers stay with their owners.
pub(super) async fn pairing_rules(server: &Server) -> R<()> {
    for (index, name) in [
        (21, "Eve"),
        (22, "Fay"),
        (23, "Gus"),
        (24, "Hal"),
        (25, "Ivy"),
        (26, "Jon"),
    ] {
        raw_ok(server, "test_player", json!({"index": index, "name": name})).await?;
    }
    // -- No code: the host alone with one app waiting; never with another player around, never for a non-admin.
    check_match!(
        "pairing/no-code",
        error_of(&pair_code(server, 24, true, 0, None).await?),
        "pair-none-waiting",
        "no app waiting"
    );
    server.game("pu-wait").pair("424242").await?;
    check_eq!(
        "pairing/no-code",
        pair_code(server, 24, true, 0, None).await?["code"],
        json!("424242"),
        "an admin alone takes the one waiting app"
    );
    check_match!(
        "pairing/no-code",
        error_of(&pair_code(server, 24, true, 1, None).await?),
        "pair-need-code",
        "another player is connected"
    );
    check_match!(
        "pairing/no-code",
        error_of(&pair_code(server, 23, false, 0, None).await?),
        "pair-need-code",
        "not an admin"
    );
    server.game("pu-wait2").pair("424243").await?;
    check_match!(
        "pairing/no-code",
        error_of(&pair_code(server, 24, true, 0, None).await?),
        "pair-need-code",
        "two apps waiting: whose is which isn't known"
    );
    check_eq!(
        "pairing/no-code",
        pair_code(server, 23, false, 1, Some("424243")).await?["code"],
        json!("424243"),
        "the code still pairs anyone"
    );
    // A new code of an app replaces its older one; wrong codes are limited per player, a right one clears the count.
    server.game("pu-wait2").pair("424244").await?;
    check_match!(
        "pairing/code",
        error_of(&pair_code(server, 23, false, 0, Some("424243")).await?),
        "pair-invalid",
        "the replaced code is gone"
    );
    for _ in 0..3 {
        pair_code(server, 25, false, 1, Some("000001")).await?;
    }
    check_eq!(
        "pairing/limit",
        pair_code(server, 25, false, 1, Some("424244")).await?["code"],
        json!("424244"),
        "a right code under the limit"
    );
    for _ in 0..5 {
        check_match!(
            "pairing/limit",
            error_of(&pair_code(server, 25, false, 1, Some("000002")).await?),
            "pair-invalid",
            "wrong"
        );
    }
    check_match!(
        "pairing/limit",
        error_of(&pair_code(server, 25, false, 1, Some("424244")).await?),
        "pair-locked",
        "five wrong codes lock the player"
    );
    check_eq!(
        "pairing/limit",
        pair_code(server, 26, false, 1, Some("424244")).await?["code"],
        json!("424244"),
        "another player isn't locked"
    );

    // -- Letting go: Eve and Fay have an app and an engineer each.
    for (app, owner, id) in [("pu-eve", 21, 41), ("pu-fay", 22, 42)] {
        server
            .raw(app, "test_pair", json!({"owner": owner}))
            .await?;
        raw_ok(server, "test_engineer", json!({"owner": owner, "id": id})).await?;
    }
    let paired = async |app: &str| -> R<bool> {
        Ok(server.game(app).hello().await?["paired"] == json!(true))
    };
    let unpair = async |who: i64, admin: bool, name: Option<&str>| -> R<Value> {
        raw_ok(
            server,
            "test_unpair",
            json!({"as": who, "admin": admin, "name": name}),
        )
        .await
    };
    check_match!(
        "pairing/unpair",
        error_of(&unpair(23, false, Some("Fay")).await?),
        "unpair-admin-only",
        "a player can't let go of another's app"
    );
    check_match!(
        "pairing/unpair",
        error_of(&unpair(23, true, Some("Nobody")).await?),
        "unpair-unknown",
        "unknown player"
    );
    check_match!(
        "pairing/unpair",
        error_of(&unpair(23, false, None).await?),
        "unpair-none",
        "Gus has none"
    );
    check!(
        "pairing/unpair",
        paired("pu-fay").await? && paired("pu-eve").await?,
        "nothing was released by the refusals"
    );
    check_eq!(
        "pairing/unpair",
        error_of(&unpair(21, false, None).await?),
        "",
        "the owner lets go of their own app"
    );
    check!(
        "pairing/unpair",
        !paired("pu-eve").await? && paired("pu-fay").await?,
        "only Eve's app was released"
    );
    check_match!(
        "pairing/unpair",
        error_of(&unpair(21, false, None).await?),
        "unpair-none",
        "nothing left to let go"
    );
    check_eq!(
        "pairing/unpair",
        error_of(&unpair(24, true, Some("Fay")).await?),
        "",
        "an admin names another player"
    );
    check!(
        "pairing/unpair",
        !paired("pu-fay").await?,
        "Fay's app was released"
    );
    check_eq!(
        "pairing/unpair",
        (
            owned(server, 21).await?.len(),
            owned(server, 22).await?.len()
        ),
        (1, 1),
        "the engineers stay with their owners"
    );

    // -- The app's own op releases its own pairing only (and its waiting code), whoever sits at its PC.
    server
        .raw("pu-eve", "test_pair", json!({"owner": 21}))
        .await?;
    server
        .raw("pu-fay", "test_pair", json!({"owner": 22}))
        .await?;
    server.game("pu-eve").pair("515151").await?;
    let eve = server.game("pu-eve");
    eve.call("unpair", json!({})).await?;
    check!(
        "pairing/op",
        !paired("pu-eve").await? && paired("pu-fay").await?,
        "the op released only the app that sent it"
    );
    let lingering = server
        .mod_lua("rcon.print(tostring(storage.pairing['515151'] ~= nil))")
        .await?;
    check_eq!(
        "pairing/op",
        lingering.trim(),
        "false",
        "its waiting code went with it"
    );
    check_match!(
        "pairing/op",
        eve.refused("unpair", json!({})).await.unwrap_or_default(),
        "Not paired|Stale",
        "an app that isn't paired is refused"
    );
    check_eq!(
        "pairing/op",
        (
            owned(server, 21).await?.len(),
            owned(server, 22).await?.len()
        ),
        (1, 1),
        "the engineers stay"
    );

    // -- Paired again to another player: each player keeps their engineers; the app drives the new owner's.
    server
        .raw("pu-eve", "test_pair", json!({"owner": 23}))
        .await?;
    raw_ok(server, "test_engineer", json!({"owner": 23, "id": 43})).await?;
    let roster = server.game("pu-eve").roster().await?;
    check_eq!(
        "pairing/again",
        roster["owner_index"].clone(),
        json!(23),
        "the app belongs to Gus now"
    );
    check_eq!(
        "pairing/again",
        roster["engineers"].as_array().map(|a| a.len()),
        Some(1),
        "and sees only Gus's engineer"
    );
    check!(
        "pairing/again",
        owned(server, 21).await?.len() == 1
            && owned(server, 22).await?.len() == 1
            && owned(server, 23).await?.len() == 1,
        "each player keeps their own engineer"
    );
    Ok(())
}

/// The code that stands is the mod's to say: an app that asks to keep it gets that one, until the mod's own clock ends it. An
/// app of 0.2.79 doesn't ask, and its new code replaces the older one as before.
pub(super) async fn standing_code(server: &Server) -> R<()> {
    const CASE: &str = "pairing/standing";
    raw_ok(server, "test_player", json!({"index": 27, "name": "Lea"})).await?;
    let app = server.game("pc-app");
    let ask = async |code: &str| app.call("pair", json!({"code": code, "keep": true})).await;
    check_eq!(
        CASE,
        ask("111111").await?["code"].clone(),
        json!("111111"),
        "none stood: the one offered"
    );
    check_eq!(
        CASE,
        ask("222222").await?["code"].clone(),
        json!("111111"),
        "one stands: that one"
    );
    check_match!(
        CASE,
        error_of(&pair_code(server, 27, false, 1, Some("222222")).await?),
        "pair-invalid",
        "the second code was never taken"
    );
    // (Ten minutes of game ticks: the mod's clock, not the app's.)
    server
        .mod_lua("storage.pairing['111111'].tick = game.tick - 60 * 60 * 10 - 1 rcon.print(1)")
        .await?;
    check_eq!(
        CASE,
        ask("333333").await?["code"].clone(),
        json!("333333"),
        "it had ended: a new one"
    );
    app.call("pair", json!({"code": "444444"})).await?;
    let codes = "local o = {} for code, p in pairs(storage.pairing) do if p.app == 'pc-app' then o[#o + 1] = code end end rcon.print(table.concat(o, ' '))";
    check_eq!(
        CASE,
        server.mod_lua(codes).await?.trim(),
        "444444",
        "an app of 0.2.79 replaces it, one code an app"
    );
    server
        .raw("pc-app", "test_pair", json!({"owner": 32}))
        .await?;
    let paired = ask("555555").await?;
    check_eq!(CASE, paired["paired"].clone(), json!(true), "{paired}");
    check_eq!(
        CASE,
        server.mod_lua(codes).await?.trim(),
        "",
        "a paired app is given no code"
    );
    app.call("unpair", json!({})).await?;
    Ok(())
}

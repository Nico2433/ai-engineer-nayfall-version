//! Two real players at once: a guest beside an owner (refused, let in by the whitelist, shut out by the blacklist, their window, their
//! stop, what is given to them) and then two owners with an engineer each.
use super::{APP, got, job, place, same_world, started, step, toggle_window, value, wait};
use crate::server::{Client, Server};
use crate::suites::roster::setting;
use crate::suites::util::Feed;
use crate::{R, check, check_eq};
use serde_json::json;
use std::time::Duration;

/// `bob` types `/ai <words>` and is not let through: a chat line typed after it has reached the server (so the command has too), and
/// the owner's app got nothing.
async fn refused(server: &Server, bob: &mut Client, feed: &mut Feed, words: &str) -> R<()> {
    bob.say(&format!("/ai {words}")).await?;
    let marker = format!("after {words}");
    bob.say(&marker).await?;
    server
        .until("bob's next line", 30.0, async || {
            Ok(server
                .log_tail(20_000)
                .contains(&format!("bob: {marker}"))
                .then_some(()))
        })
        .await?;
    tokio::time::sleep(Duration::from_millis(500)).await;
    feed.poll().await?;
    check!(
        "players/access",
        got(feed, "message", "text", words).is_empty(),
        "bob's '{words}' was refused"
    );
    Ok(())
}

pub(super) async fn two_players(
    server: &Server,
    clients: &mut Vec<Client>,
    feed: &mut Feed,
    id: i64,
) -> R<()> {
    const C: &str = "players/two";
    // (Ann's second client started cold, with all that has happened since behind it.)
    same_world(server, &clients[0], "rejoined").await?;
    step(server, &clients[0], "a second player joins")?;
    clients.push(server.join("bob").await?);
    let [ann, bob] = &mut clients[..] else {
        return Err("two clients".into());
    };
    place(server, ann, 0.0, 0.0).await?;
    place(server, bob, 0.0, 6.0).await?;
    println!("players: access owner only");
    refused(server, bob, feed, "let me in").await?;
    println!("players: access whitelist");
    setting(server, "ai-engineer-access", json!("whitelist")).await?;
    refused(server, bob, feed, "not on the list").await?;
    setting(server, "ai-engineer-whitelist", json!("carl, Bob")).await?;
    bob.say("/ai on the list").await?;
    feed.until(server, "bob's message at ann's app", 20.0, |f| {
        !got(f, "message", "from", "bob").is_empty()
    })
    .await?;
    check!(
        C,
        !got(feed, "message", "text", "on the list").is_empty(),
        "with bob's words"
    );
    // (The poll that handed it over binds the turn to the guest.)
    let speaker = value(
        server,
        &format!("(storage.engineers[{id}].speaker or {{}}).index"),
    )
    .await?;
    check!(
        C,
        speaker == bob.index.to_string(),
        "the turn is bob's: {speaker}"
    );

    println!("players: the guest's window, what is given to the guest, the guest's stop");
    toggle_window(server, bob, true).await?;
    let frame = format!("game.get_player({}).gui.screen.aie_panel", bob.index);
    wait(
        server,
        "bob's guest window",
        &format!("{frame}.tags.guest == {id}"),
    )
    .await?;
    let plates = format!(
        "game.get_player({}).get_item_count('iron-plate')",
        bob.index
    );
    let had: i64 = value(server, &plates)
        .await?
        .parse()
        .map_err(|_| "bob's plates")?;
    let done = feed.count("job_done");
    started(
        feed,
        "give",
        json!({"item": "iron-plate", "count": 5, "player": "bob"}),
    )
    .await?;
    feed.until(server, "the give to bob", 60.0, |f| {
        f.count("job_done") > done
    })
    .await?;
    let has = value(server, &plates).await?;
    check!(
        C,
        has == (had + 5).to_string(),
        "bob has 5 more iron plates: {had} then {has}"
    );
    place(server, ann, 20.0, 0.0).await?;
    started(feed, "follow_me", json!({"player": "ann"})).await?;
    wait(server, "it follows ann", &job(id, "'follow'")).await?;
    bob.say("/ai stop").await?;
    wait(server, "a guest's stop", &job(id, "nil")).await?;
    feed.until(server, "the app to hear who stopped it", 20.0, |f| {
        !got(f, "stop", "by", "bob").is_empty()
    })
    .await?;

    println!("players: blacklist");
    setting(server, "ai-engineer-blacklist", json!("bob")).await?;
    refused(server, bob, feed, "still here").await?;
    setting(server, "ai-engineer-access", json!("owner")).await?;
    setting(server, "ai-engineer-blacklist", json!("")).await?;
    setting(server, "ai-engineer-whitelist", json!("")).await?;

    step(server, bob, "two owners, an engineer each")?;
    let mut other = Feed::new(server.game("app-bob"));
    other.game.pair("654321").await?;
    // (Closed, so pairing opens bob's own window.)
    toggle_window(server, bob, false).await?;
    bob.say("/ai-pair 654321").await?;
    wait(
        server,
        "bob to be paired",
        &format!("storage.apps['app-bob'] == {}", bob.index),
    )
    .await?;
    wait(
        server,
        "both pairings",
        &format!("storage.apps['{APP}'] == {}", ann.index),
    )
    .await?;
    let theirs = value(
        server,
        &format!("mod('util').first_engineer({})", bob.index),
    )
    .await?;
    check!(
        C,
        theirs.parse::<i64>().is_ok_and(|i| i != id),
        "bob has an engineer of their own: {theirs}"
    );
    wait(
        server,
        "bob's window on their own engineer",
        &format!("{frame} ~= nil and {frame}.tags.guest == nil and {frame}.tags.shown == {theirs}"),
    )
    .await?;
    // A grey line that asks goes to the game chat of that engineer's owner alone, and only with its window shut.
    let open = value(
        server,
        &format!("game.get_player({}).gui.screen.aie_panel ~= nil", ann.index),
    )
    .await?
        == "true";
    if open {
        toggle_window(server, ann, false).await?;
    }
    let their: i64 = theirs.parse().map_err(|_| "bob's engineer")?;
    let asked = async |engineer: i64| -> R<String> {
        let out = server
            .mod_lua(&format!(
                "local G, W = mod('gui'), mod('where') local who, got = W.owner_player, {{}} \
                 W.owner_player = function(rec) local p = who(rec) return p and {{index = p.index, connected = true, print = function(m) got[#got + 1] = p.index p.print(m) end}} end \
                 local r = storage.engineers[{engineer}] G.tell(r, 'a question', true) G.tell(r, 'no question') \
                 G.tell({{id = r.id, owner = 0, name = r.name}}, 'nobody to ask', true) W.owner_player = who rcon.print(table.concat(got, ' '))"
            ))
            .await?;
        Ok(out.trim().to_string())
    };
    toggle_window(server, bob, false).await?;
    check_eq!(C, asked(id).await?, ann.index.to_string(), "ann's asks ann");
    check_eq!(
        C,
        asked(their).await?,
        bob.index.to_string(),
        "bob's asks bob"
    );
    toggle_window(server, bob, true).await?;
    check_eq!(C, asked(their).await?, "", "read in its open window");
    if open {
        toggle_window(server, ann, true).await?;
    }
    bob.say("/ai only mine").await?;
    other
        .until(server, "bob's words at bob's app", 20.0, |f| {
            !got(f, "message", "text", "only mine").is_empty()
        })
        .await?;
    feed.poll().await?;
    check!(
        C,
        got(feed, "message", "text", "only mine").is_empty(),
        "not at ann's app"
    );
    super::taken::taken(server, ann, bob, feed, &mut other, id).await?;
    step(server, bob, "whose things are whose")?;
    let theirs: i64 = theirs.parse().map_err(|_| "bob's engineer")?;
    super::whose::whose(server, bob, feed, &mut other, id, theirs).await?;
    server.in_step(ann)?;
    server.in_step(bob)
}

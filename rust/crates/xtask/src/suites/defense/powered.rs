//! Turrets that need power: fortify and the artillery's guard put up laser turrets where a pole supplies them, and say so where
//! none does. `CASE=powered`.

use super::*;

/// The engineer at the middle with `gear`, a power source and `pole` beside the middle.
async fn powered_stage(server: &Server, gear: &str, pole: &str) -> R<()> {
    ground::cleared(server, gear, [90, 90, 91, 91]).await?;
    server
        .mod_lua(&format!(
            "storage.goals={{}} local s=game.surfaces[1] local f=storage.engineers[0].entity.force \
             s.create_entity{{name='electric-energy-interface',position={{0,2}},force=f}} s.create_entity{{name='{pole}',position={{0,0}},force=f}} rcon.print(1)"
        ))
        .await?;
    Ok(())
}

/// `ready/all` of the lasers, then the gun turrets standing.
async fn turrets(server: &Server) -> R<String> {
    server
        .mod_lua(
            "local e=storage.engineers[0].entity local s=e.surface local l=s.find_entities_filtered{name='laser-turret',force=e.force} local n=0 \
             for _,t in ipairs(l) do if t.energy>0 then n=n+1 end end rcon.print(n..'/'..#l..' '..s.count_entities_filtered{name='gun-turret',force=e.force})",
        )
        .await
        .map(|r| r.trim().to_string())
}

pub(super) async fn powered(server: &Server, feed: &mut Feed) -> R<()> {
    let case = "defense/powered";
    let ring = json!({"x": 0, "y": 0, "radius": 7, "turrets": 4, "walls": false});

    // Lasers only, a substation: four go up with power, and the report says they can fire.
    powered_stage(server, "{'laser-turret',8}", "substation").await?;
    let done = feed.count("job_done");
    tool(feed, "fortify", ring.clone()).await?;
    feed.until(server, "the lasers up", 240.0, |f| {
        f.count("job_done") > done
    })
    .await?;
    let result = feed
        .of("job_done")
        .last()
        .map(|e| e["data"]["result"].clone());
    let result = result.unwrap_or_default();
    check_eq!(
        case,
        turrets(server).await?,
        "4/4 0",
        "lasers standing: {result}"
    );
    let standing = result["turrets_standing"].as_array();
    check!(
        case,
        standing.is_some_and(|l| l.len() == 4 && l.iter().all(|t| t["ready"] == json!(true))),
        "the report has the four, able to fire: {result}"
    );

    // Power in the middle, the ring out of the pole's reach: it says so.
    let wide = json!({"x": 0, "y": 0, "radius": 10, "turrets": 4, "walls": false});
    powered_stage(server, "{'laser-turret',8}", "small-electric-pole").await?;
    let said = feed.game.tool("fortify", wide.clone()).await?;
    let text = format!("{}{}", said.error, said.result);
    check!(
        case,
        !said.ok && text.contains("power"),
        "no spot has power: {text}"
    );
    // With gun turrets in the pack too, they stand where the lasers can't.
    powered_stage(
        server,
        "{'laser-turret',8},{'gun-turret',4},{'firearm-magazine',100}",
        "small-electric-pole",
    )
    .await?;
    let done = feed.count("job_done");
    tool(feed, "fortify", wide).await?;
    feed.until(server, "the turrets up", 240.0, |f| {
        f.count("job_done") > done
    })
    .await?;
    check_eq!(case, turrets(server).await?, "0/0 4", "gun turrets instead");

    // The artillery's guard: a powered gun, lasers only; they go up round it and it fires.
    powered_stage(server, "{'laser-turret',8}", "substation").await?;
    server
        .mod_lua(
            "local s=game.surfaces[1] local f=storage.engineers[0].entity.force s.request_to_generate_chunks({300,0},2) s.force_generate_chunk_requests() \
             local a=s.create_entity{name='artillery-turret',position={4,-4},force=f} a.insert{name='artillery-shell',count=10} storage.test_arty=a \
             local n=s.create_entity{name='biter-spawner',position={150,0},force='enemy'} n.disabled_by_script=true rcon.print(a.valid and n.valid and 1 or 0)",
        )
        .await?;
    let fired = tool(
        feed,
        "defense",
        json!({"action": "artillery", "mode": "fire", "x": 150, "y": 0}),
    )
    .await?;
    println!("guarded fire: {fired}");
    let mut last = String::new();
    server
        .until("the lasers round the gun", 120.0, async || {
            last = turrets(server).await?;
            Ok((!last.starts_with("0/")).then_some(()))
        })
        .await
        .map_err(|e| format!("{e}: {last}: {fired}"))?;
    tool(feed, "stop", json!({})).await?;
    ground::cleared(server, "", [90, 90, 91, 91]).await?;
    server.mod_lua("storage.goals={} rcon.print(1)").await?;
    Ok(())
}

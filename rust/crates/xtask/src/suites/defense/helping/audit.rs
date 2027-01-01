//! Helping who it follows, what a reading of the code found (`CASE=helpinside`).
use super::*;

/// The cases of this file that were asked for.
pub(super) async fn cases(session: &Session) -> R<()> {
    if wanted("helpinside") {
        for second in [false, true] {
            session
                .server(
                    StartOptions::port(ports::DEFENSE_BYSTANDERS),
                    async |s: &Server| helpinside(s, second).await,
                )
                .await?;
        }
    }
    Ok(())
}

/// Who it follows hits them once more; whole again first, so that what is fired at them never ends the scene.
async fn they_hit(server: &Server) -> R<()> {
    modl(server, "for _,x in ipairs{storage.worm,storage.nest} do if x.valid then x.health=x.max_health end end rcon.print(1)").await?;
    modl(server, THEY_HIT).await?;
    let helping = modl(
        server,
        "rcon.print(tostring(mod('struck').helping(storage.engineers[0])~=nil))",
    )
    .await?;
    check_eq!(
        "defense/helpaudit",
        helping.trim(),
        "true",
        "it is helping them"
    );
    Ok(())
}

/// Helping begins with it inside the worm's reach, behind them: it walks out of it. `second`: another worm stands where the
/// straight way out leads, and it doesn't step into that one.
async fn helpinside(server: &Server, second: bool) -> R<()> {
    let more = format!(
        "local r,o=storage.engineers[0],storage.engineers[1] local e,f=r.entity,o.entity local s=e.surface \
         e.remove_item{{name='rocket-launcher'}} e.remove_item{{name='rocket',count=40}} f.teleport({{21,0}}) e.teleport({{18.5,0}}) \
         storage.nest.destroy() storage.nest=storage.worm \
         if {second} then storage.two=s.create_entity{{name='small-worm-turret',position={{2,-20}},force='enemy'}} storage.two.disabled_by_script=true end \
         rcon.print(1)"
    );
    let _feed = helped(server, "defense-helpinside", &more).await?;
    const AWAY: &str = "local e,U=storage.engineers[0].entity,mod('util') local w,t=storage.worm,storage.two \
        rcon.print(helpers.table_to_json{one=U.distance(e.position,w.position),reach=w.prototype.attack_parameters.range, \
        two=t and U.distance(e.position,t.position) or 999,two_reach=t and t.prototype.attack_parameters.range or 0})";
    let mut nearest_two = f64::MAX;
    for _ in 0..24 {
        they_hit(server).await?;
        wait_ticks(server, 15).await?;
        let got = modj(server, AWAY).await?;
        nearest_two = nearest_two
            .min(got["two"].as_f64().unwrap_or(0.0) - got["two_reach"].as_f64().unwrap_or(0.0));
    }
    let got = modj(server, AWAY).await?;
    println!("helpinside second={second}: {got} nearest to the second's range {nearest_two:.1}");
    check!(
        "defense/helpinside",
        got["one"].as_f64() > got["reach"].as_f64(),
        "out of the worm's reach (second {second}): {got}"
    );
    check!(
        "defense/helpinside",
        nearest_two > 0.0,
        "never into the other's reach: {nearest_two}"
    );
    Ok(())
}

//! What a run checks of a blocked keep-busy and of an idle decision.
use super::cases::{blocked_state, kb_probe};
use super::{lua_json, modlua, s, sleep_ms};
use crate::planets::World;
use crate::{R, check, check_eq, timing};
use engineer_core::wire;

/// A blocked run: more decisions tell nothing new and wake nothing more. A run that ends with work left is brought there:
/// with every technology off and the choice made again, keep-busy has nothing left to do.
pub(super) async fn blocked_dedupe(world: &World<'_>, log: &[String]) -> R<String> {
    const CASE: &str = "planet-goals/blocked-dedupe";
    let code = modlua("") + &kb_probe("");
    let told = log
        .iter()
        .filter(|x| x.starts_with("I need something from another planet"))
        .count();
    let distinct: std::collections::HashSet<&String> = log
        .iter()
        .filter(|x| x.starts_with("I need something"))
        .collect();
    check_eq!(
        CASE,
        distinct.len(),
        told,
        "a request told once ({told} lines)"
    );
    let mut before = lua_json(world, &code).await?;
    if !blocked_state(&before["state"]) {
        world
            .lua(
                &(modlua(r#"M.MS = mod('milestones')"#)
                    + "for _, t in pairs(game.forces.player.technologies) do t.enabled = false end M.MS.forget(0, true) rcon.print(1)"),
            )
            .await?;
        for _ in 0..60 {
            sleep_ms(500).await;
            before = lua_json(world, &code).await?;
            if blocked_state(&before["state"]) {
                break;
            }
        }
    }
    check!(
        CASE,
        blocked_state(&before["state"]),
        "keep-busy is blocked: {}",
        wire::stringify(&before)
    );
    sleep_ms(4000).await; // (about 80 game seconds at SPEED 20: dozens of decisions)
    let after = lua_json(world, &code).await?;
    check_eq!(
        CASE,
        after["events"],
        before["events"],
        "no more wake events while blocked ({} -> {})",
        wire::stringify(&before["events"]),
        wire::stringify(&after["events"])
    );
    check_eq!(
        CASE,
        after["told"],
        before["told"],
        "nothing more told while blocked ({} -> {})",
        s(&before["told"]),
        s(&after["told"])
    );
    check_eq!(
        CASE,
        after["state"],
        before["state"],
        "still blocked the same way"
    );
    Ok(format!(
        "blocked ({}: {}); over more decisions no new events ({}), {told} request line(s)",
        s(&after["state"]),
        s(&after["reason"]),
        wire::stringify(&after["events"])
    ))
}

pub(super) async fn idle_decision(world: &World<'_>, log: &[String]) -> R<String> {
    // (`STICK` ms: the yardstick's one piece, for a call under a millisecond.)
    const STICK: f64 = 0.67;
    let prof = world
        .lua(
            &(modlua(r#"M.MS = mod('milestones') M.A = mod('autopilot') M.G = mod('goals')"#)
                + &timing::yard(STICK)
                + concat!(
                    r#"local rec = storage.engineers[0] local c = M.A.search_center(rec) M.MS.current(rec, c, M.G.list(0)) "#,
                    r#"local p = helpers.create_profiler() local _, read = M.MS.current(rec, c, M.G.list(0)) p.stop() rcon.print({"", read and "read " or "cached ", p})"#,
                )),
        )
        .await?;
    let samples = timing::sections(&prof, "cached ").concat();
    crate::check!(
        "planet-goals/idle-decision",
        !samples.is_empty(),
        "an unchanged idle decision reuses the cached choice ({prof})"
    );
    let ms = timing::paced("planet-goals idle decision", STICK, &samples)
        .first()
        .copied()
        .unwrap_or(f64::NAN);
    crate::timing::limit(
        "planet-goals/idle-decision",
        ms < 1.0,
        format!("the cached choice is reused cheaply ({prof})"),
    )?;
    Ok(format!(
        "idle decision: cached, {ms:.3} ms; {}",
        blocked_dedupe(world, log).await?
    ))
}

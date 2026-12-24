//! Settings changed while the app runs.
use super::*;

/// (A) and (B) of smoke_settings.rs against the live app: the fake model's requests and the app's log are what is read.
pub(super) async fn settings_in_a_live_session(
    server: &Server,
    config_path: &Path,
    home: &Path,
    output: &Arc<Mutex<Vec<u8>>>,
    app: &Arc<crate::cleanup::Owned>,
    aie: &impl AsyncFn(&str, Value) -> R<Value>,
    report: &mut Report,
) -> R<()> {
    use crate::smoke_settings::{
        EARLY, LATER, conversation, hold, mentioning, reserve, save_context,
    };
    let log = || String::from_utf8_lossy(&output.lock().unwrap()).into_owned();
    let count = |what: &str| log().matches(what).count();
    let last_reserve = || {
        // (Not the warm-up, which asks for one token.)
        REQUESTS
            .lock()
            .unwrap()
            .iter()
            .rev()
            .find_map(|r| r["max_tokens"].as_i64().filter(|m| *m > 1))
    };
    report.step = "the reserve of the first context";
    // (A) Before: the reserve of the 32,768 the config was written with.
    need(last_reserve() == Some(reserve(32768)))?;
    report.step = "a torn config.json changes nothing";
    // A file torn in half (a writer that doesn't rename) changes nothing for longer than a look takes (5 s).
    let whole = std::fs::read_to_string(config_path).map_err(|e| e.to_string())?;
    std::fs::write(config_path, &whole[..whole.len() / 2]).map_err(|e| e.to_string())?;
    tokio::time::sleep(Duration::from_secs(12)).await;
    need(count("saved settings") == 0)?;
    std::fs::write(config_path, &whole).map_err(|e| e.to_string())?;
    report.step = "the saved context is taken";
    // Saved whole with another context while a session runs: said once, applied between turns, the room told.
    save_context(config_path, 65536)?;
    server
        .until_every(
            "the saved context taken",
            40.0,
            Duration::from_millis(500),
            async || {
                if app.has_exited() {
                    return Err("the app exited".into());
                }
                Ok((count("settings applied; about") >= 1).then_some(()))
            },
        )
        .await?;
    need(count("its saved settings") == 1)?;
    report.step = "the next request has the new reserve";
    let before = REQUESTS.lock().unwrap().len();
    need(aie("test_message", json!({"text": "Say hello once more."})).await?["ok"] == true)?;
    server
        .until_every(
            "the next request",
            60.0,
            Duration::from_millis(250),
            async || Ok((REQUESTS.lock().unwrap().len() > before).then_some(())),
        )
        .await?;
    need(last_reserve() == Some(reserve(65536)))?;
    report.step = "not applied again";
    // Not applied again: the app's own switch isn't read back as the owner's change.
    tokio::time::sleep(Duration::from_secs(12)).await;
    need(count("its saved settings") == 1 && count("settings applied; about") == 1)?;

    // (B) The save holds the first turn's stamp: an older save, as the mod answers it at the next poll (nothing needs to begin).
    report.step = "an older save is found at the poll";
    let newest = conversation(home)?["line"].as_i64().ok_or("no line")?;
    let first = conversation(home)?["turns"][0][1]
        .as_i64()
        .ok_or("no first turn")?;
    need(newest != first)?;
    let found = count("an older save was loaded");
    need(server.mod_lua(&hold(first)).await?.contains("held"))?;
    server
        .until_every(
            "the older save found",
            30.0,
            Duration::from_millis(500),
            async || Ok((count("an older save was loaded") > found).then_some(())),
        )
        .await?;
    report.step = "the next request says so and leaves the later turns out";
    let mark = REQUESTS.lock().unwrap().len();
    need(aie("test_message", json!({"text": "Where were we?"})).await?["ok"] == true)?;
    server
        .until_every(
            "the request after the older save",
            60.0,
            Duration::from_millis(250),
            async || Ok((REQUESTS.lock().unwrap().len() > mark).then_some(())),
        )
        .await?;
    let after: Vec<Value> = REQUESTS.lock().unwrap()[mark..].to_vec();
    need(!mentioning(&after, "[Older save]").is_empty())?;
    need(
        mentioning(&after, EARLY)
            .iter()
            .any(|r| r.to_string().contains("Where were we?")),
    )?;
    need(mentioning(&after, LATER).is_empty())?;
    need(mentioning(&after, "Say hello once more.").is_empty())?;
    // The newer save loaded again (the mod holds the stamp of the line's old end): its turns come back.
    report.step = "the newer save brings its turns back";
    let found = count("an older save was loaded");
    need(server.mod_lua(&hold(newest)).await?.contains("held"))?;
    server
        .until_every(
            "the newer save found",
            30.0,
            Duration::from_millis(500),
            async || Ok((count("an older save was loaded") > found).then_some(())),
        )
        .await?;
    let mark = REQUESTS.lock().unwrap().len();
    need(aie("test_message", json!({"text": "And now?"})).await?["ok"] == true)?;
    server
        .until_every(
            "the request after the newer save",
            60.0,
            Duration::from_millis(250),
            async || Ok((REQUESTS.lock().unwrap().len() > mark).then_some(())),
        )
        .await?;
    let back: Vec<Value> = REQUESTS.lock().unwrap()[mark..].to_vec();
    need(!mentioning(&back, "Say hello once more.").is_empty())?;
    need(mentioning(&back, "Where were we?").is_empty())?;
    Ok(())
}

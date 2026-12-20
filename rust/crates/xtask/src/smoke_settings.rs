//! The two live-session checks of `cargo xtask smoke-app` with the fake model (`SMOKE_FAKE_MODEL=1`):
//! (A) a context saved in config.json while the app runs reaches the running session (the next request's reserve changes, the log
//! says it with the new room) and isn't applied again; (B) a conversation that had reached a game tick the game is now before (what
//! loading an older save looks like from the app) is found out: the turn's request says so and leaves the later turns out.
use crate::R;
use serde_json::{Value, json};
use std::path::Path;

/// What the seeded conversation's first turn (tick 1: it happened) and second (tick 900,000,000: it didn't) asked.
pub(crate) const EARLY: &str = "SEEDED-EARLY-REQUEST";
pub(crate) const LATER: &str = "SEEDED-LATER-REQUEST";

/// The conversation file of the test owner's engineer, as the app writes its own, before the app has an engineer.
pub(crate) fn seed(home: &Path, session: &str) -> R<()> {
    let turn = |text: &str| json!({"role": "user", "content": [{"type": "text", "text": format!("[Your owner says] {text}")}]});
    let said =
        |text: &str| json!({"role": "assistant", "content": [{"type": "text", "text": text}]});
    let saved = json!({
        "format": "plain",
        "messages": [turn(EARLY), said("Done early."), turn(LATER), said("Done later.")],
        "spoken": [
            {"at": 0, "text": format!("[Your owner says] {EARLY}")},
            {"at": 2, "text": format!("[Your owner says] {LATER}")},
        ],
        "ticks": [[0, 1], [2, 900_000_000]],
    });
    let dir = home.join("conversations");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let path = dir.join(format!(
        "{}.json",
        engineer_core::paths::engineer_key(session, 0, 0)
    ));
    std::fs::write(&path, saved.to_string()).map_err(|e| format!("{}: {e}", path.display()))
}

/// config.json with the local model's context changed, written the way the app writes it (a private temporary file renamed over
/// the old one), so a reader never sees half of it.
pub(crate) fn save_context(config_path: &Path, context: i64) -> R<()> {
    let text = std::fs::read_to_string(config_path).map_err(|e| e.to_string())?;
    let mut config: Value = serde_json::from_str(&text).map_err(|e| e.to_string())?;
    config["local"]["context"] = json!(context);
    let pretty = serde_json::to_string_pretty(&config).map_err(|e| e.to_string())?;
    engineer_core::fsx::write_atomic(
        config_path,
        pretty.as_bytes(),
        engineer_core::fsx::Mode::Private,
    )
}

/// The reserve (`max_tokens`) a model with `context` tokens and thinking off is asked for.
pub(crate) fn reserve(context: i64) -> i64 {
    engineer_core::agent::local_output_tokens(context, false)
}

/// The request bodies of the fake model that mention `text`.
pub(crate) fn mentioning<'a>(requests: &'a [Value], text: &str) -> Vec<&'a Value> {
    requests
        .iter()
        .filter(|r| r.to_string().contains(text))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_seed_is_a_conversation_the_app_loads_and_finds_older_than_the_game() {
        let dir = std::env::temp_dir().join(format!("aie-smoke-seed-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        seed(&dir, "abc-0").unwrap();
        let file = dir.join("conversations").join("abc-0-o0-e0.json");
        let saved: Value = serde_json::from_str(&std::fs::read_to_string(file).unwrap()).unwrap();
        assert_eq!(saved["messages"].as_array().unwrap().len(), 4);
        assert_eq!(saved["ticks"], json!([[0, 1], [2, 900_000_000]]));
        // A context saved over it keeps everything else and leaves no temporary file.
        let config = dir.join("config.json");
        std::fs::write(
            &config,
            r#"{"provider":"local","local":{"model":"m","context":16384}}"#,
        )
        .unwrap();
        save_context(&config, 65536).unwrap();
        let after: Value =
            serde_json::from_str(&std::fs::read_to_string(&config).unwrap()).unwrap();
        assert_eq!(
            (
                after["local"]["context"].clone(),
                after["local"]["model"].clone()
            ),
            (json!(65536), json!("m"))
        );
        assert_eq!(reserve(16384), 2048);
        assert_eq!(reserve(65536), 8192);
        let _ = std::fs::remove_dir_all(&dir);
    }
}

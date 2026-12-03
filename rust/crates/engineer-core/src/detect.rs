//! The pure parts of app/src/detect.ts (the model lists a server or a coding CLI reports). Provider discovery and the
//! background catalog come with the runner.
use crate::config::trim_url;
use serde_json::Value;

/// The longest model list taken from one provider.
pub const MAX_PER_PROVIDER: usize = 60;

/// What Claude Code's `--model` accepts as an alias.
pub const CLAUDE_CODE_MODELS: [&str; 3] = ["sonnet", "opus", "haiku"];

/// The address a server's model list is asked at: `<base>/v1/models` (a base that already ends in /v1 isn't doubled).
pub fn models_url(url: &str) -> String {
    let base = trim_url(url);
    if base.ends_with("/v1") {
        format!("{base}/models")
    } else {
        format!("{base}/v1/models")
    }
}

fn dedup_cut(ids: impl Iterator<Item = String>) -> Vec<String> {
    let mut out: Vec<String> = vec![];
    for id in ids {
        if !out.contains(&id) {
            out.push(id);
        }
    }
    out.truncate(MAX_PER_PROVIDER);
    out
}

/// The ids in a `/v1/models` answer, in its order, de-duplicated and cut. Anything else is no list.
pub fn parse_model_list(body: &Value) -> Vec<String> {
    let Some(data) = body.get("data").and_then(Value::as_array) else {
        return vec![];
    };
    dedup_cut(
        data.iter()
            .filter_map(|m| m.get("id").and_then(Value::as_str))
            .filter(|id| !id.is_empty() && id.encode_utf16().count() <= 200)
            .map(String::from),
    )
}

/// The slugs in `codex debug models` (a JSON catalog): the ones it lists to pick from, else every one.
pub fn parse_codex_models(text: &str) -> Vec<String> {
    let Ok(value) = serde_json::from_str::<Value>(text) else {
        return vec![];
    };
    let list: Vec<&Value> = value
        .get("models")
        .and_then(Value::as_array)
        .map(|a| a.iter().collect())
        .unwrap_or_default();
    let slugs = |shown: bool| -> Vec<String> {
        list.iter()
            .filter(|m| m.get("slug").is_some_and(Value::is_string))
            .filter(|m| {
                !shown
                    || m.get("visibility")
                        .is_none_or(|v| v.is_null() || v == "list")
            })
            .map(|m| m["slug"].as_str().unwrap().to_string())
            .collect()
    };
    let picked = slugs(true);
    dedup_cut(
        if picked.is_empty() {
            slugs(false)
        } else {
            picked
        }
        .into_iter(),
    )
}

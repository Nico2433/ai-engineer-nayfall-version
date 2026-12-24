//! `opencode auth list`: the one command line and the one reading of it (who is signed in to what).
use super::resolve::run_stdout;
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::Path;
use std::time::Duration;

/// A provider as OpenCode lists it (ids and labels: no key).
#[derive(Clone, Debug, PartialEq)]
pub struct Provider {
    pub id: String,
    pub name: String,
    /// It has a saved connection. A provider merely listed isn't signed in to.
    pub signed_in: bool,
    /// The saved connections that can be removed (those with an id).
    pub credentials: Vec<String>,
}

/// None when the output isn't the JSON list (which is not the same as an empty one): a message or an error is never read
/// as a provider's name.
pub fn parse_auth_list(out: &str) -> Option<Vec<Provider>> {
    let list = serde_json::from_str::<Value>(out.trim()).ok()?;
    let providers = list.as_array()?.iter().filter_map(|i| {
        let id = i["id"].as_str().or_else(|| i["name"].as_str())?;
        let connections = i["connections"].as_array().map_or(&[][..], Vec::as_slice);
        Some(Provider {
            id: id.to_string(),
            name: i["name"].as_str().unwrap_or(id).to_string(),
            signed_in: !connections.is_empty(),
            credentials: connections
                .iter()
                .filter_map(|c| c["id"].as_str().map(String::from))
                .collect(),
        })
    });
    Some(providers.collect())
}

/// What `opencode auth list` prints, run with `env` in `cwd`: None when it couldn't be run or failed.
pub fn auth_list_output(path: &Path, env: &BTreeMap<String, String>, cwd: &Path) -> Option<String> {
    run_stdout(
        path,
        &["auth", "list", "--format", "json", "--standalone"],
        env,
        cwd,
        Duration::from_secs(30),
    )
    .filter(|(code, _)| *code == 0)
    .map(|(_, out)| out)
}

/// The providers signed in to: None when the list couldn't be read.
pub fn signed_in(out: &str) -> Option<Vec<Provider>> {
    let mut providers = parse_auth_list(out)?;
    providers.retain(|p| p.signed_in);
    Some(providers)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_provider_is_signed_in_to_only_with_a_saved_connection_and_anything_but_json_is_no_list() {
        let out = r#"[{"name":"OpenRouter","id":"x","connections":[{"id":"c"},{}]},
            {"id":"anthropic"},{"name":"A","connections":[]},{"name":"B","connections":[{}]}]"#;
        let signed: Vec<(String, usize)> = signed_in(out)
            .unwrap()
            .into_iter()
            .map(|p| (p.name, p.credentials.len()))
            .collect();
        assert_eq!(signed, [("OpenRouter".into(), 1), ("B".into(), 0)]);
        assert_eq!(parse_auth_list("[]"), Some(vec![]));
        for not_json in [
            "No authenticated integrations",
            "OpenCode Go\nOpenRouter\n",
            "Error: boom",
            "[{\"name\":",
            "{\"name\":\"x\"}",
        ] {
            assert_eq!(parse_auth_list(not_json), None, "{not_json}");
        }
    }
}

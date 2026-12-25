//! A hint in a mod file that names a tool with an argument (`craft recipe=…`) names one the tool takes.
use serde_json::Value;
use std::collections::BTreeMap;

const CATALOG: &str = include_str!("../suites/mod_catalog.json");

/// (Tool, its arguments), from the catalog's snapshot.
pub(super) fn tools() -> crate::R<BTreeMap<String, Vec<String>>> {
    let list: Vec<Value> =
        serde_json::from_str(CATALOG).map_err(|e| format!("mod_catalog.json: {e}"))?;
    Ok(list
        .iter()
        .filter_map(|t| {
            let args = t["input_schema"]["properties"].as_object();
            Some((
                t["name"].as_str()?.to_string(),
                args.map(|a| a.keys().cloned().collect())
                    .unwrap_or_default(),
            ))
        })
        .collect())
}

/// Each `tool [action] arg=` in a string of `line` (as `lua_lines` gives it) whose tool has no such argument.
pub(super) fn wrong(line: &str, tools: &BTreeMap<String, Vec<String>>) -> Vec<String> {
    let hint = crate::js_regex!(r"\b([a-z_]+)(?: (?:[a-z]+ ){0,2}|\()([a-z_]+)=");
    crate::js_regex!(r#""(?:[^"\\]|\\.)*""#)
        .find_iter(line)
        .flat_map(|text| hint.captures_iter(text.as_str()))
        .filter(|c| {
            tools
                .get(&c[1])
                .is_some_and(|a| !a.iter().any(|a| *a == c[2]))
        })
        .map(|c| format!("`{}` takes no `{}`", &c[1], &c[2]))
        .collect()
}

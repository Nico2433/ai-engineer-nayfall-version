//! `cargo xtask mod-api [--write|--check|--keys]`: the exported surface of every module under `mod/scripts`, from a running game.
//! `--write` records `basename -> {key: type}` in fixtures/mod-api.json; `--check` fails on a key that went missing or changed type
//! (new keys are only reported); `--keys` prints the `package.loaded` keys as the game has them.
use crate::R;
use crate::harness::with_server;
use crate::server::{Server, StartOptions, root};
use crate::suites::ports;
use serde_json::{Map, Value};
use std::collections::BTreeMap;

const FIXTURE: &str = "crates/xtask/fixtures/mod-api.json";

/// Lua: every string key of `package.loaded` (one per line).
const KEYS: &str = "local t = {} for k, v in pairs(package.loaded) do t[#t + 1] = tostring(k) .. ' ' .. type(v) end table.sort(t) rcon.print(table.concat(t, '\\n'))";

/// Lua: `{key = {name = type}}` for every module under scripts. A function-valued module is reported as `{["<call>"] = "function"}`.
const DUMP: &str = "local out = {} for k, v in pairs(package.loaded) do if type(k) == 'string' and (k:find('scripts[./]') == 1 or k:find('[/]scripts[./]')) then local m = {} if type(v) == 'table' then for n, x in pairs(v) do if type(n) == 'string' then m[n] = type(x) end end else m['<module>'] = type(v) end out[k] = m end end rcon.print(helpers.table_to_json(out))";

/// `basename -> {key: type}` for the scripts modules of the current mod, from a started server.
async fn dump(server: &Server) -> R<BTreeMap<String, BTreeMap<String, String>>> {
    let text = server.mod_lua(DUMP).await?;
    let v: Value = serde_json::from_str(&text).map_err(|e| {
        format!(
            "not JSON ({e}): {}",
            text.chars().take(300).collect::<String>()
        )
    })?;
    let mut out: BTreeMap<String, BTreeMap<String, String>> = BTreeMap::new();
    let Value::Object(mods) = v else {
        return Err("no modules".into());
    };
    for (key, members) in mods {
        let base = key
            .trim_end_matches(".lua")
            .rsplit(['.', '/'])
            .next()
            .unwrap_or(&key)
            .to_string();
        let mut m = BTreeMap::new();
        if let Value::Object(o) = members {
            for (n, t) in o {
                m.insert(n, t.as_str().unwrap_or("?").to_string());
            }
        }
        if out.insert(base.clone(), m).is_some() {
            return Err(format!("two modules named {base}"));
        }
    }
    Ok(out)
}

pub async fn run(args: &[&str]) -> R<()> {
    let mode = args.first().copied().unwrap_or("--check");
    if !["--write", "--check", "--keys"].contains(&mode) {
        return Err("usage: cargo xtask mod-api [--write|--check|--keys]".into());
    }
    let path = root().join("rust").join(FIXTURE);
    with_server(
        "mod-api",
        StartOptions::port(ports::MODAPI),
        async |server: &Server| {
            server.lua("rcon.print(1)").await?;
            if mode == "--keys" {
                println!("{}", server.mod_lua(KEYS).await?);
                return Ok(());
            }
            let now = dump(server).await?;
            if mode == "--write" {
                let mut obj = Map::new();
                for (k, m) in &now {
                    let members: Map<String, Value> = m
                        .iter()
                        .map(|(n, t)| (n.clone(), Value::from(t.clone())))
                        .collect();
                    obj.insert(k.clone(), Value::Object(members));
                }
                let text =
                    serde_json::to_string_pretty(&Value::Object(obj)).map_err(|e| e.to_string())?;
                std::fs::write(&path, text + "\n").map_err(|e| e.to_string())?;
                println!("mod-api: wrote {} modules to {}", now.len(), path.display());
                return Ok(());
            }
            let text = std::fs::read_to_string(&path)
                .map_err(|e| format!("{}: {e} (cargo xtask mod-api --write)", path.display()))?;
            let old: BTreeMap<String, BTreeMap<String, String>> =
                serde_json::from_str(&text).map_err(|e| e.to_string())?;
            let (mut bad, mut added) = (vec![], vec![]);
            for (base, members) in &old {
                let Some(cur) = now.get(base) else {
                    bad.push(format!("module {base} is gone"));
                    continue;
                };
                for (n, t) in members {
                    match cur.get(n) {
                        None => bad.push(format!("{base}.{n} is missing")),
                        Some(c) if c != t => bad.push(format!("{base}.{n}: {t} became {c}")),
                        _ => {}
                    }
                }
                for n in cur.keys().filter(|n| !members.contains_key(*n)) {
                    added.push(format!("{base}.{n}"));
                }
            }
            for base in now.keys().filter(|b| !old.contains_key(*b)) {
                added.push(format!("module {base}"));
            }
            if !added.is_empty() {
                println!("mod-api: new (not a failure): {}", added.join(", "));
            }
            if !bad.is_empty() {
                return Err(format!(
                    "mod-api: {} change(s):\n  {}",
                    bad.len(),
                    bad.join("\n  ")
                ));
            }
            println!("mod-api: {} modules match", old.len());
            Ok(())
        },
    )
    .await
}

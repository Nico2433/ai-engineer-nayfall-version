//! Every event the mod sends carries what `core/event_queue.lua`'s `FIELDS` says its kind always has, so the app never
//! has to make up a place or an arm the game didn't name.
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

fn scripts() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../mod/scripts")
}

fn lua_files(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            lua_files(&path, out);
        } else if path.extension().is_some_and(|e| e == "lua") {
            out.push(path);
        }
    }
}

/// `text` cut at the commas of its own level, up to the bracket that closes it.
fn split(text: &str) -> Vec<String> {
    let (mut out, mut part, mut depth, mut quote) = (Vec::new(), String::new(), 0u32, None);
    for c in text.chars() {
        match (quote, c) {
            (Some(q), c) if c == q => quote = None,
            (Some(_), _) => {}
            (None, '"' | '\'') => quote = Some(c),
            (None, '(' | '{' | '[') => depth += 1,
            (None, ')' | '}' | ']') if depth == 0 => break,
            (None, ')' | '}' | ']') => depth -= 1,
            (None, ',') if depth == 0 => {
                out.push(std::mem::take(&mut part));
                continue;
            }
            _ => {}
        }
        part.push(c);
    }
    out.push(part);
    out.iter().map(|p| p.trim().to_string()).collect()
}

fn required() -> BTreeMap<String, Vec<String>> {
    let text = std::fs::read_to_string(scripts().join("core/event_queue.lua")).unwrap();
    let start = text.find("M.FIELDS = {").expect("M.FIELDS") + "M.FIELDS = {".len();
    split(&text[start..])
        .iter()
        .filter_map(|entry| entry.split_once('='))
        .map(|(kind, list)| {
            let fields = list
                .split('"')
                .skip(1)
                .step_by(2)
                .map(String::from)
                .collect();
            (kind.trim().to_string(), fields)
        })
        .collect()
}

/// The kinds a sender's first argument can name: the literal, or each branch of `a and "x" or "y"`.
fn kinds(expr: &str) -> Vec<String> {
    if let Some(literal) = expr.strip_prefix('"') {
        return vec![literal.trim_end_matches('"').to_string()];
    }
    ["and \"", "or \""]
        .iter()
        .flat_map(|word| expr.split(word).skip(1))
        .filter_map(|rest| rest.split('"').next())
        .map(String::from)
        .collect()
}

#[test]
fn every_sender_names_the_fields_of_its_kind() {
    let required = required();
    let mut files = Vec::new();
    lua_files(&scripts(), &mut files);
    let (mut wrong, mut sent) = (Vec::new(), 0);
    for file in files {
        let text = std::fs::read_to_string(&file).unwrap();
        for (at, _) in text.match_indices("util.emit(") {
            let line = text[..at].matches('\n').count() + 1;
            let here = format!("{}:{line}", file.strip_prefix(scripts()).unwrap().display());
            if text[..at]
                .rsplit('\n')
                .next()
                .unwrap()
                .trim_start()
                .starts_with("--")
                || text[..at].rsplit('\n').next().unwrap().contains("(--")
            {
                continue;
            }
            let args = split(&text[at + "util.emit(".len()..]);
            let kinds = kinds(&args[1]);
            if kinds.is_empty() {
                wrong.push(format!("{here}: no literal kind in {}", args[1]));
                continue;
            }
            sent += 1;
            let keys: Option<Vec<String>> =
                args.get(2).and_then(|t| t.strip_prefix('{')).map(|inner| {
                    split(inner)
                        .iter()
                        .filter_map(|f| f.split_once('='))
                        .map(|(k, _)| k.trim().to_string())
                        .collect()
                });
            for kind in kinds {
                let Some(fields) = required.get(&kind) else {
                    wrong.push(format!("{here}: {kind} isn't in FIELDS"));
                    continue;
                };
                // (A chat message's table is made by its callers: its one field is put there first.)
                let Some(keys) = &keys else {
                    if kind != "message" {
                        wrong.push(format!(
                            "{here}: {kind} isn't sent with a table written here"
                        ));
                    }
                    continue;
                };
                for field in fields.iter().filter(|f| !keys.contains(f)) {
                    wrong.push(format!("{here}: {kind} without {field}"));
                }
            }
        }
    }
    assert!(sent > 30, "only {sent} senders found");
    assert!(wrong.is_empty(), "\n{}", wrong.join("\n"));
}

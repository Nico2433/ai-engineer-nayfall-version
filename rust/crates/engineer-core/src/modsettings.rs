//! Factorio's mod-settings.dat: a version header and a property tree (wiki: Mod settings file format, Property tree).
//! No command-line flag sets a startup setting, so a test writes this into its mods folder before `--create`
//! (port of the former scripts/mod-settings.ts).
use std::collections::BTreeMap;

#[derive(Clone, Debug, PartialEq)]
pub enum StartupValue {
    Text(String),
    Number(f64),
    Bool(bool),
}

enum Tree<'a> {
    Value(&'a StartupValue),
    Dict(Vec<(String, Tree<'a>)>),
}

fn text(out: &mut Vec<u8>, s: &str) {
    // A string: "empty" flag (0), then its length (one byte under 255, else 255 and a 32-bit length), then UTF-8.
    out.push(0);
    if s.len() < 255 {
        out.push(s.len() as u8);
    } else {
        out.push(255);
        out.extend_from_slice(&(s.len() as u32).to_le_bytes());
    }
    out.extend_from_slice(s.as_bytes());
}

// Each value: its type, the "any type" flag (0), then the data.
fn value(out: &mut Vec<u8>, v: &Tree) {
    match v {
        Tree::Dict(entries) => {
            out.extend_from_slice(&[5, 0]);
            out.extend_from_slice(&(entries.len() as u32).to_le_bytes());
            for (k, inner) in entries {
                text(out, k);
                value(out, inner);
            }
        }
        Tree::Value(StartupValue::Bool(b)) => out.extend_from_slice(&[1, 0, *b as u8]),
        Tree::Value(StartupValue::Number(n)) => {
            out.extend_from_slice(&[2, 0]);
            out.extend_from_slice(&n.to_le_bytes());
        }
        Tree::Value(StartupValue::Text(s)) => {
            out.extend_from_slice(&[3, 0]);
            text(out, s);
        }
    }
}

/// `version`: "major.minor.patch" of the game (data/base/info.json). The build number is written as 0, which the game
/// accepts. `startup`: setting name -> value (written sorted by name); the runtime sections are left empty.
pub fn encode_mod_settings(
    version: &str,
    startup: &BTreeMap<String, StartupValue>,
) -> Result<Vec<u8>, String> {
    let parts: Vec<u16> = version
        .split('.')
        .map(|p| p.parse::<u16>())
        .collect::<Result<_, _>>()
        .map_err(|_| format!("Bad game version {version}"))?;
    if parts.len() != 3 {
        return Err(format!("Bad game version {version}"));
    }
    let mut out = vec![];
    for n in parts.iter().chain([&0u16]) {
        out.extend_from_slice(&n.to_le_bytes());
    }
    out.push(0);
    // (A BTreeMap is sorted by byte order, as the TS sorts by code unit: the same for ASCII setting names.)
    let settings = startup
        .iter()
        .map(|(k, v)| {
            (
                k.clone(),
                Tree::Dict(vec![("value".into(), Tree::Value(v))]),
            )
        })
        .collect();
    let root = Tree::Dict(vec![
        ("startup".into(), Tree::Dict(settings)),
        ("runtime-global".into(), Tree::Dict(vec![])),
        ("runtime-per-user".into(), Tree::Dict(vec![])),
    ]);
    value(&mut out, &root);
    Ok(out)
}

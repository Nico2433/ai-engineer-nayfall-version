//! The formats the conversation files, the model requests and the mod's messages are written in: JavaScript-style UTF-16
//! string lengths and slices, `JSON.stringify` / `JSON.parse` number formatting, and the 16-hex-digit digests. Files and
//! requests written by earlier versions of the app load and compare byte for byte.
use serde_json::{Map, Number, Value};
use sha2::{Digest, Sha256};

/// `string.length`.
pub fn len(s: &str) -> usize {
    s.encode_utf16().count()
}

/// `string.slice(from, to)` with UTF-16 indexes (negative counts from the end, as in JS). A cut through a surrogate pair
/// leaves a lone surrogate in JS; here it becomes U+FFFD.
pub fn slice(s: &str, from: isize, to: Option<isize>) -> String {
    let units: Vec<u16> = s.encode_utf16().collect();
    let n = units.len() as isize;
    let norm = |i: isize| if i < 0 { (n + i).max(0) } else { i.min(n) };
    let (a, b) = (norm(from), norm(to.unwrap_or(n)));
    if a >= b {
        return String::new();
    }
    String::from_utf16_lossy(&units[a as usize..b as usize])
}

/// `a.lastIndexOf(b)` in UTF-16 units (-1 when absent).
pub fn last_index_of(s: &str, needle: &str) -> isize {
    let h: Vec<u16> = s.encode_utf16().collect();
    let n: Vec<u16> = needle.encode_utf16().collect();
    if n.len() > h.len() {
        return -1;
    }
    (0..=h.len() - n.len())
        .rev()
        .find(|&i| h[i..i + n.len()] == n[..])
        .map(|i| i as isize)
        .unwrap_or(-1)
}

/// Whole-valued floats become integers, as `JSON.parse` then `JSON.stringify` would print them.
pub fn normalize(v: &mut Value) {
    match v {
        Value::Number(n) => {
            if n.is_f64() {
                let f = n.as_f64().unwrap();
                if f.fract() == 0.0 && f.abs() < 9.007_199_254_740_992e15 {
                    *v = Value::Number(Number::from(f as i64));
                }
            }
        }
        Value::Array(a) => a.iter_mut().for_each(normalize),
        Value::Object(o) => o.values_mut().for_each(normalize),
        _ => {}
    }
}

/// `JSON.parse`.
pub fn parse(text: &str) -> Result<Value, serde_json::Error> {
    let mut v: Value = serde_json::from_str(text)?;
    normalize(&mut v);
    Ok(v)
}

/// `JSON.stringify(value)`.
pub fn stringify(v: &Value) -> String {
    serde_json::to_string(v).unwrap()
}

/// The same value with object keys sorted, recursively.
pub fn canonical(v: &Value) -> Value {
    match v {
        Value::Array(a) => Value::Array(a.iter().map(canonical).collect()),
        Value::Object(o) => {
            let mut keys: Vec<&String> = o.keys().collect();
            keys.sort_by(|a, b| a.encode_utf16().cmp(b.encode_utf16()));
            let mut out = Map::new();
            for k in keys {
                out.insert(k.clone(), canonical(&o[k]));
            }
            Value::Object(out)
        }
        other => other.clone(),
    }
}

/// `createHash("sha256").update(text).digest("hex").slice(0, 16)`.
pub fn digest16(parts: &[&str]) -> String {
    let mut h = Sha256::new();
    for p in parts {
        h.update(p.as_bytes());
    }
    let hex: String = h.finalize().iter().map(|b| format!("{b:02x}")).collect();
    hex[..16].to_string()
}

/// A JSON number as JS prints it in a template string (`${n}`), or "undefined".
pub fn show(v: Option<&Value>) -> String {
    match v {
        None => "undefined".into(),
        Some(Value::String(s)) => s.clone(),
        Some(Value::Number(n)) => match n.as_f64() {
            Some(f) if n.is_f64() && f.fract() == 0.0 => format!("{}", f as i64),
            _ => n.to_string(),
        },
        Some(other) => other.to_string(),
    }
}

/// `Number.isInteger` on a JSON value.
pub fn is_integer(v: &Value) -> bool {
    match v {
        Value::Number(n) => {
            n.is_i64() || n.is_u64() || n.as_f64().is_some_and(|f| f.fract() == 0.0)
        }
        _ => false,
    }
}

/// A JSON value as JavaScript prints it inside a template string (`${value}`); `None` is `undefined`.
pub fn display(v: Option<&Value>) -> String {
    match v {
        None => "undefined".into(),
        Some(Value::Null) => "null".into(),
        Some(Value::String(s)) => s.clone(),
        Some(Value::Array(a)) => a
            .iter()
            .map(|e| {
                if e.is_null() {
                    String::new()
                } else {
                    display(Some(e))
                }
            })
            .collect::<Vec<_>>()
            .join(","),
        Some(Value::Object(_)) => "[object Object]".into(),
        other => show(other),
    }
}

/// `JSON.stringify(v)` where a missing value is `undefined` (printed as "undefined" in a template).
pub fn stringify_opt(v: Option<&Value>) -> String {
    match v {
        None => "undefined".into(),
        Some(v) => stringify(v),
    }
}

/// A float as a JSON number the way `JSON.stringify` prints it (whole values without a fraction).
pub fn num(f: f64) -> Value {
    if f.fract() == 0.0 && f.abs() < 9.007_199_254_740_992e15 {
        Value::Number(Number::from(f as i64))
    } else {
        Number::from_f64(f)
            .map(Value::Number)
            .unwrap_or(Value::Null)
    }
}

/// What the app says when the game answers but has no `/aie` command.
pub const NO_MOD: &str = "the AI Engineer mod isn't loaded in this game. Install it (Settings > Factorio mod), enable \"AI Engineer (Nayfall version)\" in Factorio's Mods list, restart Factorio and load the save again";

/// Whether a failure of the game's connection is that it has no mod.
pub fn is_no_mod(why: &str) -> bool {
    why == NO_MOD
}

/// Why a reply isn't the mod's JSON. Factorio answers an unknown command in the game's language ("Comando \"aie\" desconocido..."), always
/// naming the command and never as JSON, which the mod's replies always are.
pub fn bad_reply(text: &str) -> String {
    let named = text
        .split(|c: char| !c.is_ascii_alphanumeric())
        .any(|w| w == "aie");
    if named && !text.trim_start().starts_with('{') {
        NO_MOD.to_string()
    } else {
        format!(
            "Unexpected reply from Factorio: {}",
            slice(text, 0, Some(200))
        )
    }
}

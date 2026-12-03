//! The game's Tips and Tricks for a planet (the mod's `tips` op): parsing its reply and making the text fit a prompt
//! (port of app/src/tips.ts; lengths are UTF-16 units like the TS `.length`).
use crate::js;
use regex::Regex;
use serde_json::Value;
use std::sync::LazyLock;

#[derive(Clone, Debug, PartialEq)]
pub struct Tip {
    pub id: String,
    pub title: String,
    pub text: String,
    /// Above 0: a tip under another (the tips window indents it); dropped first when over the budget.
    pub indent: i64,
}

/// Per tip and for all of them, in characters (title plus text).
pub const TIP_MAX: usize = 400;
pub const TIPS_MAX: usize = 1200;

const RECORD: char = '\x1e';
const UNIT: char = '\x1f';
/// Starts the line mod/control.lua prints when printing the texts failed.
pub const PRINT_FAILED: char = '\x15';

fn re(p: &str) -> Regex {
    Regex::new(p).unwrap()
}

/// `[img=...]`: a prototype's sprite (`item/iron-plate`, `item.iron-plate`) -> its name; utility sprites and file paths -> nothing.
fn img_name(value: &str) -> String {
    static PATH: LazyLock<Regex> = LazyLock::new(|| re(r"(?i)^__|\.(png|jpe?g)$"));
    static NAME: LazyLock<Regex> = LazyLock::new(|| re(r"^([a-z-]+)[./]([^/]+)$"));
    if PATH.is_match(value) {
        return String::new();
    }
    match NAME.captures(value) {
        Some(m) if &m[1] != "utility" && &m[1] != "file" => m[2].to_string(),
        _ => String::new(),
    }
}

/// The `tips` op's reply: a JSON line ({ok, ids, indent}), then each tip as title \x1f text, tips separated by \x1e.
pub fn parse_tips(reply: &str) -> Result<Vec<Tip>, String> {
    let cut = reply.find('\n');
    let head = &reply[..cut.unwrap_or(reply.len())];
    let header: Value = js::parse(head).map_err(|_| {
        if reply.contains("Unknown command") {
            "The AI Engineer mod isn't enabled in this game".to_string()
        } else {
            format!(
                "Unexpected reply from Factorio: {}",
                js::slice(reply, 0, Some(200))
            )
        }
    })?;
    if header["ok"] != Value::Bool(true) {
        let e = header["error"]
            .as_str()
            .filter(|e| !e.is_empty())
            .unwrap_or("Request failed");
        return Err(e.to_string());
    }
    let ids: Vec<String> = header["ids"]
        .as_array()
        .map(|a| {
            a.iter()
                .filter_map(|v| v.as_str().map(String::from))
                .collect()
        })
        .unwrap_or_default();
    if ids.is_empty() {
        return Ok(vec![]);
    }
    let body = cut.map(|c| &reply[c + 1..]).unwrap_or("");
    let body = body.strip_suffix('\n').unwrap_or(body);
    if let Some(failed) = body.find(PRINT_FAILED) {
        let rest = &body[failed + PRINT_FAILED.len_utf8()..];
        return Err(format!(
            "The mod couldn't print the tips' texts: {}",
            rest.split('\n').next().unwrap_or("")
        ));
    }
    if body.is_empty() {
        return Err(format!(
            "The tips reply has no texts for {} tips",
            ids.len()
        ));
    }
    let records: Vec<&str> = body.split(RECORD).collect();
    if records.len() != ids.len() {
        return Err(format!(
            "The tips reply has {} texts for {} tips",
            records.len(),
            ids.len()
        ));
    }
    Ok(ids
        .iter()
        .enumerate()
        .map(|(i, id)| {
            let record = records[i];
            let (title, text) = match record.find(UNIT) {
                Some(at) => (&record[..at], &record[at + UNIT.len_utf8()..]),
                None => (record, ""),
            };
            Tip {
                id: id.clone(),
                title: title.into(),
                text: text.into(),
                indent: header["indent"].get(i).and_then(Value::as_i64).unwrap_or(0),
            }
        })
        .collect())
}

/// A word's simple stem for comparing names with the words after them: lowercase, a trailing s, then e, off.
fn stem(word: &str) -> String {
    let w = word.to_lowercase();
    let w = w.strip_suffix('s').unwrap_or(&w).to_string();
    w.strip_suffix('e').unwrap_or(&w).to_string()
}

/// Whether the words right after a tag (before any punctuation; as many as the name has parts plus one, at most 3)
/// repeat the last part of its name.
fn echoed(name: &str, rest: &str) -> bool {
    static WORDS: LazyLock<Regex> = LazyLock::new(|| re(r"^[^.,;:!?()\[\]]*"));
    let parts: Vec<&str> = name.split('-').collect();
    let last = stem(parts.last().copied().unwrap_or(""));
    if last.is_empty() {
        return false;
    }
    let seg = WORDS.find(rest).map(|m| m.as_str()).unwrap_or("");
    seg.split_whitespace()
        .take(3.min(parts.len() + 1))
        .any(|w| stem(w) == last)
}

/// Rich text and placeholders out: `[item=wood]` -> wood (internal names kept), dropped when the text right after already
/// says it, `[img=item/wood]` -> wood, `[tooltip=Text,key]` -> Text, colors, fonts and closing tags removed, a key
/// binding -> "the x key", other `__X__` placeholders removed, whitespace collapsed.
pub fn clean_text(text: &str) -> String {
    static TAG: LazyLock<Regex> = LazyLock::new(|| re(r"\[/?([a-z-]+)(?:=([^\]]*))?\]"));
    static CONTROL: LazyLock<Regex> =
        LazyLock::new(|| re(r#"Unknown control sequence: "([^"]*)""#));
    static A: LazyLock<Regex> =
        LazyLock::new(|| re(r"__ALT_CONTROL(?:_MODIFIER)?__[0-9]+__[a-z0-9-]+__"));
    static B: LazyLock<Regex> = LazyLock::new(|| re(r"__CONTROL(?:_MODIFIER)?__[a-z0-9-]+__"));
    static C: LazyLock<Regex> = LazyLock::new(|| re(r"__ALT_CONTROL_[A-Z_]+__[0-9]+__"));
    static D: LazyLock<Regex> = LazyLock::new(|| re(r"__[A-Z0-9][A-Z0-9_]*__"));
    static WS: LazyLock<Regex> = LazyLock::new(|| re(r"\s+"));
    let mut out = String::new();
    let mut last = 0;
    for m in TAG.captures_iter(text) {
        let whole = m.get(0).unwrap();
        out.push_str(&text[last..whole.start()]);
        last = whole.end();
        let tag = &m[1];
        let value = m.get(2).map(|v| v.as_str());
        let name = match value {
            None => String::new(),
            Some(_) if tag == "color" || tag == "font" || tag == "gps" => String::new(),
            Some(v) if tag == "img" => img_name(v),
            Some(v) => v.split(',').next().unwrap_or("").to_string(),
        };
        if !name.is_empty() && !echoed(&name, &text[whole.end()..]) {
            out.push_str(&name);
        }
    }
    out.push_str(&text[last..]);
    let s = CONTROL.replace_all(&out, "the $1 key").into_owned();
    let s = A.replace_all(&s, "").into_owned();
    let s = B.replace_all(&s, "").into_owned();
    let s = C.replace_all(&s, "").into_owned();
    let s = D.replace_all(&s, "").into_owned();
    WS.replace_all(&s, " ").trim().to_string()
}

/// Cut to `max` characters at a sentence end past half of it, else at a word, with an ellipsis.
pub fn cap_text(text: &str, max: usize) -> String {
    if js::len(text) <= max {
        return text.to_string();
    }
    if max < 2 {
        return String::new();
    }
    let head = js::slice(text, 0, Some(max as isize));
    let at = |needle: &str| js::last_index_of(&head, needle);
    let ends_dot = if head.ends_with('.') {
        max as isize - 1
    } else {
        -1
    };
    let sentence = at(". ").max(at("! ")).max(at("? ")).max(ends_dot);
    if (sentence + 1) as f64 >= max as f64 / 2.0 {
        return js::slice(&head, 0, Some(sentence + 1));
    }
    let word = at(" ");
    if word > 0 {
        format!("{}…", js::slice(&head, 0, Some(word)))
    } else {
        format!("{}…", js::slice(&head, 0, Some(max as isize - 1)))
    }
}

fn size(t: &Tip) -> usize {
    js::len(&t.title) + js::len(&t.text)
}

/// Cleaned, each tip within `tip_max` (a tip whose title alone leaves no room for text is dropped) and all within
/// `total_max`: indented tips dropped first, last ones first.
pub fn fit_tips(tips: &[Tip], tip_max: usize, total_max: usize) -> Vec<Tip> {
    let mut out: Vec<Tip> = tips
        .iter()
        .map(|t| Tip {
            title: clean_text(&t.title),
            text: clean_text(&t.text),
            ..t.clone()
        })
        .filter(|t| (!t.title.is_empty() || !t.text.is_empty()) && js::len(&t.title) < tip_max)
        .map(|t| Tip {
            text: cap_text(&t.text, tip_max - js::len(&t.title)),
            ..t
        })
        .collect();
    let mut total: usize = out.iter().map(size).sum();
    while total > total_max && !out.is_empty() {
        let drop = out
            .iter()
            .rposition(|t| t.indent > 0)
            .unwrap_or(out.len() - 1);
        total -= size(&out[drop]);
        out.remove(drop);
    }
    out
}

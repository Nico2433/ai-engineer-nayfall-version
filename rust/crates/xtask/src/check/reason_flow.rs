//! A reason may be a table (`{code = ..., facts}`): joined to text, searched or formatted as if it were a sentence, it
//! stops the game. (A part of `check`'s "data decides, words only tell".) Which functions can hand one out is followed
//! from the `{code = ...}` they return, through whoever returns what they answered, until nothing is added; then each
//! variable that receives it may only be handed on, stored, asked `.code`, or given to `words.say` and `words.wrap`. So
//! may any field called `why`, `reason` or `waiting`.
//!
//! Not seen: a reason kept under another field name and read in another file, and one handed in as a parameter.

use crate::lua_fields::{Kind, Token, tokens};
use std::collections::{BTreeMap, BTreeSet};

/// Fields a reason is kept under.
const FIELDS: [&str; 3] = ["why", "reason", "waiting"];

/// Calls that need a text.
const TEXT_ONLY: [&str; 11] = [
    "tostring",
    "string.format",
    "string.find",
    "string.match",
    "string.gsub",
    "string.sub",
    "string.len",
    "table.concat",
    "serpent.line",
    "serpent.block",
    "util.fail_text",
];

/// What a function answers with: the places (0 the first) a reason can come out, and those that hand a parameter on.
#[derive(Clone, Default, PartialEq)]
struct Gives {
    reasons: BTreeSet<usize>,
    params: BTreeSet<(usize, usize)>,
}

impl Gives {
    fn add(&mut self, other: &Gives) {
        self.reasons.extend(&other.reasons);
        self.params.extend(&other.params);
    }
}

struct Function {
    /// Its last name; `true` when written under a table (`M.f`, `{f = function`).
    name: Option<(String, bool)>,
    params: Vec<String>,
    /// The tokens from its `(` to its `end`.
    from: usize,
    to: usize,
}

struct File {
    name: String,
    t: Vec<Token>,
    functions: Vec<Function>,
    /// `local f = x.g` and `M.f = g`: (f, g).
    aliases: Vec<(String, String)>,
    /// `local x = require("scripts.a.b")`: (x, "a/b").
    modules: BTreeMap<String, String>,
}

fn is(t: &[Token], i: usize, text: &str) -> bool {
    t.get(i)
        .is_some_and(|k| k.kind != Kind::Str && k.text == text)
}

fn name_at(t: &[Token], i: usize) -> Option<&str> {
    t.get(i)
        .filter(|k| {
            k.kind == Kind::Name
                && !k.text.starts_with(|c: char| c.is_ascii_digit())
                && ![
                    "and", "or", "not", "return", "then", "else", "end", "local", "function",
                ]
                .contains(&k.text.as_str())
        })
        .map(|k| k.text.as_str())
}

/// The token after the `end` (or `until`) that closes what opens at `i`.
fn block_end(t: &[Token], i: usize) -> usize {
    let mut depth = 0;
    for k in i..t.len() {
        if t[k].kind != Kind::Name {
            continue;
        }
        match t[k].text.as_str() {
            "function" | "if" | "do" | "repeat" => depth += 1,
            "end" | "until" => {
                depth -= 1;
                if depth == 0 {
                    return k + 1;
                }
            }
            _ => {}
        }
    }
    t.len()
}

/// The bracket that closes the one at `i`.
fn closing(t: &[Token], i: usize) -> usize {
    let mut depth = 0;
    for k in i..t.len() {
        if t[k].kind == Kind::Str {
            continue;
        }
        match t[k].text.as_str() {
            "(" | "{" | "[" => depth += 1,
            ")" | "}" | "]" => {
                depth -= 1;
                if depth == 0 {
                    return k;
                }
            }
            _ => {}
        }
    }
    t.len()
}

/// The bracket that is still open at `i`.
fn opening(t: &[Token], i: usize) -> Option<usize> {
    let mut depth = 0;
    for k in (0..i).rev() {
        if t[k].kind == Kind::Str {
            continue;
        }
        match t[k].text.as_str() {
            ")" | "}" | "]" => depth += 1,
            "(" | "{" | "[" if depth == 0 => return Some(k),
            "(" | "{" | "[" => depth -= 1,
            _ => {}
        }
    }
    None
}

/// The expressions of a list beginning at `i`, as token ranges.
fn expressions(t: &[Token], mut i: usize) -> Vec<(usize, usize)> {
    let mut out = vec![];
    let mut from = i;
    let ends = |k: usize, from: usize| {
        k > from
            && (matches!(t[k - 1].kind, Kind::Str)
                || name_at(t, k - 1).is_some()
                || [")", "}", "]", "end"].contains(&t[k - 1].text.as_str()))
    };
    while i < t.len() {
        let k = &t[i];
        if k.kind != Kind::Str {
            match k.text.as_str() {
                "(" | "{" | "[" => {
                    i = closing(t, i) + 1;
                    continue;
                }
                "function" => {
                    i = block_end(t, i);
                    continue;
                }
                "," => {
                    out.push((from, i));
                    (i, from) = (i + 1, i + 1);
                    continue;
                }
                ")" | "}" | "]" | ";" | "end" | "else" | "elseif" | "until" | "local"
                | "return" | "if" | "for" | "while" | "then" | "do" | "repeat" | "break" => break,
                "and" | "or" => {}
                _ if name_at(t, i).is_some() && ends(i, from) => break,
                _ => {}
            }
        }
        i += 1;
    }
    if i > from {
        out.push((from, i));
    }
    out
}

/// A name and the fields after it, from `i`: the token past it.
fn chain_end(t: &[Token], i: usize) -> usize {
    let mut k = i + 1;
    while is(t, k, ".") && name_at(t, k + 1).is_some() {
        k += 2;
    }
    k
}

fn text(t: &[Token], from: usize, to: usize) -> String {
    t[from..to].iter().map(|k| k.text.as_str()).collect()
}

fn read(name: &str, src: &str) -> File {
    let t = tokens(src);
    let (mut functions, mut aliases) = (vec![], vec![]);
    let mut modules = BTreeMap::new();
    for i in 0..t.len() {
        if is(&t, i, "require")
            && i >= 2
            && is(&t, i - 1, "=")
            && let (Some(alias), Some(path)) = (name_at(&t, i - 2), t.get(i + 2))
            && let Some(path) = path.text.strip_prefix("scripts.")
        {
            modules.insert(alias.to_string(), path.replace('.', "/"));
        }
        if t[i].kind != Kind::Str && t[i].text == "function" {
            let (mut k, mut dotted) = (i + 1, false);
            let mut named = None;
            while let Some(n) = name_at(&t, k) {
                named = Some(n.to_string());
                k += 1;
                if is(&t, k, ".") || is(&t, k, ":") {
                    (dotted, k) = (true, k + 1);
                }
            }
            if named.is_none() && i >= 2 && is(&t, i - 1, "=") {
                named = name_at(&t, i - 2).map(str::to_string);
                dotted = i >= 3 && [".", "{", ","].contains(&t[i - 3].text.as_str());
            }
            if !is(&t, k, "(") {
                continue;
            }
            let params = (k + 1..closing(&t, k))
                .filter_map(|p| name_at(&t, p).map(str::to_string))
                .collect();
            functions.push(Function {
                name: named.map(|n| (n, dotted)),
                params,
                from: k,
                to: block_end(&t, i),
            });
        }
        // (`local f = x.g`, `M.f = g`.)
        if is(&t, i, "=") && i >= 1 && name_at(&t, i + 1).is_some() {
            let end = chain_end(&t, i + 1);
            if is(&t, end, "(") || is(&t, end, "..") || is(&t, end, "[") {
                continue;
            }
            let (Some(left), Some(right)) = (name_at(&t, i - 1), name_at(&t, end - 1)) else {
                continue;
            };
            let local_of_field = i >= 2 && is(&t, i - 2, "local") && end > i + 2;
            let field_of_local = i >= 2 && is(&t, i - 2, ".") && end == i + 2;
            if local_of_field || field_of_local {
                aliases.push((left.to_string(), right.to_string()));
            }
        }
    }
    File {
        name: name.to_string(),
        t,
        functions,
        aliases,
        modules,
    }
}

struct Known {
    /// (file, name): its own `local function`s.
    locals: BTreeMap<(String, String), Gives>,
    /// (file, name): what that file writes under a table by that name.
    own: BTreeMap<(String, String), Gives>,
    /// Name: everything written under a table by that name.
    fields: BTreeMap<String, Gives>,
}

impl Known {
    fn of(&self, file: &File, callee: &str) -> Gives {
        if callee == "words.say" || callee == "words.made" {
            return Gives::default();
        }
        let dotted = callee.contains('.') || callee.contains(':');
        let last = callee.rsplit(['.', ':']).next().unwrap_or(callee);
        let mut out = Gives::default();
        if !dotted {
            if let Some(g) = self.locals.get(&(file.name.clone(), last.to_string())) {
                return g.clone();
            }
            for (f, g) in &file.aliases {
                if f == last
                    && let Some(x) = self.fields.get(g)
                {
                    out.add(x);
                }
            }
        } else {
            // (Under a module's name what that module writes itself, where it writes it; what it gets from a part of
            // it, or a table of another name, is whatever anybody calls so.)
            let receiver = callee.split(['.', ':']).next().unwrap_or(callee);
            let of = match receiver {
                "M" | "P" => Some(&file.name),
                _ => file.modules.get(receiver),
            };
            let own = of.and_then(|f| self.own.get(&(f.clone(), last.to_string())));
            if let Some(g) = own.or_else(|| self.fields.get(last)) {
                out.add(g);
            }
        }
        out
    }
}

/// Whether `more` added something to `to`.
fn grown(to: &mut Gives, more: &Gives) -> bool {
    let before = to.clone();
    to.add(more);
    *to != before
}

/// The places of the values of the expression `[from, to)` that can be a reason: bit 0 alone unless it ends in a call.
fn values(file: &File, known: &Known, tainted: &BTreeSet<String>, from: usize, to: usize) -> Gives {
    let t = &file.t;
    let mut out = Gives::default();
    let mut operands = vec![];
    let (mut k, mut start) = (from, from);
    while k < to {
        if t[k].kind != Kind::Str {
            match t[k].text.as_str() {
                "(" | "{" | "[" => {
                    k = closing(t, k) + 1;
                    continue;
                }
                "function" => {
                    k = block_end(t, k);
                    continue;
                }
                // (A text is no reason.)
                ".." => return out,
                // (The left of an `and` is asked, not answered.)
                "and" => start = k + 1,
                "or" => {
                    operands.push((start, k));
                    start = k + 1;
                }
                _ => {}
            }
        }
        k += 1;
    }
    operands.push((start, to));
    let alone = operands.len() == 1;
    for (a, b) in operands {
        if a >= b {
            continue;
        }
        if is(t, a, "{") && closing(t, a) + 1 == b {
            if reason_table(t, a) {
                out.reasons.insert(0);
            }
        } else if is(t, a, "(") && closing(t, a) + 1 == b {
            out.add(&values(file, known, tainted, a + 1, b - 1));
        } else if name_at(t, a).is_some() {
            let mut end = chain_end(t, a);
            if is(t, end, ":") {
                end += 2;
            }
            if end == b {
                let field = end > a + 1 && FIELDS.contains(&t[end - 1].text.as_str());
                if field || end == a + 1 && tainted.contains(&t[a].text) {
                    out.reasons.insert(0);
                }
                continue;
            }
            if !is(t, end, "(") || closing(t, end) + 1 != b {
                continue;
            }
            let callee = text(t, a, end);
            let args = expressions(t, end + 1);
            let arg_is = |n: usize| {
                args.get(n)
                    .is_some_and(|&(x, y)| values(file, known, tainted, x, y).reasons.contains(&0))
            };
            if callee == "words.wrap" || callee == "words.waited" {
                if arg_is(0) {
                    out.reasons.insert(0);
                }
                continue;
            }
            let gives = known.of(file, &callee);
            let passed = gives
                .params
                .iter()
                .filter(|&&(_, p)| arg_is(p))
                .map(|x| x.0);
            let mut places: BTreeSet<usize> = gives.reasons.clone();
            places.extend(passed);
            if alone {
                out.reasons.extend(places);
            } else if places.contains(&0) {
                out.reasons.insert(0);
            }
        }
    }
    out
}

/// Whether the table opening at `i` has a reason's code: a key `code` with a lower-case text (a blocker's is upper-case).
fn reason_table(t: &[Token], i: usize) -> bool {
    let end = closing(t, i);
    let mut k = i + 1;
    while k < end {
        if ["(", "{", "["].contains(&t[k].text.as_str()) && t[k].kind == Kind::Sym {
            k = closing(t, k) + 1;
            continue;
        }
        if t[k].kind == Kind::Name
            && t[k].text == "code"
            && is(t, k + 1, "=")
            && t.get(k + 2).is_some_and(|v| {
                v.kind == Kind::Str && v.text.starts_with(|c: char| c.is_ascii_lowercase())
            })
        {
            return true;
        }
        k += 1;
    }
    false
}

/// What `f` answers with, as far as is known.
fn gives(file: &File, known: &Known, f: &Function) -> Gives {
    let t = &file.t;
    let mut tainted = BTreeSet::new();
    let mut out = Gives::default();
    let mut i = closing(t, f.from) + 1;
    while i + 1 < f.to {
        if is(t, i, "function") {
            i = block_end(t, i);
            continue;
        }
        assign(file, known, &mut tainted, i);
        if is(t, i, "return") {
            let list = expressions(t, i + 1);
            for (n, &(a, b)) in list.iter().enumerate() {
                let v = values(file, known, &tainted, a, b);
                let last = n + 1 == list.len();
                for &p in &v.reasons {
                    if p == 0 || last {
                        out.reasons.insert(n + p);
                    }
                }
                if b == a + 1
                    && let Some(p) = f.params.iter().position(|x| *x == t[a].text)
                {
                    out.params.insert((n, p));
                }
            }
        }
        i += 1;
    }
    out
}

/// Where `i` is the `=` of a statement, what its targets hold afterwards.
fn assign(file: &File, known: &Known, tainted: &mut BTreeSet<String>, i: usize) {
    let t = &file.t;
    if !is(t, i, "=") || opening(t, i).is_some_and(|o| is(t, o, "{") || is(t, o, "(")) {
        return;
    }
    // (The targets, right to left: `a`, `a.b`, `a[x]`.)
    let mut targets = vec![];
    let mut k = i;
    while k > 0 {
        let mut s = k - 1;
        let mut indexed = false;
        loop {
            if is(t, s, "]") {
                let Some(o) = opening(t, s) else { return };
                (s, indexed) = (o.saturating_sub(1), true);
            } else if s >= 2 && is(t, s - 1, ".") {
                (s, indexed) = (s - 2, true);
            } else {
                break;
            }
        }
        targets.push((s, indexed));
        if s >= 1 && is(t, s - 1, ",") {
            k = s - 1;
        } else {
            break;
        }
    }
    targets.reverse();
    let list = expressions(t, i + 1);
    for (n, &(s, indexed)) in targets.iter().enumerate() {
        let Some(name) = name_at(t, s) else { continue };
        let holds = match list.get(n) {
            Some(&(a, b)) => {
                let v = values(file, known, tainted, a, b);
                if indexed {
                    // (Put into a longer list: the list holds it.)
                    v.reasons.contains(&0) && !is(t, a, "{") && is(t, s + 1, "[")
                } else if is(t, a, "{") {
                    reason_table(t, a) || listed(t, tainted, a)
                } else {
                    v.reasons.contains(&0)
                }
            }
            None => list.last().is_some_and(|&(a, b)| {
                values(file, known, tainted, a, b)
                    .reasons
                    .contains(&(n + 1 - list.len()))
            }),
        };
        let said = list
            .get(n)
            .is_some_and(|&(a, b)| (a..b).any(|k| is(t, k, "words") && is(t, k + 2, "say")));
        let declared = (0..=n).any(|m| targets[m].0 >= 1 && is(t, targets[m].0 - 1, "local"));
        if holds {
            tainted.insert(name.to_string());
        } else if !indexed && (declared || said) {
            tainted.remove(name);
        }
    }
}

/// Whether the list `{...}` at `i` holds a tainted name as one of its items.
fn listed(t: &[Token], tainted: &BTreeSet<String>, i: usize) -> bool {
    expressions(t, i + 1)
        .iter()
        .any(|&(a, b)| b == a + 1 && tainted.contains(&t[a].text))
}

/// How the name or field chain `[a, b)` is used as a text, if it is.
fn used_as_text(t: &[Token], a: usize, b: usize) -> Option<&'static str> {
    if is(t, b, ".") || is(t, b, "[") || is(t, b, "(") || is(t, b, "and") || is(t, b, "=") {
        return None;
    }
    let before = |i: usize, s: &str| i > 0 && is(t, i - 1, s);
    let compared = |i: usize| is(t, i, "==") || is(t, i, "~=");
    if before(a, "..") || is(t, b, "..") {
        return Some("joined with `..`");
    }
    if is(t, b, ":") {
        return Some("asked a string method");
    }
    if before(a, "#") {
        return Some("measured with `#`");
    }
    let literal = |i: usize| t.get(i).is_some_and(|k| k.kind == Kind::Str);
    if compared(b) && literal(b + 1) || a >= 2 && compared(a - 1) && literal(a - 2) {
        return Some("compared with a text");
    }
    let mut at = a;
    while let Some(o) = opening(t, at) {
        if !is(t, o, "(") {
            return None;
        }
        // (An argument of a call, or a bracket round a choice.)
        let call = o > 0 && (name_at(t, o - 1).is_some() || is(t, o - 1, ")"));
        if call {
            let mut s = o - 1;
            while s >= 2 && is(t, s - 1, ".") {
                s -= 2;
            }
            let callee = text(t, s, o);
            return TEXT_ONLY
                .contains(&callee.as_str())
                .then_some("given to a call that needs a text");
        }
        // (Only a value of the bracket's own matters, not one inside a comparison of it.)
        if !(is(t, at - 1, "(") || is(t, at - 1, "or")) {
            return None;
        }
        let end = closing(t, o) + 1;
        if is(t, end, "and") {
            return None;
        }
        at = o;
        if before(at, "..") || is(t, end, "..") {
            return Some("joined with `..`");
        }
    }
    None
}

/// Each place in `file` that treats a reason as a text: (line, what is used, how).
fn misused(file: &File, known: &Known) -> Vec<(usize, String, &'static str)> {
    let t = &file.t;
    let mut tainted: BTreeSet<String> = BTreeSet::new();
    let mut outer: Vec<(usize, BTreeSet<String>)> = vec![];
    let mut out = vec![];
    for i in 0..t.len() {
        while outer.last().is_some_and(|x| x.0 == i) {
            tainted = outer.pop().map(|x| x.1).unwrap_or_default();
        }
        if let Some(f) = file.functions.iter().find(|f| f.from == i) {
            outer.push((f.to, tainted.clone()));
            for p in &f.params {
                tainted.remove(p);
            }
        }
        if is(t, i, "table") && is(t, i + 2, "insert") {
            let args = expressions(t, i + 4);
            if let (Some(&(list, _)), Some(&(a, b))) = (args.first(), args.last())
                && b == a + 1
                && tainted.contains(&t[a].text)
            {
                tainted.insert(t[list].text.clone());
            }
        }
        // (The value is read with what was held before the statement: at its end the targets change.)
        if name_at(t, i).is_some() && !(i > 0 && (is(t, i - 1, ".") || is(t, i - 1, ":"))) {
            let end = chain_end(t, i);
            let field = end > i + 1 && FIELDS.contains(&t[end - 1].text.as_str());
            let held = end == i + 1 && tainted.contains(&t[i].text);
            if (field || held)
                && let Some(how) = used_as_text(t, i, end)
            {
                out.push((t[i].line, text(t, i, end), how));
            }
        }
        assign(file, known, &mut tainted, i);
    }
    out
}

/// The uses that were looked at and are text: a line `<file> <what>: <why it is no table>` each.
pub(super) const LIST: &str = "rust/crates/xtask/reason_flow.txt";

/// What `check` says of `found` against `list`: a use not listed, and a line with nothing left.
pub(super) fn problems(found: &[(String, usize, String, &'static str)], list: &str) -> Vec<String> {
    let listed: BTreeSet<(&str, &str)> = list
        .lines()
        .filter(|l| !l.starts_with('#'))
        .filter_map(|l| l.split_once(": ")?.0.split_once(' '))
        .collect();
    let mut seen = BTreeSet::new();
    let mut bad = vec![];
    for (file, line, what, how) in found {
        if listed.contains(&(file.as_str(), what.as_str())) {
            seen.insert((file.as_str(), what.as_str()));
        } else {
            bad.push(format!(
                "mod/scripts/{file}.lua:{line}: `{what}` can be a reason table and is {how}: words.say(it), or words.wrap; text \
                 for certain, a line in {LIST} that says why"
            ));
        }
    }
    for (file, what) in listed.difference(&seen) {
        bad.push(format!(
            "{LIST}: `{file} {what}` is listed and no longer there: take it out"
        ));
    }
    bad
}

/// Each use of a reason as a text in `files`, ((name, source)): (file, line, what, how).
pub fn check(files: &[(String, String)]) -> Vec<(String, usize, String, &'static str)> {
    let files: Vec<File> = files
        .iter()
        .filter(|(name, _)| !name.starts_with("words/"))
        .map(|(name, src)| read(name, src))
        .collect();
    let mut known = Known {
        locals: BTreeMap::new(),
        own: BTreeMap::new(),
        fields: BTreeMap::new(),
    };
    for _ in 0..20 {
        let mut changed = false;
        for file in &files {
            for f in &file.functions {
                let Some((name, dotted)) = &f.name else {
                    continue;
                };
                let g = gives(file, &known, f);
                let key = (file.name.clone(), name.clone());
                if *dotted {
                    changed |= grown(known.own.entry(key).or_default(), &g);
                    changed |= grown(known.fields.entry(name.clone()).or_default(), &g);
                } else {
                    changed |= grown(known.locals.entry(key).or_default(), &g);
                }
            }
            // (`M.f = f`: the local function under its exported name.)
            for (to, from) in &file.aliases {
                if let Some(g) = known
                    .locals
                    .get(&(file.name.clone(), from.clone()))
                    .cloned()
                {
                    let key = (file.name.clone(), to.clone());
                    changed |= grown(known.own.entry(key).or_default(), &g);
                    changed |= grown(known.fields.entry(to.clone()).or_default(), &g);
                }
            }
        }
        if !changed {
            break;
        }
    }
    files
        .iter()
        .flat_map(|f| {
            misused(f, &known)
                .into_iter()
                .map(|(line, what, how)| (f.name.clone(), line, what, how))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::{check, problems};

    fn found(files: &[(&str, &str)]) -> Vec<(usize, String)> {
        let files: Vec<(String, String)> = files
            .iter()
            .map(|(n, s)| (n.to_string(), s.to_string()))
            .collect();
        check(&files).into_iter().map(|x| (x.1, x.2)).collect()
    }

    const LINES: &str = r#"local M = {}
local function lowest(x)
  if x then return x end
  return nil, {code = "line_lane_short", need = 1}
end
local function pick_belt(force)
  return lowest(force)
end
M.pick_belt = pick_belt
return M
"#;

    #[test]
    fn a_reason_joined_searched_or_formatted_is_found() {
        let user = r#"local lines = require("scripts.production.lines")
local function f(O, plan, t)
  local belt, bwhy, bcode = lines.pick_belt(O)
  if bcode == "NO_BELT" then bwhy = "no belt: " .. bwhy end
  local why = "a text"
  local _, why = lines.pick_belt(O)
  why = why .. " and more"
  log(plan.why .. ".")
  local parts = {}
  local _, one = lines.pick_belt(O)
  parts[#parts + 1] = one
  log(table.concat(parts, ", "))
  local _, w = lines.pick_belt(O)
  if w:find("x") or #w > 1 or w == "no room" then end
  log(string.format("%s", w) .. tostring(w) .. serpent.line(w) .. (w or "none"))
end
"#;
        let named: Vec<(usize, String)> = found(&[("lines", LINES), ("user", user)]);
        let at = |line: usize| named.iter().filter(|x| x.0 == line).count();
        for (line, n) in [(4, 1), (7, 1), (8, 1), (12, 1), (14, 3), (15, 4)] {
            assert_eq!(at(line), n, "line {line}: {named:?}");
        }
        assert_eq!(named.len(), 11, "{named:?}");
    }

    #[test]
    fn a_reason_said_wrapped_asked_its_code_or_handed_on_passes() {
        let user = r#"local lines = require("scripts.production.lines")
local words = require("scripts.words.init")
local function f(O, goal)
  local belt, why = lines.pick_belt(O)
  if why and why.code == "x" then goal.why = why end
  log("it: " .. words.say(why) .. (why and (": " .. words.say(why)) or ""))
  local whole = words.wrap(why, {code = "w"})
  why = words.say(why)
  log(why .. ".")
  local _, other = lines.pick_belt(O)
  return nil, other or "x"
end
local function g(why) return why .. "." end
"#;
        assert_eq!(found(&[("lines", LINES), ("user", user)]), []);
    }

    #[test]
    fn a_use_is_listed_or_a_problem_and_a_line_left_over_too() {
        let hit = vec![("a".to_string(), 3, "s.why".to_string(), "joined with `..`")];
        assert!(problems(&hit, "# x\na s.why: a sentence\n").is_empty());
        assert!(
            problems(&hit, "")
                .concat()
                .contains("mod/scripts/a.lua:3: `s.why`")
        );
        assert!(
            problems(&[], "a s.why: a sentence\n")
                .concat()
                .contains("take it out")
        );
    }

    #[test]
    fn what_hands_a_reason_on_hands_it_out() {
        let user = r#"local function no(code, why) return nil, code, why end
local function kit(x)
  if x then return no("RATE_LIMIT", {code = "slow"}) end
  return no("NO_ROOM", "a text")
end
local function step()
  local ok, code, why = kit(1)
  if not ok then return nil, code, why end
end
local function f()
  local _, _, said = step()
  log("because " .. said)
end
"#;
        assert_eq!(found(&[("user", user)]), [(12, "said".to_string())]);
    }
}

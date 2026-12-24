//! `check-mod`'s rule for a field no module defines: a read of `name.field`, where `name` is a module got by `require` (in the mod)
//! or by `mod("…")` (in the Lua the suites send), and no file of the mod gives that module's table such a field. Such a read is nil at
//! run time, and `luac` doesn't see it. What it can't be sure of it leaves alone: a name the file also binds another way, and a
//! module whose fields are made by a computed key.

use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, PartialEq)]
enum Kind {
    Name,
    Str,
    Sym,
}

struct Token {
    kind: Kind,
    text: String,
    line: usize,
    /// The first thing on its line (so what an assignment can start with).
    first: bool,
}

fn tokens(src: &str) -> Vec<Token> {
    let chars: Vec<char> = src.chars().collect();
    let (mut out, mut i, mut line, mut first) = (Vec::new(), 0, 1, true);
    let at = |i: usize| chars.get(i).copied().unwrap_or('\0');
    // `[[`, `[==[`: how many `=`, if a long bracket opens at `i`.
    let long = |i: usize| {
        let n = (i + 1..).take_while(|&k| at(k) == '=').count();
        (at(i) == '[' && at(i + 1 + n) == '[').then_some(n)
    };
    while i < chars.len() {
        let c = chars[i];
        if c == '\n' {
            (line, first, i) = (line + 1, true, i + 1);
            continue;
        }
        if c.is_whitespace() {
            i += 1;
            continue;
        }
        let comment = c == '-' && at(i + 1) == '-';
        let open = if comment { i + 2 } else { i };
        if let Some(level) = long(open) {
            let close: String = format!("]{}]", "=".repeat(level));
            let body = open + level + 2;
            let end = (body..chars.len())
                .find(|&k| close.chars().enumerate().all(|(j, c)| at(k + j) == c))
                .unwrap_or(chars.len());
            if !comment {
                let text = chars[body..end].iter().collect();
                out.push(Token {
                    kind: Kind::Str,
                    text,
                    line,
                    first,
                });
                first = false;
            }
            line += chars[open..end].iter().filter(|&&c| c == '\n').count();
            i = end + close.len();
            continue;
        }
        if comment {
            while i < chars.len() && chars[i] != '\n' {
                i += 1;
            }
            continue;
        }
        let (kind, text, next) = if c == '"' || c == '\'' {
            let mut k = i + 1;
            while k < chars.len() && chars[k] != c && chars[k] != '\n' {
                k += if chars[k] == '\\' { 2 } else { 1 };
            }
            (
                Kind::Str,
                chars[i + 1..k.min(chars.len())].iter().collect(),
                k + 1,
            )
        } else if c.is_alphanumeric() || c == '_' {
            let k = (i..)
                .find(|&k| !(at(k).is_alphanumeric() || at(k) == '_'))
                .unwrap();
            (Kind::Name, chars[i..k].iter().collect(), k)
        } else {
            // (`==`, `~=`, `<=`, `>=` and `..` are not an assignment or a field.)
            let two = matches!((c, at(i + 1)), ('=' | '~' | '<' | '>', '=') | ('.', '.'));
            let k = i + if two { 2 } else { 1 };
            (Kind::Sym, chars[i..k].iter().collect(), k)
        };
        out.push(Token {
            kind,
            text,
            line,
            first,
        });
        (first, i) = (false, next);
    }
    out
}

fn is(t: &[Token], i: usize, text: &str) -> bool {
    t.get(i)
        .is_some_and(|x| x.kind != Kind::Str && x.text == text)
}

fn name(t: &[Token], i: usize) -> Option<&str> {
    t.get(i)
        .filter(|x| x.kind == Kind::Name)
        .map(|x| x.text.as_str())
}

/// `require("a.b")` starting at `i`: the module and the token after the `)`.
fn require_at(t: &[Token], i: usize) -> Option<(String, usize)> {
    if !(is(t, i, "require") && is(t, i + 1, "(") && is(t, i + 3, ")")) {
        return None;
    }
    let path = t.get(i + 2).filter(|x| x.kind == Kind::Str)?;
    Some((path.text.replace('/', "."), i + 4))
}

/// The names listed from `i` on (`a, b, c`) and the token after them.
fn name_list(t: &[Token], mut i: usize) -> (Vec<&str>, usize) {
    let mut names = Vec::new();
    while let Some(n) = name(t, i) {
        names.push(n);
        i += 1;
        if !is(t, i, ",") {
            break;
        }
        i += 1;
    }
    (names, i)
}

/// How many times each name is bound: a `local`, a parameter, a loop variable.
fn bindings(t: &[Token]) -> BTreeMap<&str, usize> {
    let mut out = BTreeMap::new();
    for i in 0..t.len() {
        let names = if (is(t, i, "local") && !is(t, i + 1, "function")) || is(t, i, "for") {
            name_list(t, i + 1).0
        } else if is(t, i, "function") {
            let open = (i + 1..t.len()).find(|&k| is(t, k, "("));
            open.map_or_else(Vec::new, |k| name_list(t, k + 1).0)
        } else {
            continue;
        };
        for n in names {
            *out.entry(n).or_insert(0) += 1;
        }
    }
    out
}

/// The name at `i` can start an assignment: it, or the first of the targets listed before it (`a.x, b.y`), doesn't stand where an
/// expression is wanted. (The suites' Lua puts statements after one another on a line, so a line start is not asked for.)
fn starts(t: &[Token], mut i: usize) -> bool {
    while i >= 2 && is(t, i - 1, ",") && name(t, i - 2).is_some() {
        i -= 2;
        while i >= 2 && is(t, i - 1, ".") {
            i -= 2;
        }
    }
    let wanted = [
        "{", "(", "[", ",", "=", "==", "~=", "<", ">", "<=", ">=", "+", "-", "*", "/", "..", "#",
    ];
    i == 0 || t[i].first || !wanted.iter().any(|s| is(t, i - 1, s))
}

/// What follows the name chain at `i` is `=`: it is assigned (alone or in `a.x, b.y = …`).
fn assigned(t: &[Token], mut i: usize) -> bool {
    loop {
        if is(t, i, "=") {
            return true;
        }
        if !is(t, i, ",") {
            return false;
        }
        i += 1;
        while name(t, i).is_some() || is(t, i, ".") {
            i += 1;
        }
    }
}

struct Module {
    tokens: Vec<Token>,
    /// Top-level `local X = require("…")`: X and the module.
    requires: Vec<(String, String)>,
    /// The name after the last `return`.
    returns: Option<String>,
}

fn module(src: &str) -> Module {
    let t = tokens(src);
    let mut requires = Vec::new();
    for i in 0..t.len() {
        if t[i].first
            && is(&t, i, "local")
            && is(&t, i + 2, "=")
            && let Some(local) = name(&t, i + 1)
            && let Some((path, after)) = require_at(&t, i + 3)
            && !(is(&t, after, ".") || is(&t, after, "(") || is(&t, after, "["))
        {
            requires.push((local.to_string(), path));
        }
    }
    let returns = (0..t.len())
        .rev()
        .find(|&i| is(&t, i, "return") && t[i].first)
        .and_then(|i| name(&t, i + 1).map(str::to_string));
    Module {
        tokens: t,
        requires,
        returns,
    }
}

/// The module whose table `m` gives back: its own, or the shared one the name it returns came from.
fn table_of<'a>(modules: &'a BTreeMap<String, Module>, m: &'a str) -> &'a str {
    let mut at = m;
    for _ in 0..8 {
        let x = &modules[at];
        let shared = x
            .requires
            .iter()
            .find(|(n, _)| Some(n) == x.returns.as_ref());
        match shared {
            Some((_, path)) if modules.contains_key(path) => at = path,
            _ => break,
        }
    }
    at
}

/// What each table has: the fields the mod's files give it, and whether some are made by a computed key.
#[derive(Default)]
struct Tables {
    fields: BTreeMap<String, BTreeSet<String>>,
    keyed: BTreeSet<String>,
}

impl Tables {
    /// The fields `t` assigns through `names` (name -> table).
    fn take(&mut self, t: &[Token], names: &BTreeMap<String, String>) {
        for i in 0..t.len() {
            let Some(table) = name(t, i).and_then(|n| names.get(n)) else {
                continue;
            };
            if i > 0 && (is(t, i - 1, ".") || is(t, i - 1, ":")) {
                continue;
            }
            if is(t, i + 1, "[") {
                let close = (i + 2..t.len()).find(|&k| is(t, k, "]"));
                if starts(t, i) && close.is_some_and(|k| is(t, k + 1, "=")) {
                    self.keyed.insert(table.clone());
                }
            } else if (is(t, i + 1, ".") || is(t, i + 1, ":"))
                && let Some(field) = name(t, i + 2)
            {
                let declared = i > 0 && is(t, i - 1, "function");
                if declared || (starts(t, i) && assigned(t, i + 3)) {
                    self.fields
                        .entry(table.clone())
                        .or_default()
                        .insert(field.to_string());
                }
            }
        }
    }

    fn lacks(&self, table: &str, field: &str) -> bool {
        !self.keyed.contains(table) && self.fields.get(table).is_some_and(|f| !f.contains(field))
    }
}

/// The string literals of a Rust source that hold Lua asking for a module, each with the line it starts on.
fn lua_literals(rust: &str) -> Vec<(usize, &str)> {
    let re = crate::js_regex!(r##"(?s)r(#*)"|//[^\n]*|'(?:\\.|[^\\'\n])'|""##);
    let (mut out, mut at) = (Vec::new(), 0);
    while let Some(m) = re.find(&rust[at..]) {
        let (start, text) = (at + m.start(), m.as_str());
        at += m.end();
        let end = if let Some(hashes) = text.strip_prefix('r') {
            let close = format!("\"{}", hashes.trim_end_matches('"'));
            rust[at..].find(&close).map(|k| (at + k, close.len()))
        } else if text == "\"" {
            let mut escaped = false;
            rust[at..]
                .char_indices()
                .find(|&(_, c)| {
                    let found = c == '"' && !escaped;
                    escaped = c == '\\' && !escaped;
                    found
                })
                .map(|(k, _)| (at + k, 1))
        } else {
            continue;
        };
        let Some((end, len)) = end else { break };
        let literal = &rust[at..end];
        if literal.contains("mod(") {
            let line = rust[..start].matches('\n').count() + 1;
            out.push((line, literal));
        }
        at = end + len;
    }
    out
}

/// The reads through `names` (name -> table) of fields those tables lack; `from`: the file line of the code's first line.
fn reads(
    out: &mut BTreeSet<String>,
    shown: &str,
    t: &[Token],
    names: &BTreeMap<String, String>,
    from: usize,
    tables: &Tables,
) {
    for i in 0..t.len() {
        if let Some(n) = name(t, i)
            && let Some(table) = names.get(n)
            && !(i > 0 && (is(t, i - 1, ".") || is(t, i - 1, ":")))
            && (is(t, i + 1, ".") || is(t, i + 1, ":"))
            && let Some(field) = name(t, i + 2)
            && tables.lacks(table, field)
        {
            out.insert(format!(
                "{shown}:{}: `{n}.{field}`: nothing in the mod gives {table} a field `{field}`",
                from + t[i].line - 1
            ));
        }
    }
}

/// The file with the lists of an engineer's fields: what stays with a planet it leaves, what goes along (crew/by_planet.lua).
const PLANET_LISTS: &str = "scripts.crew.by_planet";

/// The words of the long strings `by_planet` binds to the names that start with `of` (`REC_…`, `DEFENSE_…`).
fn listed<'a>(t: &'a [Token], of: &str) -> BTreeSet<&'a str> {
    (1..t.len())
        .filter(|&i| name(t, i).is_some_and(|n| n.starts_with(of)) && is(t, i - 1, "local"))
        .filter_map(|i| t.get(i + 2).filter(|x| x.kind == Kind::Str))
        .flat_map(|x| x.text.split_whitespace())
        .collect()
}

/// The names a file gives an engineer's record besides `rec`: `x = storage.engineers[…]`, `x = engineer.rec(…)` or `.get(…)`, and
/// `for …, x in pairs(storage.engineers)`.
fn records(t: &[Token]) -> BTreeSet<&str> {
    let mut out = BTreeSet::from(["rec"]);
    for i in 2..t.len() {
        let whole = is(t, i, "storage") && is(t, i + 1, ".") && is(t, i + 2, "engineers");
        if whole && is(t, i + 3, "[") {
            // (What follows the `]` that closes it: `.field`, `and …` or the next of several values is not the record of that name.)
            let mut depth = 0;
            let close = (i + 3..t.len()).find(|&k| {
                depth += i32::from(is(t, k, "[")) - i32::from(is(t, k, "]"));
                depth == 0
            });
            if is(t, i - 1, "=")
                && close.is_some_and(|k| ![".", ",", "and"].iter().any(|x| is(t, k + 1, x)))
            {
                out.extend(name(t, i - 2));
            }
        } else if whole
            && is(t, i - 1, "(")
            && is(t, i - 2, "pairs")
            && i >= 4
            && is(t, i - 3, "in")
        {
            out.extend(name(t, i - 4));
        } else if is(t, i, "engineer")
            && is(t, i - 1, "=")
            && is(t, i + 1, ".")
            && is(t, i + 3, "(")
        {
            if is(t, i + 2, "rec") || is(t, i + 2, "get") {
                out.extend(name(t, i - 2));
            }
        }
    }
    out
}

/// Every assignment to a field of an engineer's record (`rec.x`), or of its `rec.defense` (also through the name a file gives it,
/// `local d = rec.defense`), that is on no list of `by_planet`: nobody has said whether it stays with the planet. (A record handed to a
/// function under another name isn't seen here: the two-planets suite looks at a real record too.)
pub fn unlisted(mod_files: &[(String, String)]) -> Vec<String> {
    let Some((_, lists)) = mod_files.iter().find(|(m, _)| m == PLANET_LISTS) else {
        return vec![format!("{PLANET_LISTS} is gone: the fields' lists")];
    };
    let lists = tokens(lists);
    let (rec, defense) = (listed(&lists, "REC_"), listed(&lists, "DEFENSE_"));
    let mut out = Vec::new();
    for (module, src) in mod_files.iter().filter(|(m, _)| m != PLANET_LISTS) {
        let t = tokens(src);
        let aliases: BTreeSet<&str> = (0..t.len())
            .filter(|&i| is(&t, i, "local") && is(&t, i + 2, "=") && is(&t, i + 4, "."))
            .filter(|&i| is(&t, i + 5, "defense") && !is(&t, i + 6, ".") && !is(&t, i + 6, "("))
            .filter_map(|i| name(&t, i + 1))
            .collect();
        let records = records(&t);
        for i in 0..t.len() {
            if i > 0 && (is(&t, i - 1, ".") || is(&t, i - 1, ":")) || !is(&t, i + 1, ".") {
                continue;
            }
            let (list, at, shown) = if name(&t, i).is_some_and(|n| records.contains(n))
                && is(&t, i + 2, "defense")
                && is(&t, i + 3, ".")
            {
                (&defense, i + 4, "rec.defense")
            } else if name(&t, i).is_some_and(|n| records.contains(n)) {
                (&rec, i + 2, "rec")
            } else if name(&t, i).is_some_and(|n| aliases.contains(n)) {
                (&defense, i + 2, "rec.defense")
            } else {
                continue;
            };
            if let Some(field) = name(&t, at)
                && starts(&t, i)
                && assigned(&t, at + 1)
                && !list.contains(field)
            {
                out.push(format!(
                    "mod/{}.lua:{}: `{shown}.{field}` is on no list of mod/scripts/crew/by_planet.lua: say there whether it stays with the planet the engineer leaves",
                    module.replace('.', "/"),
                    t[i].line
                ));
            }
        }
    }
    out
}

/// `mod` (module name, `a.b`, to source) and `suites` (path to Rust source): every read of a field no module defines.
pub fn missing(mod_files: &[(String, String)], suites: &[(String, String)]) -> Vec<String> {
    let modules: BTreeMap<String, Module> = mod_files
        .iter()
        .map(|(n, src)| (n.clone(), module(src)))
        .collect();
    // A shared module whose `.facade` one module gives back, and the parts installed on a table by `require(part).init(M, …)`.
    let (mut facades, mut installs) = (BTreeMap::new(), BTreeMap::new());
    for (m, x) in &modules {
        let t = &x.tokens;
        for i in 0..t.len() {
            if is(t, i, "local")
                && is(t, i + 2, "=")
                && name(t, i + 1).is_some_and(|n| Some(n) == x.returns.as_deref())
                && is(t, i + 4, ".")
                && is(t, i + 5, "facade")
                && let Some(shared) = name(t, i + 3)
                && let Some((_, path)) = x.requires.iter().find(|(n, _)| n == shared)
            {
                facades.insert(path.clone(), m.clone());
            }
            if let Some((part, mut after)) = require_at(t, i) {
                if is(t, after, ".") {
                    after += 2;
                }
                if is(t, after, "(") && is(t, after + 1, "M") {
                    installs.insert(part, table_of(&modules, m).to_string());
                }
            }
        }
    }
    let mut tables = Tables::default();
    let mut required = BTreeMap::new(); // module -> its `require` names for tables
    for (m, x) in &modules {
        let t = &x.tokens;
        let mut names = BTreeMap::new();
        for (local, path) in &x.requires {
            if modules.contains_key(path) {
                names.insert(local.clone(), table_of(&modules, path).to_string());
            }
        }
        required.insert(m, names.clone());
        if let Some(own) = &x.returns {
            names.insert(own.clone(), table_of(&modules, m).to_string());
        }
        if let Some(table) = installs.get(m) {
            names.insert("M".into(), table.clone());
        }
        // `local M = shared.facade`, and `shared.facade.f = …`.
        for (local, path) in &x.requires {
            let Some(owner) = facades.get(path) else {
                continue;
            };
            for i in 0..t.len() {
                if is(t, i, local) && is(t, i + 1, ".") && is(t, i + 2, "facade") {
                    if i >= 3
                        && is(t, i - 1, "=")
                        && let Some(alias) = name(t, i - 2)
                    {
                        names.insert(alias.to_string(), owner.clone());
                    }
                    if is(t, i + 3, ".")
                        && let Some(field) = name(t, i + 4)
                        && (is(t, i.wrapping_sub(1), "function") || assigned(t, i + 5))
                    {
                        let fields = tables.fields.entry(owner.clone()).or_default();
                        fields.insert(field.to_string());
                    }
                }
            }
        }
        tables.take(t, &names);
        // `return {a = …, b = …}` at the end of a file.
        let last = (0..t.len())
            .rev()
            .find(|&i| is(t, i, "return") && t[i].first);
        if let Some(i) = last.filter(|&i| is(t, i + 1, "{")) {
            let fields = tables.fields.entry(m.clone()).or_default();
            for k in i + 2..t.len() {
                if is(t, k + 1, "=")
                    && let Some(field) = name(t, k)
                {
                    fields.insert(field.to_string());
                }
            }
        }
    }
    let mut out = BTreeSet::new();
    for (m, x) in &modules {
        let bound = bindings(&x.tokens);
        let mut names = required[m].clone();
        names.retain(|n, _| bound.get(n.as_str()) == Some(&1));
        let shown = format!("mod/{}.lua", m.replace('.', "/"));
        reads(&mut out, &shown, &x.tokens, &names, 1, &tables);
    }
    // The suites: `local J, T = mod("jobs"), mod("job.triggers")` and `mod("jobs").f`, each literal on its own.
    let by_suffix = |wanted: &str| {
        let wanted = format!(".{}", wanted.replace('/', "."));
        let mut hits = modules
            .keys()
            .filter(|m| m.starts_with("scripts.") && m.ends_with(&wanted));
        match (hits.next(), hits.next()) {
            (Some(m), None) => Some(table_of(&modules, m).to_string()),
            _ => None,
        }
    };
    let asked_at = |t: &[Token], i: usize| {
        if !(is(t, i, "mod") && is(t, i + 1, "(") && is(t, i + 3, ")")) {
            return None;
        }
        let asked = t.get(i + 2).filter(|x| x.kind == Kind::Str)?;
        // (In a Rust string that is not raw the quotes come escaped.)
        Some(asked.text.trim_end_matches('\\').to_string())
    };
    let literals: Vec<(&str, usize, Vec<Token>)> = suites
        .iter()
        .flat_map(|(path, src)| {
            lua_literals(src).into_iter().map(move |(line, lua)| {
                let lua = lua.replace("\\\"", "\"").replace("\\n", " ");
                (path.as_str(), line, tokens(&lua))
            })
        })
        .collect();
    let mut bound = Vec::new();
    for (_, _, t) in &literals {
        let mut names = BTreeMap::new();
        for i in 0..t.len() {
            if !is(t, i, "local") {
                continue;
            }
            let (locals, mut at) = name_list(t, i + 1);
            if !is(t, at, "=") {
                continue;
            }
            for local in locals {
                at += 1;
                let Some(asked) = asked_at(t, at) else { break };
                at += 4;
                // (`local x = mod("a").f` is that field, not the module.)
                if is(t, at, ".") {
                    break;
                }
                if let Some(table) = by_suffix(&asked) {
                    names.insert(local.to_string(), table);
                }
                if !is(t, at, ",") {
                    break;
                }
            }
        }
        // (What a suite puts on a module itself is there when it reads it.)
        tables.take(t, &names);
        for i in 0..t.len() {
            if let Some(asked) = asked_at(t, i)
                && is(t, i + 4, ".")
                && let Some(field) = name(t, i + 5)
                && assigned(t, i + 6)
                && let Some(table) = by_suffix(&asked)
            {
                tables
                    .fields
                    .entry(table)
                    .or_default()
                    .insert(field.to_string());
            }
        }
        bound.push(names);
    }
    for ((path, line, t), mut names) in literals.iter().zip(bound) {
        let count = bindings(t);
        names.retain(|n, _| count.get(n.as_str()) == Some(&1));
        reads(&mut out, path, t, &names, *line, &tables);
        for i in 0..t.len() {
            if let Some(asked) = asked_at(t, i)
                && is(t, i + 4, ".")
                && let Some(field) = name(t, i + 5)
                && let Some(table) = by_suffix(&asked)
                && tables.lacks(&table, field)
                && !assigned(t, i + 6)
            {
                out.insert(format!(
                    "{path}:{}: `mod(\"{asked}\").{field}`: nothing in the mod gives {table} a field `{field}`",
                    line + t[i].line - 1
                ));
            }
        }
    }
    out.into_iter().collect()
}

#[cfg(test)]
mod tests {
    use super::missing;

    fn files(list: &[(&str, &str)]) -> Vec<(String, String)> {
        list.iter()
            .map(|(a, b)| (a.to_string(), b.to_string()))
            .collect()
    }

    #[test]
    fn a_field_nobody_said_stays_or_goes_is_found() {
        let lists = "local REC_STAYS = [[pollution\n  farm_tried]]\nlocal REC_ALONG = [[job]]\nlocal DEFENSE_STAYS = [[last]]\n";
        let code = "rec.job, rec.fresh = nil, 1\nif rec.other == 2 then rec.pollution = rec.gone end\n\
            local d = rec.defense or {}\nd.last = 1\nd.count = (d.count or 0) + 1\nrec.defense.seen = true\nx.rec.free = 1\n\
            local own = storage.engineers[id]\nown.turned = 1\nlocal e = storage.engineers[ids[1]].entity\ne.health = 1\n\
            for _, other in pairs(storage.engineers) do other.met = 1 end\nlocal kept = engineer.rec(id)\nif kept then kept.stamp = 1 end\n";
        let found = super::unlisted(&files(&[
            ("scripts.crew.by_planet", lists),
            ("scripts.a", code),
        ]));
        let fields: Vec<&str> = found.iter().filter_map(|f| f.split('`').nth(1)).collect();
        assert_eq!(
            fields,
            [
                "rec.fresh",
                "rec.defense.count",
                "rec.defense.seen",
                "rec.turned",
                "rec.met",
                "rec.stamp"
            ]
        );
    }

    #[test]
    fn a_field_no_module_defines_is_found() {
        let mods = files(&[
            (
                "scripts.a",
                "local M = {}\nfunction M.here() end\nM.there, M.also = 1, 2\nrequire(\"scripts.part\").init(M)\nreturn M",
            ),
            (
                "scripts.part",
                "local P = {}\nfunction P.init(M)\n  function M.added() end\nend\nreturn P",
            ),
            (
                "scripts.b",
                "local a = require(\"scripts.a\")\nreturn {x = function() a.here() a.there = a.also + a.added() --[[ a.not_code ]]\n  return a.moved(\"a.text\") end}",
            ),
            // (The name is also a parameter here: left alone.)
            (
                "scripts.c",
                "local a = require(\"scripts.a\")\nlocal function f(a) return a.anything end\nreturn {f = f}",
            ),
        ]);
        let suites = files(&[(
            "s.rs",
            "// mod(\"a\").in_a_comment\nconst X: &str = r#\"local A = mod(\"a\") A.test_only = 1 rcon.print(A.test_only, A.here(),\nA.gone())\"#;\nconst Y: &str = \"mod('a').lost()\";",
        )]);
        let found = missing(&mods, &suites);
        let said: Vec<&str> = found
            .iter()
            .map(|f| f.split(": nothing").next().unwrap())
            .collect();
        assert_eq!(
            said,
            [
                "mod/scripts/b.lua:3: `a.moved`",
                "s.rs:3: `A.gone`",
                "s.rs:4: `mod(\"a\").lost`",
            ]
        );
    }
}

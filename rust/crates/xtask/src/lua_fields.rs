//! `check-mod`'s rule for a field no module defines: a read of `name.field`, where `name` is a module got by `require` (in the mod)
//! or by `mod("…")` (in the Lua the suites send, and their `.lua` scenes), and no file of the mod gives that module's table such a field. Such a read is nil at
//! run time, and `luac` doesn't see it. What it can't be sure of it leaves alone: a name the file also binds another way, and a
//! module whose fields are made by a computed key.

mod planets;
pub use planets::{defense_writes, unlisted};

use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, PartialEq)]
pub(crate) enum Kind {
    Name,
    Str,
    Sym,
}

pub(crate) struct Token {
    pub(crate) kind: Kind,
    pub text: String,
    pub line: usize,
    /// The first thing on its line (so what an assignment can start with).
    pub first: bool,
}

impl Token {
    pub fn is_text(&self) -> bool {
        self.kind == Kind::Str
    }
}

pub(crate) fn tokens(src: &str) -> Vec<Token> {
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

pub(crate) fn is(t: &[Token], i: usize, text: &str) -> bool {
    t.get(i)
        .is_some_and(|x| x.kind != Kind::Str && x.text == text)
}

pub(crate) fn name(t: &[Token], i: usize) -> Option<&str> {
    t.get(i)
        .filter(|x| x.kind == Kind::Name)
        .map(|x| x.text.as_str())
}

/// `require("a.b")` starting at `i`: the module and the token after the `)`.
pub(crate) fn require_at(t: &[Token], i: usize) -> Option<(String, usize)> {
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
pub(crate) fn bindings(t: &[Token]) -> BTreeMap<&str, usize> {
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
pub(crate) fn starts(t: &[Token], mut i: usize) -> bool {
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
pub(crate) fn assigned(t: &[Token], mut i: usize) -> bool {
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

pub(crate) struct Module {
    pub tokens: Vec<Token>,
    /// Top-level `local X = require("…")`: X and the module.
    pub requires: Vec<(String, String)>,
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
    /// For the suites' reads: the recorded surface, by table.
    recorded: BTreeMap<String, BTreeSet<String>>,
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
                // (`list[#list + 1] = v` appends: it makes no field.)
                if !is(t, i + 2, "#") && starts(t, i) && close.is_some_and(|k| is(t, k + 1, "=")) {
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
        // (Keyed: the source can't say what else it has, only a record of the running game can.)
        let may = self.keyed.contains(table)
            && self.recorded.get(table).is_none_or(|r| r.contains(field));
        !may && self.fields.get(table).is_some_and(|f| !f.contains(field))
    }
}

/// The mod's modules, and which module's table each name in a file stands for.
pub(crate) struct Mod {
    pub modules: BTreeMap<String, Module>,
    /// Module -> name -> table: what it requires, its own table, and the one a part is installed on.
    pub names: BTreeMap<String, BTreeMap<String, String>>,
    /// A shared module whose `.facade` one module gives back -> that module.
    pub facades: BTreeMap<String, String>,
}

impl Mod {
    /// `files`: module name, `a.b`, to source.
    pub fn read(files: &[(String, String)]) -> Mod {
        let modules: BTreeMap<String, Module> = files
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
        let mut tree = Mod {
            modules,
            names: BTreeMap::new(),
            facades,
        };
        for (m, x) in &tree.modules {
            let t = &x.tokens;
            let mut names = tree.required(m);
            if let Some(own) = &x.returns {
                names.insert(own.clone(), tree.table_of(m).to_string());
            }
            if let Some(table) = installs.get(m) {
                names.insert("M".into(), table.clone());
            }
            // `local M = shared.facade`
            for (local, path) in &x.requires {
                let Some(owner) = tree.facades.get(path) else {
                    continue;
                };
                for i in 3..t.len() {
                    if is(t, i, local)
                        && is(t, i + 1, ".")
                        && is(t, i + 2, "facade")
                        && is(t, i - 1, "=")
                        && let Some(alias) = name(t, i - 2)
                    {
                        names.insert(alias.to_string(), owner.clone());
                    }
                }
            }
            tree.names.insert(m.clone(), names);
        }
        tree
    }

    /// The module whose table `m` gives back.
    pub fn table_of<'a>(&'a self, m: &'a str) -> &'a str {
        table_of(&self.modules, m)
    }

    /// The names of the modules `m` requires, each with the table it stands for.
    fn required(&self, m: &str) -> BTreeMap<String, String> {
        let requires = self.modules[m].requires.iter();
        requires
            .filter(|(_, path)| self.modules.contains_key(path))
            .map(|(n, path)| (n.clone(), self.table_of(path).to_string()))
            .collect()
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

/// The fields the mod's files give each table.
fn tables(tree: &Mod) -> Tables {
    let modules = &tree.modules;
    let mut tables = Tables::default();
    for (m, x) in modules {
        let t = &x.tokens;
        // `shared.facade.f = …`
        for (local, path) in &x.requires {
            let Some(owner) = tree.facades.get(path) else {
                continue;
            };
            for i in 0..t.len() {
                if is(t, i, local)
                    && is(t, i + 1, ".")
                    && is(t, i + 2, "facade")
                    && is(t, i + 3, ".")
                    && let Some(field) = name(t, i + 4)
                    && (is(t, i.wrapping_sub(1), "function") || assigned(t, i + 5))
                {
                    let fields = tables.fields.entry(owner.clone()).or_default();
                    fields.insert(field.to_string());
                }
            }
        }
        tables.take(t, &tree.names[m]);
        // `local M = {a = …}`, the table the file gives back, and `require("…").a = …` into another module's.
        for i in 0..t.len() {
            if t[i].first
                && is(t, i, "local")
                && name(t, i + 1).is_some_and(|n| Some(n) == x.returns.as_deref())
                && is(t, i + 2, "=")
                && is(t, i + 3, "{")
            {
                let mut depth = 0;
                for k in i + 3..t.len() {
                    match t[k].text.as_str() {
                        "{" if t[k].kind == Kind::Sym => depth += 1,
                        "}" if t[k].kind == Kind::Sym => depth -= 1,
                        "=" if depth == 1 && (is(t, k - 2, "{") || is(t, k - 2, ",")) => {
                            if let Some(field) = name(t, k - 1) {
                                let own = tree.table_of(m).to_string();
                                tables.fields.entry(own).or_default().insert(field.into());
                            }
                        }
                        _ => {}
                    }
                    if depth == 0 {
                        break;
                    }
                }
            }
            if let Some((path, after)) = require_at(t, i)
                && modules.contains_key(&path)
                && is(t, after, ".")
                && let Some(field) = name(t, after + 1)
                && assigned(t, after + 2)
            {
                let other = tree.table_of(&path).to_string();
                tables.fields.entry(other).or_default().insert(field.into());
            }
        }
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
    tables
}

/// fixtures/mod-api.json: `basename -> {key: type}`, written from a running game by `mod-api --write`.
pub type Surface = BTreeMap<String, BTreeMap<String, String>>;

/// The keys of the recorded surface that no file of the mod gives its module any more. `check`'s half of `mod-api --check`, which needs the
/// game: types aren't looked at, and a module whose fields are made by a computed key is left alone.
pub fn api_gone(mod_files: &[(String, String)], recorded: &Surface) -> Vec<String> {
    let tree = Mod::read(mod_files);
    let (modules, tables) = (&tree.modules, tables(&tree));
    let mut out = vec![];
    for (base, keys) in recorded {
        let found = modules
            .keys()
            .find(|m| m.starts_with("scripts.") && m.rsplit('.').next() == Some(base.as_str()));
        let Some(m) = found else {
            out.push(format!("mod-api: module {base} is gone"));
            continue;
        };
        let table = tree.table_of(m);
        for key in keys.keys().filter(|k| !k.starts_with('<')) {
            if tables.lacks(table, key) {
                out.push(format!("mod-api: {base}.{key} is missing"));
            }
        }
    }
    out
}

/// `mod` (module name, `a.b`, to source) and `suites` (path to Rust or `.lua` source): every read of a field no module defines.
pub fn missing(
    mod_files: &[(String, String)],
    suites: &[(String, String)],
    recorded: &Surface,
) -> Vec<String> {
    let tree = Mod::read(mod_files);
    let modules = &tree.modules;
    let mut tables = tables(&tree);
    let mut out = BTreeSet::new();
    for (m, x) in modules {
        let bound = bindings(&x.tokens);
        let mut names = tree.required(m);
        names.retain(|n, _| bound.get(n.as_str()) == Some(&1));
        let shown = format!("mod/{}.lua", m.replace('.', "/"));
        reads(&mut out, &shown, &x.tokens, &names, 1, &tables);
    }
    for (base, keys) in recorded {
        for m in modules.keys() {
            if m.starts_with("scripts.") && m.rsplit('.').next() == Some(base.as_str()) {
                let table = tree.table_of(m).to_string();
                let of = tables.recorded.entry(table).or_default();
                of.extend(keys.keys().cloned());
            }
        }
    }
    // The suites: `local J, T = mod("jobs"), mod("crew.triggers")` and `mod("jobs").f`, each literal on its own.
    let by_suffix = |wanted: &str| {
        let wanted = format!(".{}", wanted.replace('/', "."));
        let mut hits = modules
            .keys()
            .filter(|m| m.starts_with("scripts.") && m.ends_with(&wanted));
        match (hits.next(), hits.next()) {
            (Some(m), None) => Some(tree.table_of(m).to_string()),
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
            // (A `.lua` scene is Lua from end to end; in Rust it is the literals, quotes and newlines escaped.)
            let found = if path.ends_with(".lua") {
                vec![(1, src.clone())]
            } else {
                let literals = lua_literals(src).into_iter();
                literals
                    .map(|(line, lua)| (line, lua.replace("\\\"", "\"").replace("\\n", " ")))
                    .collect()
            };
            found
                .into_iter()
                .map(move |(line, lua)| (path.as_str(), line, tokens(&lua)))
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
        // (What a suite puts on a module itself is there when it reads it. By name only: a scene that wraps a module's functions,
        // `D[name] = …`, gives it no field and must not end what is asked of it.)
        let keyed = tables.keyed.clone();
        tables.take(t, &names);
        tables.keyed = keyed;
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
    use super::{api_gone, missing};

    fn files(list: &[(&str, &str)]) -> Vec<(String, String)> {
        list.iter()
            .map(|(a, b)| (a.to_string(), b.to_string()))
            .collect()
    }

    #[test]
    fn a_recorded_key_no_file_gives_any_more_is_told() {
        let mods = files(&[
            (
                "scripts.a",
                "local M = {LIMIT = 1, t = {inner = 2}}\nfunction M.here() end\nreturn M",
            ),
            (
                "scripts.b",
                "local M = {}\nfunction M.go() end\nrequire(\"scripts.a\").late = M.go\nreturn M",
            ),
        ]);
        let recorded = serde_json::from_str(
            r#"{"a": {"LIMIT": "number", "here": "function", "late": "function", "gone": "function", "inner": "number"}, "c": {}}"#,
        )
        .expect("a record");
        assert_eq!(
            api_gone(&mods, &recorded),
            [
                "mod-api: a.gone is missing",
                "mod-api: a.inner is missing",
                "mod-api: module c is gone"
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
            // (An append makes no field: a list of its own under the module's name doesn't end what is asked of the module.)
            (
                "scripts.d",
                "local a = require(\"scripts.a\")\nlocal function g() local a = {} a[#a + 1] = 1 return a end\nreturn {g = g}",
            ),
            (
                "scripts.e",
                "local M = {}\nfunction M.kept() end\nfor _, k in ipairs(list) do M[k] = true end\nreturn M",
            ),
        ]);
        let suites = files(&[
            (
                "s.rs",
                "// mod(\"a\").in_a_comment\nconst X: &str = r#\"local A = mod(\"a\") A.test_only = 1 rcon.print(A.test_only, A.here(),\nA.gone())\"#;\nconst Y: &str = \"mod('a').lost()\";",
            ),
            (
                "t.rs",
                "const K: &str = \"mod('e').kept() mod('e').made() mod('e').dropped()\";",
            ),
            // (A scene as a .lua file.)
            ("scene.lua", "local S = mod('a')\nS.unmade()"),
            // (One that wraps functions by a computed key gives the module no field.)
            (
                "w.rs",
                "const Z: &str = \"local D = mod('a') for k in pairs(t) do D[k] = f end mod('a').moved_away()\";",
            ),
        ]);
        // (`e` has fields made by computed keys: only the record can say what else it has.)
        let recorded = serde_json::from_str(r#"{"e": {"kept": "function", "made": "function"}}"#)
            .expect("a record");
        let found = missing(&mods, &suites, &recorded);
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
                "scene.lua:2: `S.unmade`",
                "t.rs:1: `mod(\"e\").dropped`",
                "w.rs:1: `mod(\"a\").moved_away`",
            ]
        );
    }
}

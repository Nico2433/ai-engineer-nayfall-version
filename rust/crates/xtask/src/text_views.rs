//! What `check`'s text rules read: a file without its comments and with one way of writing each thing, so that a rule can be
//! neither got round nor tripped by quotes, spacing, `x["name"]` or a mention in a comment. And the rules that need tokens.

use crate::lua_fields::{Kind, Token, tokens};

/// A word Lua reserves before which `[` opens a new table or value, not an index.
const RESERVED: [&str; 9] = [
    "and", "or", "not", "return", "in", "then", "else", "do", "local",
];

/// The Lua of `src`, line by line: no comments, strings in double quotes, `x["name"]` as `x.name`, and no space but between two
/// words.
pub fn lua_lines(src: &str) -> Vec<String> {
    let t = tokens(src);
    let mut lines = vec![String::new(); src.lines().count().max(1)];
    let word = |k: &Token| k.kind == Kind::Name;
    let (mut i, mut after_word) = (0, (0, false));
    while i < t.len() {
        let mut k = &t[i];
        let indexes = i > 0
            && (word(&t[i - 1]) && !RESERVED.contains(&t[i - 1].text.as_str())
                || matches!(t[i - 1].text.as_str(), "]" | ")") && t[i - 1].kind == Kind::Sym);
        let field = indexes
            && k.kind == Kind::Sym
            && k.text == "["
            && t.get(i + 1).is_some_and(|s| {
                s.kind == Kind::Str
                    && s.text.starts_with(|c: char| c.is_alphabetic() || c == '_')
                    && s.text.chars().all(|c| c.is_alphanumeric() || c == '_')
            })
            && t.get(i + 2)
                .is_some_and(|c| c.kind == Kind::Sym && c.text == "]");
        let line = k.line - 1;
        let Some(out) = lines.get_mut(line) else {
            break;
        };
        if field {
            k = &t[i + 1];
            out.push('.');
            out.push_str(&k.text);
            after_word = (line, true);
            i += 3;
            continue;
        }
        match k.kind {
            Kind::Str => {
                out.push('"');
                let mut escaped = false;
                for c in k.text.chars() {
                    if c == '"' && !escaped {
                        out.push('\\');
                    }
                    escaped = c == '\\' && !escaped;
                    out.push(if c == '\n' { ' ' } else { c });
                }
                out.push('"');
            }
            _ => {
                if word(k) && after_word == (line, true) {
                    out.push(' ');
                }
                out.push_str(&k.text);
            }
        }
        after_word = (line, word(k));
        i += 1;
    }
    lines
}

/// The lines of a Rust file that aren't test code, with their numbers: none of a test file, and none of a test module written
/// inside another (up to its closing brace).
pub fn shipped_lines<'a>(file: &str, text: &'a str) -> Vec<(usize, &'a str)> {
    if file.contains("/tests/")
        || file.contains("_tests/")
        || file.ends_with("tests.rs")
        || file.ends_with("fixtures.rs")
    {
        return vec![];
    }
    let mut out = vec![];
    let mut lines = text.lines().enumerate().peekable();
    while let Some((n, raw)) = lines.next() {
        if raw.trim() == "#[cfg(test)]"
            && lines
                .peek()
                .is_some_and(|(_, l)| l.contains("mod ") && l.ends_with('{'))
        {
            let end = format!("{}}}", &raw[..raw.len() - raw.trim_start().len()]);
            lines.find(|(_, l)| *l == end);
            continue;
        }
        out.push((n + 1, raw));
    }
    out
}

/// A line of Rust without its `//` comment (a `//` inside a string on the same line stays).
pub fn rust_code(line: &str) -> &str {
    if line.trim_start().starts_with("//") {
        return "";
    }
    let (mut quoted, mut escaped) = (false, false);
    let bytes = line.as_bytes();
    for (i, &c) in bytes.iter().enumerate() {
        match c {
            b'"' if !escaped && !(i > 0 && bytes[i - 1] == b'\'') => quoted = !quoted,
            b'/' if !quoted && bytes.get(i + 1) == Some(&b'/') => return &line[..i],
            _ => {}
        }
        escaped = c == b'\\' && !escaped;
    }
    line
}

/// A line of Rust as the module-lookup rule reads it: the Lua in its strings written one way, escaped or not.
pub fn lua_in_rust(line: &str) -> String {
    let plain = rust_code(line)
        .replace("\\\"", "\"")
        .replace("\\'", "\"")
        .replace('\'', "\"");
    crate::js_regex!(r#"\[\s*"([A-Za-z_]\w*)"\s*\]"#)
        .replace_all(&plain, ".$1")
        .into_owned()
}

/// What is wrong with the `require`s of a mod file: (line, what). `known`: whether a name can be required.
pub fn requires(src: &str, known: impl Fn(&str) -> Option<String>) -> Vec<(usize, String)> {
    let t = tokens(src);
    let mut bad = vec![];
    // The blocks open here: whether each is a function's.
    let mut open: Vec<bool> = vec![];
    for (i, k) in t.iter().enumerate() {
        if k.kind != Kind::Name {
            continue;
        }
        let member = i > 0 && t[i - 1].kind == Kind::Sym && matches!(&*t[i - 1].text, "." | ":");
        match k.text.as_str() {
            _ if member => {}
            "function" => open.push(true),
            "if" | "do" | "repeat" => open.push(false),
            "end" | "until" => {
                open.pop();
            }
            "require" => {
                let (next, after) = (t.get(i + 1), t.get(i + 2));
                if next.is_some_and(|n| n.kind == Kind::Str) {
                    bad.push((k.line, "require without parentheses".to_string()));
                } else if next.is_some_and(|n| n.text == "(") {
                    if open.contains(&true) {
                        bad.push((
                            k.line,
                            "require inside a function: Factorio allows it only while the files load"
                                .to_string(),
                        ));
                    }
                    if let Some(name) = after.filter(|a| a.kind == Kind::Str)
                        && let Some(what) = known(&name.text)
                    {
                        bad.push((k.line, what));
                    }
                }
            }
            _ => {}
        }
    }
    bad
}

/// Player-facing text written into a mod file instead of a locale key: (line, what). `gui`: whether the file is the window's
/// (`ui/gui_*.lua`), where a caption or tooltip is looked at. Symbols and rich-text tags alone aren't text.
pub fn literal_texts(src: &str, gui: bool) -> Vec<(usize, &'static str)> {
    let t = tokens(src);
    let tag = crate::js_regex!(r"\[[a-z-]+=[^\]]*\]");
    let words = |k: Option<&Token>| {
        k.is_some_and(|k| {
            k.kind == Kind::Str
                && tag
                    .replace_all(&k.text, "")
                    .chars()
                    .any(char::is_alphabetic)
        })
    };
    let is = |i: usize, s: &str| t.get(i).is_some_and(|k| k.kind == Kind::Sym && k.text == s);
    let mut bad = vec![];
    for (i, k) in t.iter().enumerate() {
        if k.kind != Kind::Name {
            continue;
        }
        if gui && matches!(&*k.text, "caption" | "tooltip") && is(i + 1, "=") && words(t.get(i + 2))
        {
            bad.push((k.line, "literal caption/tooltip (use a locale key)"));
        }
        // (`rcon.print` answers the app, not a player.)
        if k.text == "print"
            && i >= 2
            && (is(i - 1, ".") || is(i - 1, ":"))
            && t[i - 2].text != "rcon"
            && is(i + 1, "(")
            && words(t.get(i + 2))
        {
            bad.push((k.line, "literal text told to a player (use a locale key)"));
        }
    }
    bad
}

/// The locale keys a mod file asks for (`{"ai-engineer….key"}`): (line, key).
pub fn locale_keys(src: &str) -> Vec<(usize, String)> {
    let t = tokens(src);
    let key = crate::js_regex!(r"^ai-engineer[a-z-]*\.[A-Za-z0-9_-]+$");
    t.windows(2)
        .filter(|w| w[0].kind == Kind::Sym && w[0].text == "{")
        .filter(|w| w[1].kind == Kind::Str && key.is_match(&w[1].text))
        .map(|w| (w[1].line, w[1].text.clone()))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lua_is_written_one_way_without_comments() {
        let src = "local a = e[\"crafting_queue\"] -- e.x\nb = '-- not a comment' .. p['name'] [==[x\"]==]\nif s == {[\"k\"] = 1} then end --[[ m\n]] f( x , true )\n";
        assert_eq!(
            lua_lines(src),
            [
                "local a=e.crafting_queue",
                "b=\"-- not a comment\"..p.name\"x\\\"\"",
                "if s=={[\"k\"]=1}then end",
                "f(x,true)",
            ]
        );
    }

    #[test]
    fn a_rust_comment_is_not_code_and_escaped_lua_is_read() {
        assert_eq!(rust_code("  // package.loaded"), "");
        assert_eq!(
            rust_code("let u = \"http://x\"; // 27015"),
            "let u = \"http://x\"; "
        );
        assert_eq!(
            rust_code("if c == '\"' { x() } // 27015"),
            "if c == '\"' { x() } "
        );
        for line in [
            r#"  "package[\"loaded\"]""#,
            r#"  "for k in pairs(t) do k:find(\"scripts""#,
            r#"  "local J = require(\"scripts.jobs\")""#,
            r#"  "package['loaded']""#,
        ] {
            let seen = lua_in_rust(line);
            assert!(
                [
                    concat!("package", ".loaded"),
                    concat!("k:find(\"", "scripts"),
                    concat!("require(\"", "scripts.")
                ]
                .iter()
                .any(|n| seen.contains(n)),
                "{seen}"
            );
        }
    }

    #[test]
    fn requires_are_read_as_code() {
        let known = |n: &str| (n == "no_such").then(|| format!("{n}: not there"));
        let lines = |src: &str| {
            requires(src, known)
                .into_iter()
                .map(|b| b.0)
                .collect::<Vec<_>>()
        };
        assert_eq!(
            lines(
                "local u = require(\"util\") -- same as require \"util\"\nlog(\"may require 'iron' plates\")\nlocal r = engineer.require(id)\n"
            ),
            [0usize; 0]
        );
        assert_eq!(
            lines("require[[no_such]]\nrequire \"util\"\nrequire('no_such')\n"),
            [1, 2, 3]
        );
        assert_eq!(
            lines(
                "local x = function()\n  if a then end\n  for i = 1, 2 do end\n  return require(\"util\")\nend\nrequire(\"util\")\n"
            ),
            [4]
        );
    }

    #[test]
    fn text_for_a_player_is_a_locale_key() {
        let src = "b.caption = 'Start now'\nb.tooltip = \"- stops\"\np.print(\"Done\")\nb.caption = \"[item=iron-plate]\"\nb.caption = \"+\"\nrcon.print(\"ok\")\np.print({\"ai-engineer.done\"}) -- caption = \"x y\"\n";
        let told: Vec<usize> = literal_texts(src, true).into_iter().map(|b| b.0).collect();
        assert_eq!(told, [1, 2, 3]);
        assert_eq!(literal_texts(src, false).len(), 1);
        assert_eq!(
            locale_keys(
                "a = {\"ai-engineer.no_such_key\"}\nb = {'ai-engineer-gui.x', n}\n-- {\"ai-engineer.gone\"}\n"
            ),
            [
                (1, "ai-engineer.no_such_key".to_string()),
                (2, "ai-engineer-gui.x".to_string())
            ]
        );
    }
}

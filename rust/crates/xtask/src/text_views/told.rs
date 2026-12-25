//! `check`'s rule that a player is told nothing but locale keys. What is looked at: a `caption`/`tooltip` of the window's files, what
//! `.print(` is given (but `rcon.print`, which answers the app), and a flying text's `text`. The whole expression there is read, so a
//! literal is seen inside a table, an `and`/`or` or a `..`. What stays open: text put in a variable first, built by a function
//! other than `format` (its arguments aren't read), or said by the engineer itself (`util.say`, `gui.log`: its speech is the
//! model's language).

use crate::lua_fields::{Kind, Token, is, name, tokens};

/// Lua's operators between two values.
const BINARY: [&str; 16] = [
    "and", "or", "..", "+", "-", "*", "/", "%", "^", "==", "~=", "<", ">", "<=", ">=", "//",
];

/// Player-facing text written into a mod file instead of a locale key: (line, what). `gui`: whether the file is the window's
/// (`ui/gui_*.lua`), where a caption or tooltip is looked at. Symbols and rich-text tags alone aren't text.
pub fn literal_texts(src: &str, gui: bool) -> Vec<(usize, &'static str)> {
    let t = tokens(src);
    let mut bad = vec![];
    let mut tell = |at: usize, what: &'static str| {
        let mut said = vec![];
        value(&t, at, &mut said);
        if said.iter().any(|&i| words(&t[i].text)) {
            bad.push((t[at.min(t.len() - 1)].line, what));
        }
    };
    for (i, k) in t.iter().enumerate() {
        if k.kind != Kind::Name {
            continue;
        }
        if gui && matches!(&*k.text, "caption" | "tooltip") && is(&t, i + 1, "=") {
            tell(i + 2, "literal caption/tooltip (use a locale key)");
        }
        let member = i >= 2 && (is(&t, i - 1, ".") || is(&t, i - 1, ":"));
        if k.text == "print" && member && t[i - 2].text != "rcon" && is(&t, i + 1, "(") {
            tell(i + 2, "literal text told to a player (use a locale key)");
        }
        if k.text == "create_local_flying_text" {
            let open = if is(&t, i + 1, "(") { i + 2 } else { i + 1 };
            if is(&t, open, "{") {
                let end = closing(&t, open);
                let field =
                    (open..end).find(|&j| name(&t, j) == Some("text") && is(&t, j + 1, "="));
                if let Some(j) = field {
                    tell(j + 2, "literal flying text (use a locale key)");
                }
            }
        }
    }
    bad
}

/// Whether a string holds words, its rich-text tags (whole, or the half that a `..` closes) and `format`'s marks taken out.
fn words(text: &str) -> bool {
    let tag = crate::js_regex!(r"\[/?[a-z-]+(=[^\]]*\]?|\])|%[-+ #0-9.]*[a-zA-Z]");
    tag.replace_all(text, "").chars().any(char::is_alphabetic)
}

/// Whether a table that starts with this string is a locale string with it as the key (or `?`, its alternatives).
fn key(text: &str) -> bool {
    crate::js_regex!(r"^(\?|[a-z][A-Za-z0-9-]*\.[A-Za-z0-9_.-]*)$").is_match(text)
}

/// The token after the bracket opened at `open`.
fn closing(t: &[Token], open: usize) -> usize {
    let mut depth = 0;
    for (j, k) in t.iter().enumerate().skip(open) {
        match &*k.text {
            _ if k.kind == Kind::Str => {}
            "(" | "{" | "[" => depth += 1,
            ")" | "}" | "]" => {
                depth -= 1;
                if depth == 0 {
                    return j + 1;
                }
            }
            _ => {}
        }
    }
    t.len()
}

/// Reads the expression at `i`: the strings that can be what it gives are put in `said`. Returns the token after it.
fn value(t: &[Token], mut i: usize, said: &mut Vec<usize>) -> usize {
    // (A string compared is not one given.)
    let mut compared = false;
    loop {
        let mut found = vec![];
        i = operand(t, i, &mut found);
        let next = t.get(i).filter(|x| x.kind != Kind::Str);
        let compares = next.is_some_and(|x| matches!(&*x.text, "==" | "~="));
        if !compared && !compares {
            said.append(&mut found);
        }
        if !next.is_some_and(|x| BINARY.contains(&x.text.as_str())) {
            return i;
        }
        compared = compares;
        i += 1;
    }
}

/// `value` of one operand: up to the next operator.
fn operand(t: &[Token], mut i: usize, found: &mut Vec<usize>) -> usize {
    while is(t, i, "not") || is(t, i, "-") || is(t, i, "#") {
        i += 1;
    }
    let Some(k) = t.get(i) else { return i };
    let mut formats = false;
    if k.kind == Kind::Str {
        found.push(i);
        i += 1;
    } else if is(t, i, "{") {
        i = table(t, i, found);
    } else if is(t, i, "(") {
        value(t, i + 1, found);
        i = closing(t, i);
    } else if k.kind == Kind::Name {
        formats = k.text == "format";
        i += 1;
    } else {
        return i;
    }
    // (What follows the value: a field, an index, a call. Only `format` keeps its text.)
    loop {
        if is(t, i, ".") || is(t, i, ":") {
            formats = name(t, i + 1) == Some("format");
            i += 2;
        } else if is(t, i, "[") {
            i = closing(t, i);
            found.clear();
        } else if is(t, i, "(") {
            if formats {
                // (`("%d left"):format(n)` keeps what it has; `string.format("%d left", n)` gives its first.)
                value(t, i + 1, found);
            } else {
                found.clear();
            }
            formats = false;
            i = closing(t, i);
        } else if is(t, i, "{")
            || t.get(i)
                .is_some_and(|x| x.kind == Kind::Str && x.line == k.line)
        {
            // (A call without brackets: `L{...}`, `require"x"`.)
            found.clear();
            i = if is(t, i, "{") { closing(t, i) } else { i + 1 };
        } else {
            return i;
        }
    }
}

/// The strings of a table's values, but the key of a locale string. Returns the token after its `}`.
fn table(t: &[Token], open: usize, said: &mut Vec<usize>) -> usize {
    let end = closing(t, open);
    let (mut i, mut first) = (open + 1, true);
    while i + 1 < end {
        if is(t, i, "[") {
            i = closing(t, i) + 1;
        } else if t[i].kind == Kind::Name && is(t, i + 1, "=") {
            i += 2;
        }
        let mut found = vec![];
        let after = value(t, i, &mut found);
        if first {
            // (Also a key chosen by an expression: `{a and "x.y" or "x.z"}`.)
            found.retain(|&s| !key(&t[s].text));
        }
        said.append(&mut found);
        first = false;
        // (To the next field.)
        let mut j = after.max(i);
        while j + 1 < end && !is(t, j, ",") && !is(t, j, ";") {
            j = if is(t, j, "(") || is(t, j, "{") || is(t, j, "[") {
                closing(t, j)
            } else {
                j + 1
            };
        }
        i = j + 1;
    }
    end
}

#[cfg(test)]
mod tests {
    use super::literal_texts;

    #[test]
    fn a_literal_is_seen_wherever_the_text_told_is_built() {
        for src in [
            "b.caption = 'Start now'",
            "p.print(\"Done\")",
            "p.print({\"\", \"Hello there\"})",
            "b = p.add{type = \"button\", caption = {\"\", \"Start now\"}}",
            "b.caption = on and \"Stop now\" or \"Start now\"",
            "b.tooltip = x == \"a\" and \"- stops\" or \"\"",
            "p.create_local_flying_text{position = q, text = \"No room\"}",
            "p.create_local_flying_text({text = {\"\", n, \" left\"}})",
            "f.print({\"\", \"[technology=\" .. name .. \"] researched: \", rec.name, \".\"})",
            "p.print({\"\", (rec.name or \"Engineer\"), \": \", text})",
            "p.print(string.format(\"%d left\", n))",
            "p.print((\"%d left\"):format(n))",
            "p.print({\"ai-engineer.x\", \"by hand\"})",
        ] {
            assert_eq!(literal_texts(src, true).len(), 1, "{src}");
        }
    }

    #[test]
    fn keys_tags_symbols_names_and_what_is_only_compared_are_no_text() {
        for src in [
            "b.caption = \"[item=iron-plate]\"",
            "b.caption = \"+\"",
            "b.caption = \"-> \" .. cut(label, MAX)",
            "rcon.print(\"ok\")",
            "p.print({\"ai-engineer.done\"}) -- caption = \"x y\"",
            "p.print({\"ai-engineer.x\", {a and \"ai-engineer.both\" or \"ai-engineer.one\"}})",
            "p.print({\"?\", {\"item-name.\" .. n}, {\"entity-name.\" .. n}})",
            "p.print({\"\", \"[color=\" .. (c or \"1,1,1\") .. \"]\", who, \":[/color] \", text})",
            "p.print(answer)",
            "p.print({\"ai-engineer.x\", string.format(\"%g\", seconds), (\"%.2f\"):format(n)})",
            "p.print(util.words(\"key\"))",
            "p.print(L(\"assigned-you\", player.name))",
            "p.print(storage[\"chat\"])",
            "b.tooltip = kind == \"wait\" and {\"ai-engineer.wait\"} or tooltip\nb.name = \"go\"",
            "b.caption = caption\nlocal s = \"Start now\"",
            "e.create_local_flying_text{text = {\"ai-engineer.full\"}, color = \"red\"}",
        ] {
            assert_eq!(literal_texts(src, true), [], "{src}");
        }
    }
}

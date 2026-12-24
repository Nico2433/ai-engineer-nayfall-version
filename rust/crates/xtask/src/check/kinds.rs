//! The kinds of goals (`production/goal_kinds.lua`): each one named in its `ORDER` says its answers with `goal_kinds.add`, and no
//! code lists kinds by itself: what differs from kind to kind is an answer of the kind's.
use std::collections::BTreeSet;

const HOME: &str = "mod/scripts/production/goal_kinds.lua";

/// What is wrong, over the mod's files: (path, its lines without comments and spaces).
pub(super) fn problems(files: &[(String, Vec<String>)]) -> Vec<String> {
    let order: BTreeSet<String> = files
        .iter()
        .filter(|(p, _)| p == HOME)
        .flat_map(|(_, lines)| lines)
        .find_map(|l| l.strip_prefix("local ORDER={"))
        .map(|l| {
            crate::js_regex!(r#""(\w+)""#)
                .captures_iter(l)
                .map(|c| c[1].to_string())
                .collect()
        })
        .unwrap_or_default();
    if order.is_empty() {
        return vec![format!("{HOME}: no `local ORDER = {{...}}` on one line")];
    }
    let (mut bad, mut added) = (vec![], BTreeSet::new());
    for (path, lines) in files {
        for (i, line) in lines.iter().enumerate() {
            for c in crate::js_regex!(r#"goal_kinds\.add\("(\w+)""#).captures_iter(line) {
                if !order.contains(&c[1]) {
                    bad.push(format!(
                        "{path}:{}: goal kind `{}` has no place in goal_kinds.lua's ORDER",
                        i + 1,
                        &c[1]
                    ));
                }
                added.insert(c[1].to_string());
            }
            // (A condition may go on on the next line.)
            let next = lines.get(i + 1).map_or("", String::as_str);
            let named = asked(line, &order);
            if !named.is_empty()
                && asked(&format!("{line} {next}"), &order)
                    .iter()
                    .any(|(of, kinds)| kinds.len() > 2 && named.iter().any(|(n, _)| n == of))
            {
                bad.push(format!(
                    "{path}:{}: a list of goal kinds: what differs from kind to kind is an answer of theirs (goal_kinds.of)",
                    i + 1
                ));
            }
        }
    }
    bad.extend(order.difference(&added).map(|kind| {
        format!("{HOME}: `{kind}` is in ORDER and no engine says its answers (goal_kinds.add)")
    }));
    bad
}

/// The kinds a line asks of each table: `g.farm or g.outpost` is g's two.
fn asked(line: &str, order: &BTreeSet<String>) -> Vec<(String, BTreeSet<String>)> {
    let mut of: Vec<(String, BTreeSet<String>)> = vec![];
    for c in crate::js_regex!(r"(\w+)\.(\w+)").captures_iter(line) {
        if order.contains(&c[2]) {
            match of.iter_mut().find(|(name, _)| *name == c[1]) {
                Some((_, kinds)) => {
                    kinds.insert(c[2].to_string());
                }
                None => of.push((c[1].to_string(), BTreeSet::from([c[2].to_string()]))),
            }
        }
    }
    of
}

#[cfg(test)]
mod tests {
    use super::*;

    fn said(engine: &str, other: &str) -> Vec<String> {
        let file = |path: &str, text: &str| (path.to_string(), crate::text_views::lua_lines(text));
        problems(&[
            file(
                HOME,
                "local ORDER = {\"farm\", \"hung\", \"line\"} -- (the first)\n",
            ),
            file("mod/scripts/a.lua", engine),
            file("mod/scripts/b.lua", other),
        ])
    }

    const ALL: &str = "goal_kinds.add(\"farm\", {\n})\ngoal_kinds.add(\"hung\", {})\ngoal_kinds.add(\"line\", {})\n";

    #[test]
    fn every_kind_of_the_order_says_its_answers() {
        assert!(said(ALL, "").is_empty());
        let short = said(
            "goal_kinds.add(\"farm\", {})\ngoal_kinds.add(\"line\", {})",
            "",
        );
        assert!(short.len() == 1 && short[0].contains("`hung`"), "{short:?}");
        let more = said(&format!("{ALL}goal_kinds.add(\"kiln\", {{}})"), "");
        assert!(more.len() == 1 && more[0].contains("`kiln`"), "{more:?}");
    }

    #[test]
    fn no_line_lists_three_kinds() {
        for list in [
            "if not (g.farm or g.hung or g.line) then",
            "return not (g.farm or g.hung or\n  g.line)",
        ] {
            let found = said(ALL, list);
            assert!(
                found.len() == 1 && found[0].contains("b.lua:1"),
                "{found:?}"
            );
        }
        for fine in [
            "if g.farm or g.hung then",
            "if g.farm or g.hung or L.line then",
            "if g.farm then -- not g.hung, g.line",
        ] {
            assert!(said(ALL, fine).is_empty(), "{fine}");
        }
    }
}

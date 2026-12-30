//! Who may cut the job the engineer is at is `job/jobs_break.lua`'s to say (`jobs.may_break`), and a cut isn't a try: no code outside
//! asks a running job for its kind or its `defense` tag by name, and every tick a job keeps is a clock `jobs.resume` knows. The places
//! that asked when the rule came are listed in `breaks.txt`, which may only shrink.
use std::collections::{BTreeMap, BTreeSet};

pub(super) const LIST: &str = "rust/crates/xtask/breaks.txt";
const HOME: &str = "mod/scripts/job/jobs_break.lua";
const JOBS: &str = "mod/scripts/job/jobs.lua";

/// The quoted names in the `local NAME={...}` of `lines` (one line or several).
fn table(lines: &[String], name: &str) -> String {
    let start = format!("local {name}={{");
    let mut out = String::new();
    let mut open = false;
    for line in lines {
        open |= line.starts_with(&start);
        if open {
            out.push_str(line);
            if line.ends_with('}') {
                break;
            }
        }
    }
    out
}

/// The fields of `line` that are given the tick it is now.
fn clocks(line: &str) -> Vec<String> {
    let mut out: Vec<String> = crate::js_regex!(r"[{,](\w+)=game\.tick(?:[,}]|$)")
        .captures_iter(line)
        .map(|c| c[1].to_string())
        .collect();
    for c in crate::js_regex!(r"(?:^|[^\w.,=])((?:[\w.]+,)*[\w.]+)=([^=;]*game\.tick[^;]*)")
        .captures_iter(line)
    {
        for (to, what) in c[1].split(',').zip(c[2].split(',')) {
            let now = what.split(' ').next().unwrap_or(what);
            let set =
                now == "game.tick" || what.contains("orgame.tick") || what.contains("or game.tick");
            if let (true, Some((_, field))) = (set, to.rsplit_once('.')) {
                out.push(field.to_string());
            }
        }
    }
    out
}

/// What is wrong, over the mod's files: (path, its lines without comments and spaces). `list`: the text of `breaks.txt`, a
/// `<file> <name>` a place.
pub(super) fn problems(files: &[(String, Vec<String>)], list: &str) -> Vec<String> {
    let lines_of = |path: &str| {
        files
            .iter()
            .find(|(p, _)| p == path)
            .map_or(&[][..], |(_, l)| l.as_slice())
    };
    let names = |text: &str, at: &str| -> BTreeSet<String> {
        regex::Regex::new(at)
            .expect("a pattern written here")
            .captures_iter(text)
            .map(|c| c[1].to_string())
            .collect()
    };
    let kinds = names(&table(lines_of(HOME), "KINDS"), r#"(\w+)=""#);
    let tags = names(&table(lines_of(HOME), "TAGS"), r#"(\w+)=""#);
    let known = names(&table(lines_of(JOBS), "CLOCKS"), r"(\w+)=");
    if kinds.is_empty() || tags.is_empty() || known.is_empty() {
        return vec![format!("{HOME}, {JOBS}: no KINDS, TAGS or CLOCKS to read")];
    }
    let mut bad = crate::kept::reasonless(LIST, list);
    let mut there: BTreeMap<(String, String), Vec<usize>> = BTreeMap::new();
    let (mut registered, mut tagged) = (BTreeSet::new(), BTreeSet::new());
    for (path, lines) in files {
        for (i, line) in lines.iter().enumerate() {
            for c in crate::js_regex!(r"\bkinds\.(\w+)=").captures_iter(line) {
                registered.insert(c[1].to_string());
            }
            for c in crate::js_regex!(r#"\bdefense="(\w+)""#).captures_iter(line) {
                tagged.insert(c[1].to_string());
            }
            if path != HOME && path != JOBS {
                // (Either way round: `job.kind == "clear"` and `"clear" == job.kind`.)
                let asked = crate::js_regex!(r#"\b(?:job|running|current|trip|dropped|arming|order|mine|j|kind)(?:\.(kind|defense))?(?:==|~=)"(\w+)""#)
                    .captures_iter(line)
                    .map(|c| (c.get(1).map(|m| m.as_str()), c.get(2).map_or("", |m| m.as_str())));
                let reversed = crate::js_regex!(r#""(\w+)"(?:==|~=)(?:[\w.]*\.)?(?:job|running|current|trip|dropped|arming|order|mine|j)\.(kind|defense)\b|"(\w+)"(?:==|~=)kind\b"#)
                    .captures_iter(line)
                    .map(|c| {
                        let said = c.get(1).or(c.get(3)).map_or("", |m| m.as_str());
                        (c.get(2).map(|m| m.as_str()), said)
                    });
                for (of, said) in asked.chain(reversed) {
                    let one = match of {
                        Some("defense") => true,
                        Some(_) => kinds.contains(said),
                        None => false,
                    };
                    if one {
                        there
                            .entry((path.clone(), said.to_string()))
                            .or_default()
                            .push(i + 1);
                    }
                }
            }
            // (base_supply keeps looks round the map there, no jobs.)
            if path.starts_with("mod/scripts/job/")
                && !path.starts_with("mod/scripts/job/base_supply")
                && path != JOBS
            {
                bad.extend(clocks(line).into_iter().filter(|c| !known.contains(c)).map(|c| {
                    format!("{path}:{}: `{c}` holds a tick and jobs.lua's CLOCKS doesn't say what a cut does to it", i + 1)
                }));
            }
        }
    }
    bad.extend(
        kinds
            .difference(&registered)
            .map(|k| format!("{HOME}: `{k}` is in KINDS and no job kind")),
    );
    bad.extend(
        tags.difference(&tagged)
            .map(|t| format!("{HOME}: `{t}` is in TAGS and no job has it")),
    );
    let mut listed: BTreeMap<(String, String), usize> = BTreeMap::new();
    for line in list.lines().map(|l| l.split('#').next().unwrap_or("")) {
        if let Some((file, name)) = line.trim().split_once(' ') {
            *listed.entry((file.into(), name.into())).or_default() += 1;
        }
    }
    for (key, at) in &there {
        if at.len() > listed.get(key).copied().unwrap_or(0) {
            bad.extend(at.iter().map(|i| {
                format!("{}:{i}: asks a job whether it is `{}`: who may cut it is jobs.may_break's to say, where it waits job_chain's", key.0, key.1)
            }));
        }
    }
    for (key, &count) in &listed {
        if there.get(key).map_or(0, Vec::len) < count {
            bad.push(format!(
                "{LIST}: `{} {}` is listed and no longer there: take it out",
                key.0, key.1
            ));
        }
    }
    bad
}

#[cfg(test)]
mod tests {
    use super::*;

    fn said(other: &str, list: &str) -> Vec<String> {
        let file = |path: &str, text: &str| (path.to_string(), crate::text_views::lua_lines(text));
        problems(
            &[
                file(
                    HOME,
                    "local KINDS = {clear = \"fight\"}\nlocal TAGS = {arm = \"arming\"}\n",
                ),
                file(
                    JOBS,
                    "local CLOCKS = {\n  since = \"again\",\n  tick = \"left\",\n}\nkinds.clear = 1\nlocal x = {defense = \"arm\"}\n",
                ),
                file("mod/scripts/job/kind_a.lua", other),
            ],
            list,
        )
    }

    #[test]
    fn a_job_is_asked_by_name_in_one_place() {
        for asks in [
            "if rec.job.kind == \"clear\" then",
            "if \"clear\" == rec.job.kind then",
            "if job.defense ~= \"arm\" then",
        ] {
            let found = said(asks, "");
            assert!(
                found.len() == 1 && found[0].contains("kind_a.lua:1"),
                "{found:?}"
            );
        }
        assert!(said("if job.kind == \"walk\" then", "").is_empty());
        assert!(
            said(
                "if job.kind == \"clear\" then",
                "mod/scripts/job/kind_a.lua clear # why"
            )
            .is_empty()
        );
        let gone = said("", "mod/scripts/job/kind_a.lua clear # why");
        assert!(
            gone.len() == 1 && gone[0].contains("no longer there"),
            "{gone:?}"
        );
    }

    #[test]
    fn every_tick_a_job_keeps_is_a_clock() {
        for sets in [
            "job.seen, job.waited = x, game.tick",
            "job.waited = job.waited or game.tick",
            "return {a = job.a, waited = game.tick, x = 1}",
        ] {
            let found = said(sets, "");
            assert!(
                found.len() == 1 && found[0].contains("`waited`"),
                "{sets}: {found:?}"
            );
        }
        for fine in [
            "job.since = job.since or game.tick",
            "job.waited = game.tick + 30",
            "local now = game.tick",
            "job.scan = {tick = game.tick}",
        ] {
            assert!(said(fine, "").is_empty(), "{fine}: {:?}", said(fine, ""));
        }
    }
}

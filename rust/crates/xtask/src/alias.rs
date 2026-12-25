//! Names that stand for another, written out before `check`'s owner rules read a Lua file, so that a rule that looks for a thing
//! by its name isn't passed by naming it first: `local s = storage`, `local p = storage.pings`, `local t = rec.job`,
//! `local b = rec.built`. Followed only for a `local` given the thing itself (or `… or {}`), as far as its block goes by the
//! indentation. What stays open: a deeper path (`storage.a[i]`, an engineer's record), a name given anything else, what is handed to
//! a function or returned, and a computed name (`s[f]{}`).
use regex::Regex;

/// The names that are not written out: an engineer's record is its users' to write, and the goals are counted where they are read.
const AS_THEY_ARE: [&str; 2] = ["storage.engineers", "storage.goals"];

struct Alias {
    name: String,
    path: String,
    indent: usize,
    used: Regex,
}

/// `src` with every name that stands for another written out. The lines stay the lines.
pub fn expand(src: &str) -> String {
    let given = crate::js_regex!(
        r"\blocal (\w+) *= *(storage(?:\.\w+)?|[\w.\[\]]+\.(?:job|held_order|built))(?: or \{\})?( *(?:;|$|--)| +[A-Za-z_]\w*)"
    );
    let mut aliases: Vec<Alias> = vec![];
    let mut out = String::new();
    for line in src.lines() {
        let indent = line.len() - line.trim_start().len();
        if !line.trim().is_empty() {
            aliases.retain(|a| a.indent <= indent);
        }
        let mut line = line.to_string();
        aliases.retain(|a| !bound_again(&line, &a.name));
        // (The declarations of this line, each written out from where it stands.)
        let mut from = 0;
        while let Some(c) = given.captures_at(&line, from) {
            from = c.get(2).map_or(line.len(), |m| m.end());
            let (name, path) = (c[1].to_string(), c[2].to_string());
            if matches!(c[3].trim(), "or" | "and") || AS_THEY_ARE.contains(&path.as_str()) {
                continue;
            }
            let used = Regex::new(&format!(r"(^|[^\w.:]){name}\b")).expect("a name is a pattern");
            let after = c.get(0).map_or(line.len(), |m| m.end() - c[3].len());
            aliases.retain(|a| a.name != name);
            let mut rest = line.split_off(after);
            written(&mut rest, &used, &path);
            line += &rest;
            aliases.push(Alias {
                name,
                path,
                indent,
                used,
            });
        }
        for a in &aliases {
            // (Its own declaration on this line was done above.)
            if !line.contains(&format!("local {} ", a.name)) {
                written(&mut line, &a.used, &a.path);
            }
        }
        out.push_str(&line);
        out.push('\n');
    }
    out
}

/// Whether the line gives the name something else: assigned, declared, a parameter or a loop's variable.
fn bound_again(line: &str, name: &str) -> bool {
    Regex::new(&format!(
        r"^\s*{name}\s*(,[\w\s,.]*)?=([^=]|$)|\blocal (\w+\s*,\s*)*{name}\b|\bfunction\b[^()]*\([^)]*\b{name}\b|\bfor [\w\s,]*\b{name}\b[\w\s,]*(\bin\b|=)"
    ))
    .is_ok_and(|re| re.is_match(line))
}

/// `line` with each use of the name written as `path`. A field of that name in a table (`{job = …}`) is no use of it.
fn written(line: &mut String, used: &Regex, path: &str) {
    let mut out = String::new();
    let mut done = 0;
    for c in used.captures_iter(line) {
        let (Some(all), Some(before)) = (c.get(0), c.get(1)) else {
            continue;
        };
        let head = line[..before.end()].trim_end();
        let tail = line[all.end()..].trim_start();
        let key = (head.ends_with('{') || head.ends_with(','))
            && tail.starts_with('=')
            && !tail.starts_with("==");
        if !key {
            out.push_str(&line[done..before.end()]);
            out.push_str(path);
            done = all.end();
        }
    }
    out.push_str(&line[done..]);
    *line = out;
}

#[cfg(test)]
mod tests {
    use super::expand;

    #[test]
    fn a_name_for_the_thing_is_written_out() {
        for (src, want) in [
            (
                "local s = storage\ns.zz = 1",
                "local s = storage\nstorage.zz = 1",
            ),
            (
                "local p = storage.pings p[id] = nil",
                "local p = storage.pings storage.pings[id] = nil",
            ),
            (
                "local q = storage.pings or {}\nq[1] = 2",
                "local q = storage.pings or {}\nstorage.pings[1] = 2",
            ),
            (
                "local task = rec.job return task.kind",
                "local task = rec.job return rec.job.kind",
            ),
            (
                "local b = r.built\nfor k in pairs(b) do end",
                "local b = r.built\nfor k in pairs(r.built) do end",
            ),
            (
                "local job = rec.job\nx = {job = job, a = 1}",
                "local job = rec.job\nx = {job = rec.job, a = 1}",
            ),
        ] {
            assert_eq!(expand(src), format!("{want}\n"), "{src}");
        }
    }

    #[test]
    fn a_name_stands_for_it_only_as_far_as_its_block_and_until_it_is_given_another() {
        for src in [
            "if x then\n  local s = storage\nend\ns.zz = 1",
            "local s = storage\ns = {}\ns.zz = 1",
            "local s = storage\nlocal function f(a, s) s.zz = 1 end",
            "local s = storage\nfor _, s in pairs(x) do s.zz = 1 end",
            "local n = storage.count + 1\nn.zz = 1",
            "local n = storage.a or other\nn.zz = 1",
            "local r = storage.engineers\nr.zz = 1",
            "local r = storage.x[id]\nr.zz = 1",
            "local s = storage\nx.s.zz = 1",
        ] {
            let out = expand(src);
            let last = out.lines().last().unwrap_or("");
            assert_eq!(last, src.lines().last().unwrap_or(""), "{src}");
        }
    }
}

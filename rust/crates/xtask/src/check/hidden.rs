/// Where a local, parameter or loop variable has the name of a module the file requires and a field of that module is then
/// used through it, inside its scope: (line, name, field). The module itself is out of reach there, so that's a nil value or
/// worse when it runs. The same name used for something else (`proto`, `enemies`) is left alone, except at the file's own
/// level: declared again there, the name is told whether used or not (an empty field). `modules`: (name as
/// required, text). A scope is read by indentation: it ends at the first line indented less, or at its own `end`.
pub(super) fn hidden_modules(
    text: &str,
    modules: &[(String, String)],
) -> Vec<(usize, String, String)> {
    let require = crate::js_regex!(r#"(?m)^local (\w+) = require\("([\w.]+)"\)"#);
    let strings = crate::js_regex!(r#""(?:\\.|[^"\\])*"|'(?:\\.|[^'\\])*'"#);
    let binds = [
        crate::js_regex!(r"\blocal\s+([\w \t,]+?)\s*(?:=|$)"),
        crate::js_regex!(r"\blocal function (\w+)"),
        crate::js_regex!(r"\bfunction[\w \t.:]*\(([^)]*)\)"),
        crate::js_regex!(r"\bfor\s+([\w \t,]+?)\s*(?:=|\bin\b)"),
    ];
    let access = crate::js_regex!(r"\b(\w+)\.(\w+)");
    let field = crate::js_regex!(r"(?:\bM|\bfunction \w+)\.(\w+)");
    let fields: std::collections::HashMap<&str, std::collections::HashSet<&str>> = require
        .captures_iter(text)
        .filter_map(|c| {
            let (name, path) = (c.get(1)?.as_str(), c.get(2)?.as_str());
            let source = &modules.iter().find(|m| m.0 == path)?.1;
            let has = field.captures_iter(source).filter_map(|f| f.get(1));
            Some((name, has.map(|f| f.as_str()).collect()))
        })
        .collect();
    let lines: Vec<String> = text
        .lines()
        .map(|l| {
            let l = strings.replace_all(l, "\"\"");
            l.split("--").next().unwrap_or("").to_string()
        })
        .collect();
    let indent = |l: &str| l.len() - l.trim_start().len();
    let mut out = vec![];
    for (i, line) in lines.iter().enumerate() {
        if require.is_match(text.lines().nth(i).unwrap_or("")) {
            continue;
        }
        let names = binds.iter().enumerate().flat_map(|(kind, re)| {
            re.captures_iter(line)
                .flat_map(|c| c.get(1).map_or("", |m| m.as_str()).split(','))
                .map(move |name| (kind, name.trim()))
        });
        let start = line.trim_start();
        let opens = ["function", "local function", "for "]
            .iter()
            .any(|w| start.starts_with(w));
        for (kind, name) in names {
            let Some(has) = fields.get(name) else {
                continue;
            };
            // (The file's own level: declared again there at all, the module is gone for whatever comes below.)
            if kind < 2 && indent(line) == 0 {
                out.push((i + 1, name.to_string(), String::new()));
                continue;
            }
            // (A function's own name is seen after its `end` too, unlike its parameters.)
            let block = opens && kind != 1;
            // (`local x = x.field()` still reads the module on its own line.)
            let own_line = block || line.contains("function");
            let scope = lines.iter().skip(i).take_while(|l| {
                l.trim().is_empty()
                    || indent(l) > indent(line)
                    || *l == line
                    || (indent(l) == indent(line) && !(block && l.trim_start().starts_with("end")))
            });
            let used = scope
                .enumerate()
                .skip(usize::from(!own_line))
                .flat_map(|(k, l)| access.captures_iter(l).map(move |c| (k, l, c)))
                .find(|(_, l, c)| {
                    let at = c.get(0).map_or(0, |m| m.start());
                    &c[1] == name && has.contains(&c[2]) && !l[..at].ends_with(['.', ':'])
                });
            if let Some((_, _, c)) = used {
                out.push((i + 1, name.to_string(), c[2].to_string()));
            }
        }
    }
    out
}

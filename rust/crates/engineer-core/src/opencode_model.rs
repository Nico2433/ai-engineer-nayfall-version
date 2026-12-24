//! OpenCode's model ids: reading `opencode models`, and turning what a person typed (or an older config kept) into the exact
//! `provider/model` OpenCode takes. A name that isn't one ("DeepSeekV4.1", a label) is never sent to OpenCode as it is: it is
//! resolved against what `opencode models` lists, or refused with a message.
use regex::Regex;
use std::sync::LazyLock;

static ANSI: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"\x1b(?:\[[0-?]*[ -/]*[@-~]|\][^\x07\x1b]*(?:\x07|\x1b\\)|[@-Z\\-_])").unwrap()
});

/// The model ids in `opencode models` output: one per line, however the terminal dressed it (Windows CRLF, a byte-order mark,
/// colour codes, a banner or log line, which aren't ids and are dropped).
pub fn parse_models(text: &str) -> Vec<String> {
    let text = text.trim_start_matches('\u{feff}');
    ANSI.replace_all(text, "")
        .lines()
        .map(|l| l.trim().to_string())
        .filter(|l| opencode_id(l))
        .collect()
}

/// A name with case and separators taken out: "DeepSeekV4.1" and "deepseek-v4.1" are one.
fn key(s: &str) -> String {
    s.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

/// A model OpenCode can be given: `provider/model` (a model of a local server is `local/<name>`).
pub fn is_exact(model: &str) -> bool {
    opencode_id(model.trim())
}

/// The exact id for `model`. `listed` is what `opencode models` printed (may be empty when it couldn't be asked).
/// - `provider/model`: returned as written, in the listed spelling when the list has it (case aside).
/// - anything else: the one listed model it names (case and separators aside, or the start of one model's name); Err with
///   what to do when none or several do. Never returned unchanged.
pub fn resolve(model: &str, listed: &[String]) -> Result<String, String> {
    let m = model.trim();
    if is_exact(m) {
        let lower = m.to_lowercase();
        return Ok(listed
            .iter()
            .find(|l| l.to_lowercase() == lower)
            .cloned()
            .unwrap_or_else(|| m.to_string()));
    }
    let wanted = key(m);
    if wanted.is_empty() {
        return Err(
            "OpenCode's model is empty: write it as provider/model (`opencode models` lists them)."
                .into(),
        );
    }
    if listed.is_empty() {
        return Err(format!(
            "OpenCode's model \"{m}\" isn't written as provider/model, and OpenCode's model list couldn't be read to find it. Write it as provider/model (`opencode models` lists them)."
        ));
    }
    // (The model's own name: after the last "/", for a provider that nests ("openrouter/deepseek/deepseek-v4.1").)
    let part = |id: &str| id.rsplit_once('/').map(|(_, p)| key(p)).unwrap_or_default();
    let same: Vec<&String> = listed.iter().filter(|id| part(id) == wanted).collect();
    let found: Vec<&String> = if same.is_empty() && wanted.len() >= 3 {
        listed
            .iter()
            .filter(|id| part(id).starts_with(&wanted))
            .collect()
    } else {
        same
    };
    match found.as_slice() {
        [one] => Ok((*one).clone()),
        [] => Err(format!(
            "OpenCode has no model called \"{m}\". Write it as provider/model, one of `opencode models` (for example {}).",
            listed
                .first()
                .map(String::as_str)
                .unwrap_or("opencode/big-pickle")
        )),
        many => Err(format!(
            "\"{m}\" is more than one OpenCode model ({}{}): write which as provider/model.",
            many.iter()
                .take(5)
                .map(|s| s.as_str())
                .collect::<Vec<_>>()
                .join(", "),
            if many.len() > 5 { ", ..." } else { "" }
        )),
    }
}

/// `^[\w.-]+\/\S+$` (ASCII word characters, as JavaScript's \w).
pub fn opencode_id(line: &str) -> bool {
    let Some((head, tail)) = line.split_once('/') else {
        return false;
    };
    !head.is_empty()
        && head
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '-'))
        && !tail.is_empty()
        && !tail.chars().any(|c| c.is_whitespace())
}

/// An OpenCode model that runs on the free quota every anonymous user shares (it runs out; a signed-in plan's models don't
/// use it): the ids ending in `-free`, and OpenCode's own `big-pickle`.
pub fn opencode_free(id: &str) -> bool {
    let (provider, model) = id.split_once('/').unwrap_or(("opencode", id));
    provider == "opencode" && (model.ends_with("-free") || model == "big-pickle")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn list() -> Vec<String> {
        parse_models(
            "opencode/big-pickle\nopencode/deepseek-v4.1-flash-free\nanthropic/claude-haiku-4-5\nopenrouter/deepseek/deepseek-v4.1\nopenai/gpt-5\nopenai/gpt-5-mini\n",
        )
    }

    #[test]
    fn the_model_list_is_read_through_windows_line_ends_colours_a_bom_and_banners() {
        let raw = "\u{feff}\x1b[2K\x1b[1G\r\nOpenCode 2.5.1\r\n\x1b[32mopencode/big-pickle\x1b[0m\r\n  opencode/deepseek-v4.1-flash-free  \r\nINFO 2026-12-18 loading config C:/Users/a/x\r\n\x1b]0;opencode\x07anthropic/claude-haiku-4-5\r\n";
        assert_eq!(
            parse_models(raw),
            [
                "opencode/big-pickle",
                "opencode/deepseek-v4.1-flash-free",
                "anthropic/claude-haiku-4-5"
            ]
        );
        assert!(parse_models("").is_empty());
        assert!(parse_models("Error: not signed in\r\n").is_empty());
    }

    #[test]
    fn an_exact_id_stays_and_takes_the_listed_spelling() {
        assert_eq!(
            resolve("opencode/deepseek-v4.1-flash-free", &list()).unwrap(),
            "opencode/deepseek-v4.1-flash-free"
        );
        assert_eq!(
            resolve("OpenCode/Big-Pickle", &list()).unwrap(),
            "opencode/big-pickle"
        );
        // Not listed (a provider not signed in to, a local server): kept as written, OpenCode says what it thinks.
        assert_eq!(resolve("local/qwen3", &[]).unwrap(), "local/qwen3");
        assert_eq!(resolve("x/y", &list()).unwrap(), "x/y");
    }

    #[test]
    fn a_bare_or_display_name_is_resolved_against_the_list_never_passed_on() {
        let l = list();
        // The owner's friend's case: a display-style name with no provider. A model of that exact name wins over longer ones.
        assert_eq!(
            resolve("DeepSeekV4.1", &l).unwrap(),
            "openrouter/deepseek/deepseek-v4.1"
        );
        let only_free = parse_models("opencode/big-pickle\nopencode/deepseek-v4.1-flash-free\n");
        assert_eq!(
            resolve("DeepSeekV4.1", &only_free).unwrap(),
            "opencode/deepseek-v4.1-flash-free"
        );
        assert_eq!(resolve("big pickle", &l).unwrap(), "opencode/big-pickle");
        assert_eq!(resolve("BigPickle", &l).unwrap(), "opencode/big-pickle");
        assert_eq!(
            resolve("claude-haiku-4.5", &l).unwrap(),
            "anthropic/claude-haiku-4-5"
        );
        assert_eq!(
            resolve("deepseek v4.1 flash free", &l).unwrap(),
            "opencode/deepseek-v4.1-flash-free"
        );
    }

    #[test]
    fn a_name_that_fits_several_or_none_or_an_unreadable_list_is_refused_with_what_to_do() {
        let l = list();
        let two = parse_models("a/deepseek-v4.1\nb/deepseek/deepseek-v4.1\nc/other\n");
        let e = resolve("DeepSeekV4.1", &two).unwrap_err();
        assert!(
            e.contains("more than one") && e.contains("provider/model"),
            "{e}"
        );
        assert!(
            e.contains("a/deepseek-v4.1") && e.contains("b/deepseek/deepseek-v4.1"),
            "{e}"
        );
        let e = resolve("gpt", &l).unwrap_err();
        assert!(e.contains("more than one"), "{e}");
        let e = resolve("nonexistent-model", &l).unwrap_err();
        assert!(
            e.contains("no model called") && e.contains("opencode models"),
            "{e}"
        );
        let e = resolve("DeepSeekV4.1", &[]).unwrap_err();
        assert!(e.contains("couldn't be read"), "{e}");
        assert!(resolve("  ", &l).is_err());
        // Too short a name never matches by its start.
        assert!(resolve("o", &l).is_err());
    }
}

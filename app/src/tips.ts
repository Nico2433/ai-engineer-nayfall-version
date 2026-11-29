// The game's Tips and Tricks for a planet (the mod's `tips` op): parsing its reply and making the text fit a prompt.

export type Tip = {
  id: string;
  title: string;
  text: string;
  /** Above 0: a tip under another (the tips window indents it); dropped first when over the budget. */
  indent: number;
};

/** Per tip and for all of them, in characters (title plus text). */
export const TIP_MAX = 400;
export const TIPS_MAX = 1200;

const RECORD = "\x1e";
const UNIT = "\x1f";
/** Starts the line mod/control.lua prints when printing the texts failed. */
export const PRINT_FAILED = "\x15";

/**
 * `[img=...]`: a prototype's sprite (`item/iron-plate`, `item.iron-plate`) -> its name; utility sprites and
 * file paths -> nothing.
 */
function imgName(value: string): string {
  if (/^__|\.(png|jpe?g)$/i.test(value)) return "";
  const m = value.match(/^([a-z-]+)[./]([^/]+)$/);
  if (!m || m[1] === "utility" || m[1] === "file") return "";
  return m[2]!;
}

/**
 * The `tips` op's reply: a JSON line ({ok, ids, indent}), then each tip as title \x1f text, tips separated by
 * \x1e (texts hold newlines and quotes, so they aren't JSON). Throws on an error reply or a count mismatch.
 */
export function parseTips(reply: string): Tip[] {
  const cut = reply.indexOf("\n");
  const head = cut < 0 ? reply : reply.slice(0, cut);
  let header: { ok?: boolean; error?: string; ids?: string[]; indent?: number[] };
  try {
    header = JSON.parse(head);
  } catch {
    throw new Error(reply.includes("Unknown command") ? "The AI Engineer mod isn't enabled in this game" : `Unexpected reply from Factorio: ${reply.slice(0, 200)}`);
  }
  if (header.ok !== true) throw new Error(String(header.error || "Request failed"));
  const ids = header.ids ?? [];
  if (ids.length === 0) return [];
  const body = (cut < 0 ? "" : reply.slice(cut + 1)).replace(/\n$/, "");
  const failed = body.indexOf(PRINT_FAILED);
  if (failed >= 0) throw new Error(`The mod couldn't print the tips' texts: ${body.slice(failed + 1).split("\n")[0]}`);
  if (body === "") throw new Error(`The tips reply has no texts for ${ids.length} tips`);
  const records = body.split(RECORD);
  if (records.length !== ids.length) throw new Error(`The tips reply has ${records.length} texts for ${ids.length} tips`);
  return ids.map((id, i) => {
    const record = records[i]!;
    const at = record.indexOf(UNIT);
    return {
      id,
      title: at < 0 ? record : record.slice(0, at),
      text: at < 0 ? "" : record.slice(at + 1),
      indent: header.indent?.[i] ?? 0,
    };
  });
}

/** A word's simple stem for comparing names with the words after them: lowercase, a trailing s, then e, off. */
const stem = (word: string) => word.toLowerCase().replace(/s$/, "").replace(/e$/, "");

/**
 * Whether the words right after a tag (before any punctuation; as many as the name has parts plus one, at most 3)
 * repeat the last part of its name: "[entity=wooden-wall] walls", "[img=airborne-pollutant/noise] loud noises".
 */
function echoed(name: string, rest: string): boolean {
  const parts = name.split("-");
  const last = stem(parts.at(-1) ?? "");
  if (!last) return false;
  const words = (rest.match(/^[^.,;:!?()[\]]*/)?.[0] ?? "").split(/\s+/).filter(Boolean);
  return words.slice(0, Math.min(3, parts.length + 1)).some((w) => stem(w) === last);
}

/**
 * Rich text and placeholders out: `[item=wood]` -> wood (internal names kept, any `[type=name,...]`), dropped when
 * the text right after already says it (`[entity=wooden-wall] walls` -> walls; see echoed),
 * `[img=item/wood]` -> wood (see imgName), `[tooltip=Text,key]` -> Text, colors, fonts and closing tags removed,
 * a key binding -> "the x key", other `__X__` placeholders removed, whitespace collapsed.
 */
export function cleanText(text: string): string {
  return text
    .replace(/\[\/?([a-z-]+)(?:=([^\]]*))?\]/g, (match: string, tag: string, value: string | undefined, at: number, all: string) => {
      if (value === undefined || tag === "color" || tag === "font" || tag === "gps") return "";
      const name = tag === "img" ? imgName(value) : (value.split(",")[0] ?? "");
      return name && echoed(name, all.slice(at + match.length)) ? "" : name;
    })
    // A headless server prints a key binding (__CONTROL__clear-cursor__) as this.
    .replace(/Unknown control sequence: "([^"]*)"/g, "the $1 key")
    // Placeholders left untranslated: with a control name, an index, or neither.
    .replace(/__ALT_CONTROL(?:_MODIFIER)?__\d+__[a-z0-9-]+__/g, "")
    .replace(/__CONTROL(?:_MODIFIER)?__[a-z0-9-]+__/g, "")
    .replace(/__ALT_CONTROL_[A-Z_]+__\d+__/g, "")
    .replace(/__[A-Z0-9][A-Z0-9_]*__/g, "")
    .replace(/\s+/g, " ")
    .trim();
}

/** Cut to `max` characters at a sentence end past half of it, else at a word, with an ellipsis. */
export function capText(text: string, max: number): string {
  if (text.length <= max) return text;
  if (max < 2) return "";
  const head = text.slice(0, max);
  const sentence = Math.max(head.lastIndexOf(". "), head.lastIndexOf("! "), head.lastIndexOf("? "), head.endsWith(".") ? max - 1 : -1);
  if (sentence + 1 >= max / 2) return head.slice(0, sentence + 1);
  const word = head.lastIndexOf(" ");
  return (word > 0 ? head.slice(0, word) : head.slice(0, max - 1)) + "…";
}

const size = (t: Tip) => t.title.length + t.text.length;

/**
 * Cleaned, each tip within TIP_MAX (a tip whose title alone leaves no room for text is dropped) and all within
 * TIPS_MAX: indented tips dropped first, last ones first.
 */
export function fitTips(tips: Tip[], tipMax = TIP_MAX, totalMax = TIPS_MAX): Tip[] {
  const out = tips
    .map((t) => ({ ...t, title: cleanText(t.title), text: cleanText(t.text) }))
    .filter((t) => (t.title || t.text) && t.title.length < tipMax)
    .map((t) => ({ ...t, text: capText(t.text, tipMax - t.title.length) }));
  let total = out.reduce((n, t) => n + size(t), 0);
  while (total > totalMax && out.length > 0) {
    let drop = out.findLastIndex((t) => t.indent > 0);
    if (drop < 0) drop = out.length - 1;
    total -= size(out[drop]!);
    out.splice(drop, 1);
  }
  return out;
}

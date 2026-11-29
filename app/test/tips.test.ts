import { expect, test } from "bun:test";
import { capText, cleanText, fitTips, parseTips, PRINT_FAILED, TIP_MAX, TIPS_MAX, type Tip } from "../src/tips";

test("the tips reply: a JSON line, then title \\x1f text per tip, separated by \\x1e (texts keep newlines and quotes)", () => {
  const reply = `{"ids":["a","b"],"indent":[0,1],"ok":true}\nTitle A\x1fLine one\nLine "two"\x1eTitle B\x1fBody B\n`;
  expect(parseTips(reply)).toEqual([
    { id: "a", title: "Title A", text: 'Line one\nLine "two"', indent: 0 },
    { id: "b", title: "Title B", text: "Body B", indent: 1 },
  ]);
});

test("no tips, errors and a wrong count", () => {
  expect(parseTips(`{"ok":true,"surface":"nauvis"}\n`)).toEqual([]);
  expect(() => parseTips(`{"ok":false,"error":"Not paired"}\n`)).toThrow("Not paired");
  expect(() => parseTips(`{"ids":["a","b"],"ok":true}\nA\x1fonly one\n`)).toThrow("1 texts for 2 tips");
  expect(() => parseTips("Unknown command \"aie\".")).toThrow("isn't enabled");
});

test("ids without texts, and the mod's marker when printing them failed, are errors", () => {
  expect(() => parseTips(`{"ids":["a"],"ok":true}\n`)).toThrow("no texts for 1 tips");
  expect(() => parseTips(`{"ids":["a"],"ok":true}`)).toThrow("no texts for 1 tips");
  expect(() => parseTips(`{"ids":["a"],"ok":true}\n${PRINT_FAILED}print failed: too many parameters\n`))
    .toThrow("couldn't print the tips' texts: print failed: too many parameters");
});

test("rich text becomes plain names; colors, fonts and placeholders go", () => {
  expect(cleanText("Mine [item=wood] and [fluid=steam] on [planet=lignumis], [tile=water], [entity=tree-01]."))
    .toBe("Mine wood and steam on lignumis, water, tree-01.");
  expect(cleanText("[technology=steel-processing] [recipe=iron-gear-wheel] [item=iron-plate,quality=rare]"))
    .toBe("steel-processing iron-gear-wheel iron-plate");
  expect(cleanText("[img=utility/warning_icon] Look [color=red]here[/color] [font=default-bold]now[/font]"))
    .toBe("Look here now");
  expect(cleanText("Press __CONTROL__rotate__ or __ALT_CONTROL__1__build__ to __CONTROL_STYLE_BEGIN__go__CONTROL_STYLE_END__.\n\n  Done"))
    .toBe("Press or to go. Done");
  // What a headless server prints for __CONTROL__clear-cursor__.
  expect(cleanText('Clear it using Unknown control sequence: "clear-cursor", which returns it.'))
    .toBe("Clear it using the clear-cursor key, which returns it.");
});

test("images: prototype refs keep their name, utility sprites and files go", () => {
  expect(cleanText("[img=item/iron-plate] [img=item.iron-plate] [img=airborne-pollutant/noise]")).toBe("iron-plate iron-plate noise");
  expect(cleanText("A [img=utility/warning_icon] B [img=__base__/graphics/icons/coal.png] C [img=file/x.png] D")).toBe("A B C D");
});

test("a tooltip tag keeps its text", () => {
  expect(cleanText("See [tooltip=Spoiling,gui.spoil-tooltip] here")).toBe("See Spoiling here");
});

test("a long text is cut at a sentence end past half the cap, else at a word", () => {
  expect(capText("One two three four. Five six.", 24)).toBe("One two three four.");
  expect(capText("One two. Three four five.", 20)).toBe("One two. Three four…");
  expect(capText("Short.", 20)).toBe("Short.");
  expect(capText("no sentence end here at all", 12)).toBe("no sentence…");
});

test("caps: each tip within 400, all within 1,200, indented tips dropped first", () => {
  const sentence = "This is a sentence of words. ";
  const tip = (id: string, indent: number): Tip => ({ id, title: `[planet=gleba] ${id}`, text: sentence.repeat(30), indent });
  const fit = fitTips([tip("a", 0), tip("b", 1), tip("c", 0), tip("d", 1), tip("e", 0)]);
  for (const t of fit) {
    expect(t.title.length + t.text.length).toBeLessThanOrEqual(TIP_MAX);
    expect(t.text.endsWith(".")).toBe(true);
  }
  expect(fit.reduce((n, t) => n + t.title.length + t.text.length, 0)).toBeLessThanOrEqual(TIPS_MAX);
  expect(fit.map((t) => t.id)).toEqual(["a", "c", "e"]);
  expect(fit[0]!.title).toBe("gleba a");
});

test("a tip whose title alone fills the cap is dropped; titles count toward it", () => {
  const fit = fitTips([
    { id: "long", title: "T".repeat(50), text: "x", indent: 0 },
    { id: "ok", title: "Title", text: "Some words here. And more words after that.", indent: 0 },
  ], 30);
  expect(fit.map((t) => t.id)).toEqual(["ok"]);
  expect(fit[0]!.title.length + fit[0]!.text.length).toBeLessThanOrEqual(30);
});

test("a tag's name is dropped when the words right after it already say it", () => {
  expect(cleanText("sensitive to [img=airborne-pollutant/noise] loud noises")).toBe("sensitive to loud noises");
  expect(cleanText("[entity=wooden-wall] walls")).toBe("walls");
  expect(cleanText("[item=iron-plate] iron plates")).toBe("iron plates");
  expect(cleanText("[item=coal] for the boiler")).toBe("coal for the boiler");
});

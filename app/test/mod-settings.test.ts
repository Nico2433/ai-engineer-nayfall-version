import { expect, test } from "bun:test";
import { encodeModSettings } from "../../scripts/mod-settings";

// ASCII as hex, so the expected bytes below read as the file's structure.
const a = (s: string) => [...s].map((c) => c.charCodeAt(0).toString(16).padStart(2, "0")).join(" ");

test("mod-settings.dat: header, startup settings by name, empty runtime sections", () => {
  const bytes = encodeModSettings("2.1.25", { n: 1.5, "aps-planet": "fulgora", b: true });
  const expected = [
    "02 00 01 00 19 00 00 00 00", // 2.1.25 build 0, then a zero byte
    "05 00 03 00 00 00", // root dictionary, 3 entries
    `00 07 ${a("startup")} 05 00 03 00 00 00`, // sorted by name below
    `00 0a ${a("aps-planet")} 05 00 01 00 00 00 00 05 ${a("value")} 03 00 00 07 ${a("fulgora")}`,
    `00 01 ${a("b")} 05 00 01 00 00 00 00 05 ${a("value")} 01 00 01`,
    `00 01 ${a("n")} 05 00 01 00 00 00 00 05 ${a("value")} 02 00 00 00 00 00 00 00 f8 3f`,
    `00 0e ${a("runtime-global")} 05 00 00 00 00 00`,
    `00 10 ${a("runtime-per-user")} 05 00 00 00 00 00`,
  ].join(" ");
  expect(Buffer.from(bytes).toString("hex").match(/../g)!.join(" ")).toBe(expected);
});

test("mod-settings.dat: long strings get a 32-bit length", () => {
  const bytes = encodeModSettings("2.1.25", { s: "x".repeat(300) });
  const at = Buffer.from(bytes).indexOf(Buffer.from([3, 0, 0, 255]));
  expect([...bytes.slice(at + 4, at + 8)]).toEqual([0x2c, 0x01, 0, 0]);
});

test("mod-settings.dat: a bad version throws", () => {
  expect(() => encodeModSettings("2.1", {})).toThrow();
});

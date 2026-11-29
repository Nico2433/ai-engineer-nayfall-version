// Factorio's mod-settings.dat: a version header and a property tree (wiki: Mod settings file format, Property
// tree). No command-line flag sets a startup setting, so a test writes this into its mods folder before --create.

export type StartupValue = string | number | boolean;

/**
 * `version`: "major.minor.patch" of the game (data/base/info.json). The build number is written as 0, which
 * the game accepts (startServer reads every setting back). `startup`: setting name -> value; the runtime
 * sections are left empty (their defaults apply).
 */
export function encodeModSettings(version: string, startup: Record<string, StartupValue>): Uint8Array {
  const parts = version.split(".").map(Number);
  if (parts.length !== 3 || parts.some((n) => !Number.isInteger(n) || n < 0 || n > 0xffff)) throw new Error(`Bad game version ${version}`);
  const out: number[] = [];
  const u16 = (n: number) => out.push(n & 0xff, (n >> 8) & 0xff);
  const u32 = (n: number) => out.push(n & 0xff, (n >>> 8) & 0xff, (n >>> 16) & 0xff, (n >>> 24) & 0xff);
  // A string: "empty" flag (0), then its length (one byte under 255, else 255 and a 32-bit length), then UTF-8.
  const text = (s: string) => {
    const bytes = new TextEncoder().encode(s);
    out.push(0);
    if (bytes.length < 255) out.push(bytes.length);
    else (out.push(255), u32(bytes.length));
    out.push(...bytes);
  };
  // Each value: its type, the "any type" flag (0), then the data.
  const value = (v: StartupValue | Map<string, unknown>): void => {
    if (v instanceof Map) {
      out.push(5, 0);
      u32(v.size);
      for (const [k, inner] of v) (text(k), value(inner as StartupValue | Map<string, unknown>));
    } else if (typeof v === "boolean") out.push(1, 0, v ? 1 : 0);
    else if (typeof v === "number") {
      out.push(2, 0);
      const b = new Uint8Array(8);
      new DataView(b.buffer).setFloat64(0, v, true);
      out.push(...b);
    } else (out.push(3, 0), text(v));
  };
  for (const n of [...parts, 0]) u16(n);
  out.push(0);
  const settings = new Map(Object.entries(startup).sort(([a], [b]) => (a < b ? -1 : a > b ? 1 : 0)).map(([k, v]) => [k, new Map([["value", v]])]));
  value(new Map<string, unknown>([["startup", settings], ["runtime-global", new Map()], ["runtime-per-user", new Map()]]));
  return new Uint8Array(out);
}

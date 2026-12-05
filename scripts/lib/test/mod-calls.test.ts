import { test, expect } from "bun:test";
import { readFileSync } from "node:fs";
import { join } from "node:path";

// A static check on the mod's biggest modules: every `M.name(` call has a `function M.name` or an `M.name =` (also in a multiple assignment)
// somewhere in the same file, so a deleted helper can't survive until a game crashes on it.
for (const file of ["autopilot", "cells"]) {
  test(`${file}.lua: every M.x( call has a definition`, () => {
    const src = readFileSync(join(import.meta.dir, "..", "..", "..", "mod", "scripts", `${file}.lua`), "utf8");
    const defined = new Set<string>();
    for (const m of src.matchAll(/function M\.(\w+)/g)) defined.add(m[1]!);
    for (const m of src.matchAll(/^((?:M\.\w+\s*,\s*)*M\.\w+)\s*=/gm)) for (const n of m[1]!.matchAll(/M\.(\w+)/g)) defined.add(n[1]!);
    const missing = [...new Set([...src.matchAll(/\bM\.(\w+)\(/g)].map((m) => m[1]!))].filter((n) => !defined.has(n));
    expect(missing).toEqual([]);
  });
}

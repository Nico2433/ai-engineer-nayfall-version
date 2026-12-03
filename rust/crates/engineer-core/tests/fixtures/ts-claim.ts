// Prints whether the TS app's claimInstance(port) succeeds; with `hold`, keeps the claim until stdin closes.
import { claimInstance } from "../../../../../app/src/instance";

const port = Number(process.argv[2]);
const ok = await claimInstance(port);
process.stdout.write(ok ? "claimed\n" : "other\n");
if (process.argv[3] === "hold" && ok) {
  await Bun.stdin.text();
  process.exit(0);
}
process.exit(0);

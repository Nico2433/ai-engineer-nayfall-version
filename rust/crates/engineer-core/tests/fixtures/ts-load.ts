// Prints what the TS app loads from AI_ENGINEER_HOME (keyring off, every slot read).
import { loadConfig } from "../../../../../app/src/config";

const loaded = await loadConfig({ env: { AI_ENGINEER_NO_KEYRING: "1" }, warn: () => {}, slots: ["anthropic", "openai", "local", "rcon"] });
process.stdout.write(JSON.stringify(loaded));

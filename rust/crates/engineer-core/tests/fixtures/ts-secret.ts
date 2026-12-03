// `bun ts-secret.ts get|set|delete <service> <name> [value]` through Bun.secrets, as app/src/credentials.ts does.
const [op, service, name, value] = process.argv.slice(2);
if (op === "get") process.stdout.write(JSON.stringify((await Bun.secrets.get({ service, name })) ?? null));
else if (op === "set") await Bun.secrets.set({ service, name, value: value! });
else if (op === "delete") process.stdout.write(String(await Bun.secrets.delete({ service, name })));

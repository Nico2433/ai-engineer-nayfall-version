import type Anthropic from "@anthropic-ai/sdk";

type Field = Record<string, unknown>;
export type Schema = { type: "object"; properties: Record<string, Field>; required?: string[]; additionalProperties: false };
/** One tool as the mod's `tools` op describes it (mod/scripts/catalog.lua). */
export type ToolDef = { name: string; description: string; short_description?: string; input_schema: Schema; job?: boolean; cheat?: boolean };

/** The same value with object keys sorted, so the JSON sent to the model is identical byte for byte every time. */
function canonical<T>(value: T): T {
  if (Array.isArray(value)) return value.map(canonical) as T;
  if (value === null || typeof value !== "object") return value;
  return Object.fromEntries(
    Object.keys(value)
      .sort()
      .map((key) => [key, canonical((value as Record<string, unknown>)[key])]),
  ) as T;
}

const forModel = ({ name, description, input_schema }: ToolDef) => ({ name, description, input_schema });

/** The tools the mod offers, as it described them when the app connected. */
export class Catalog {
  /** Tools for every model (no cheats), in the mod's order. */
  readonly tools: ToolDef[];
  readonly cheats: ToolDef[];
  /** Tools that start a job in the game. Only one job runs at a time. */
  readonly jobNames: Set<string>;
  readonly cheatNames: Set<string>;
  /** Jobs a `steps` job can chain, from the steps schema. */
  readonly stepActions: string[];

  constructor(defs: ToolDef[]) {
    const all = defs.map(canonical);
    this.tools = all.filter((t) => !t.cheat);
    this.cheats = all.filter((t) => t.cheat);
    this.jobNames = new Set(all.filter((t) => t.job).map((t) => t.name));
    this.cheatNames = new Set(this.cheats.map((t) => t.name));
    const steps = all.find((t) => t.name === "steps")?.input_schema.properties.steps as { items?: { properties?: { action?: { enum?: string[] } } } } | undefined;
    this.stepActions = steps?.items?.properties?.action?.enum ?? [];
  }

  /** The non-cheat tools for Claude, with eager input streaming. */
  claudeTools(cheats = false): Anthropic.Messages.Tool[] {
    return (cheats ? [...this.tools, ...this.cheats] : this.tools).map((tool) => ({ ...forModel(tool), eager_input_streaming: true }));
  }

  /**
   * The tools for a local model, with the cheats when the owner allowed them. `compact` (provider local only): the mod's
   * `short_description` where it has one; the job rule is then in the local instructions (`localJobRule`).
   */
  localTools(cheats: boolean | undefined, compact = false) {
    return (cheats ? [...this.tools, ...this.cheats] : this.tools).map((tool) =>
      forModel(compact && tool.short_description ? { ...tool, description: tool.short_description } : tool),
    );
  }

  /** The tools that start a job, in the mod's order. */
  jobTools(): string[] {
    return this.tools.filter((t) => t.job).map((t) => t.name);
  }

  /** This catalog without the tools named (not offered to the model; the full one still validates a call). */
  hiding(names: ReadonlySet<string>): Catalog {
    if (names.size === 0) return this;
    const view = Object.create(this) as Catalog;
    (view as { tools: ToolDef[] }).tools = this.tools.filter((t) => !names.has(t.name));
    return view;
  }

  find(name: string): ToolDef | undefined {
    return this.tools.find((t) => t.name === name) ?? this.cheats.find((t) => t.name === name);
  }

  /** Check tool input against its schema (types, required, bounds). Returns an error or null. */
  validate(name: string, input: unknown): string | null {
    const tool = this.find(name);
    if (!tool) return `Unknown tool ${name}`;
    if (typeof input !== "object" || input === null || Array.isArray(input)) return "Input must be an object";
    const values = input as Record<string, unknown>;
    const schema = tool.input_schema;
    for (const key of schema.required ?? []) if (values[key] === undefined) return `Missing ${key}`;
    for (const [key, value] of Object.entries(values)) {
      const field = schema.properties[key];
      if (!field) return `Unknown argument ${key}`;
      const type = field.type;
      if (type === "array") {
        if (!Array.isArray(value)) return `${key} must be a list`;
        if (value.length < (field.minItems as number) || value.length > (field.maxItems as number))
          return `${key} must have ${field.minItems} to ${field.maxItems} entries`;
        // Each step is checked against the schema of the tool it names.
        for (const [i, step] of value.entries()) {
          if (typeof step !== "object" || step === null || Array.isArray(step)) return `step ${i + 1} must be an object`;
          const { action, ...rest } = step as Record<string, unknown>;
          if (!this.stepActions.includes(action as string)) return `step ${i + 1}: action must be one of ${this.stepActions.join(", ")}`;
          const invalid = this.validate(action as string, rest);
          if (invalid) return `step ${i + 1} (${action}): ${invalid}`;
        }
      } else if (type === "string") {
        const max = (field.maxLength as number | undefined) ?? 100;
        if (typeof value !== "string" || value.length < 1) return `${key} must be a text`;
        if (value.length > max) return `${key} must be at most ${max} characters`;
      } else if (type === "object") {
        if (typeof value !== "object" || value === null || Array.isArray(value)) return `${key} must be an object`;
      } else if (type === "boolean") {
        if (typeof value !== "boolean") return `${key} must be true or false`;
      } else {
        if (typeof value !== "number" || !Number.isFinite(value)) return `${key} must be a number`;
        if (type === "integer" && !Number.isInteger(value)) return `${key} must be a whole number`;
        if (field.minimum !== undefined && value < (field.minimum as number)) return `${key} is too small`;
        if (field.maximum !== undefined && value > (field.maximum as number)) return `${key} is too large`;
      }
    }
    // A queued task's arguments are checked now against the tool it will run, not when its turn comes.
    if (name === "queue" && typeof values.tool === "string") {
      if (!this.jobNames.has(values.tool) || values.tool === "follow_me") return `tool: ${values.tool} isn't a job tool that can be queued`;
      const invalid = this.validate(values.tool, values.args ?? {});
      if (invalid) return `args for ${values.tool}: ${invalid}`;
    }
    return null;
  }
}

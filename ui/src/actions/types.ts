import type { ToolManifestEntry, ViewId } from '../lib/types';

/**
 * Four verbs replace the MCP tool catalog, so one assistant turn stays compact.
 * Every action is validated before any handler runs.
 */
export type ActionVerb = 'ui' | 'blueprint' | 'workspace' | 'terminal';

/** One validated instruction from the assistant or a test. */
export interface ActionEnvelope {
  verb: ActionVerb;
  action: string;
  args: Record<string, unknown>;
  /** Optional one-line reason shown in the chat chip. */
  reason?: string;
}

export type ArgType = 'string' | 'boolean' | 'number' | 'object' | 'array';

/** Declarative argument rule; unknown extra keys are ignored for forward compatibility. */
export interface ArgRule {
  type: ArgType;
  /** Closed set for enum-like values. */
  values?: readonly string[];
  /** Longest accepted string, so a runaway command cannot reach a handler. */
  maxLength?: number;
  optional?: boolean;
}

/** One catalog entry: its argument rules, safety class and human wording. */
export interface ActionSpec {
  args: Record<string, ArgRule>;
  /** Requires confirmation regardless of arguments. */
  destructive?: boolean;
  /** Short result chip, e.g. "Created schema User". */
  summary: (args: Record<string, unknown>) => string;
  /** Consequence named in a confirmation card. */
  preview?: (args: Record<string, unknown>) => string;
}

const VIEWS: readonly ViewId[] = ['story', 'map', 'split', 'raw', 'node'];
const BLOCK_KINDS = ['function', 'schema', 'draft'] as const;
const DRAWERS = ['schema', 'draft', 'invoke', 'assistant'] as const;

function text(args: Record<string, unknown>, key: string, fallback = 'unknown'): string {
  const value = args[key];
  return typeof value === 'string' && value.trim() ? value.trim() : fallback;
}

/** Keeps a confirmation line or chip summary short; exact bytes stay in the preview. */
function clip(value: string, limit = 80): string {
  return value.length > limit ? `${value.slice(0, limit - 1)}\u2026` : value;
}

function rawText(args: Record<string, unknown>, key: string): string {
  return typeof args[key] === 'string' ? (args[key] as string) : '';
}

function nameOf(args: Record<string, unknown>, key: string): string {
  const value = args[key];
  if (value && typeof value === 'object' && !Array.isArray(value)) {
    const name = (value as Record<string, unknown>).name;
    if (typeof name === 'string' && name.trim()) return name.trim();
  }
  return key;
}

/**
 * The one source of truth for what an assistant may ask the workspace to do.
 * Adding an action here is a deliberate widening of authority.
 */
export const ACTION_CATALOG: Record<ActionVerb, Record<string, ActionSpec>> = {
  ui: {
    switchView: {
      args: { view: { type: 'string', values: VIEWS } },
      summary: (args) => `Switched to ${text(args, 'view')} view`,
    },
    selectBlock: {
      args: {
        kind: { type: 'string', values: BLOCK_KINDS },
        id: { type: 'string' },
        additive: { type: 'boolean', optional: true },
      },
      summary: (args) => `Selected ${text(args, 'kind')} ${text(args, 'id')}`,
    },
    openDrawer: {
      args: {
        drawer: { type: 'string', values: DRAWERS },
        id: { type: 'string', optional: true },
        mode: { type: 'string', values: ['create', 'edit'], optional: true },
      },
      summary: (args) => `Opened the ${text(args, 'drawer')} drawer`,
    },
    closeDrawer: {
      args: {},
      summary: () => 'Closed the drawer',
    },
    focusBlock: {
      args: {
        kind: { type: 'string', values: BLOCK_KINDS },
        id: { type: 'string' },
      },
      summary: (args) => `Focused ${text(args, 'kind')} ${text(args, 'id')}`,
    },
    toggleTerminal: {
      args: { open: { type: 'boolean', optional: true } },
      summary: (args) => {
        if (typeof args.open === 'boolean') return args.open ? 'Opened the terminal' : 'Closed the terminal';
        return 'Toggled the terminal';
      },
    },
    captureViewport: {
      args: {
        target: { type: 'string', values: ['canvas', 'drawer', 'auto'], optional: true },
      },
      summary: (args) => `Captured the ${text(args, 'target', 'auto')} viewport`,
    },
    newProject: {
      args: {
        name: { type: 'string', optional: true, maxLength: 120 },
        path: { type: 'string', optional: true, maxLength: 2_000 },
        language: { type: 'string', optional: true, maxLength: 80 },
        framework: { type: 'string', optional: true, maxLength: 80 },
        database: { type: 'string', optional: true, maxLength: 120 },
        notes: { type: 'string', optional: true, maxLength: 2_000 },
      },
      summary: (args) => `Opened New Project for ${text(args, 'name', 'a new scope')}`,
    },
  },
  blueprint: {
    upsertSchema: {
      args: { schema: { type: 'object' } },
      summary: (args) => `Saved schema ${nameOf(args, 'schema')}`,
    },
    deleteSchema: {
      args: { schemaId: { type: 'string' } },
      destructive: true,
      summary: (args) => `Deleted schema ${text(args, 'schemaId')}`,
      preview: (args) =>
        `Delete schema ${text(args, 'schemaId')}. The server refuses with 409 while other artifacts refer to it.`,
    },
    upsertDraft: {
      args: { draft: { type: 'object' } },
      summary: (args) => `Saved draft ${nameOf(args, 'draft')}`,
    },
    deleteDraft: {
      args: { draftId: { type: 'string' } },
      destructive: true,
      summary: (args) => `Deleted draft ${text(args, 'draftId')}`,
      preview: (args) => `Delete draft ${text(args, 'draftId')} and its edges. This cannot be undone.`,
    },
    wireEdge: {
      args: {
        fnId: { type: 'string' },
        targetKind: { type: 'string', values: ['schema', 'draft'], optional: true },
        targetId: { type: 'string', optional: true },
        targetSchemaId: { type: 'string', optional: true },
        targetDraftId: { type: 'string', optional: true },
        kind: { type: 'string' },
        label: { type: 'string', optional: true },
      },
      summary: (args) =>
        `Wired ${text(args, 'kind')} to ${text(
          args,
          'targetId',
          text(args, 'targetDraftId', text(args, 'targetSchemaId'))
        )}`,
    },
  },
  workspace: {
    checkBlueprint: {
      args: {},
      summary: () => 'Checked the blueprint',
    },
    applyFix: {
      args: { patch: { type: 'object' } },
      summary: () => 'Applied a blueprint fix',
    },
    generateCode: {
      args: {
        dryRun: { type: 'boolean', optional: true },
        overwrite: { type: 'boolean', optional: true },
      },
      summary: (args) =>
        args.dryRun === false ? 'Generated code' : 'Planned code generation (dry run)',
      preview: (args) =>
        args.overwrite === true
          ? 'Generate code and overwrite files marked overwrite. Unmarked files are never touched.'
          : 'Generate code and write new files to disk.',
    },
    scanProject: {
      args: { path: { type: 'string', optional: true, maxLength: 2_000 } },
      summary: (args) =>
        typeof args.path === 'string' && args.path.trim()
          ? `Scanned ${args.path.trim()}`
          : 'Rescanned the project',
    },
    invokeFn: {
      args: {
        fnId: { type: 'string' },
        args: { type: 'object', optional: true },
        className: { type: 'string', optional: true },
        receiverArgs: { type: 'object', optional: true },
      },
      summary: (args) => `Invoked ${text(args, 'fnId')}`,
    },
  },
  terminal: {
    open: {
      args: {},
      summary: () => 'Opened the terminal',
    },
    run: {
      args: {
        command: { type: 'string', maxLength: 2_000 },
        sessionId: { type: 'string', maxLength: 120, optional: true },
        timeoutMs: { type: 'number', optional: true },
      },
      destructive: true,
      summary: (args) => {
        const target = typeof args.sessionId === 'string' ? args.sessionId.trim() : '';
        const command = clip(text(args, 'command'));
        return target ? `Sent to ${target}: ${command}` : `Ran: ${command}`;
      },
      preview: (args) => {
        const target = typeof args.sessionId === 'string' ? args.sessionId.trim() : '';
        const bytes = `${rawText(args, 'command')}\r`;
        return target
          ? `Write ${JSON.stringify(bytes)} to terminal session ${target}?`
          : `Run this shell command in a new agent terminal? ${rawText(args, 'command')}`;
      },
    },
    send: {
      args: {
        sessionId: { type: 'string', maxLength: 120 },
        input: { type: 'string', maxLength: 2_000 },
      },
      destructive: true,
      summary: (args) => {
        const input = rawText(args, 'input');
        return `Sent ${clip(JSON.stringify(input), 60)} to ${text(args, 'sessionId')}`;
      },
      preview: (args) =>
        `Write exactly ${JSON.stringify(rawText(args, 'input'))} to terminal session ${text(
          args,
          'sessionId'
        )}. No newline is added.`,
    },
    read: {
      args: {
        sessionId: { type: 'string', maxLength: 120 },
        lines: { type: 'number', optional: true },
      },
      summary: (args) => `Read ${text(args, 'sessionId')}`,
    },
  },
};

export type ValidationResult =
  | { ok: true; envelope: ActionEnvelope }
  | { ok: false; error: string };

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === 'object' && value !== null && !Array.isArray(value);
}

function schemaType(rule: Record<string, unknown>): ArgType {
  const type = Array.isArray(rule.type) ? rule.type.find((value) => value !== 'null') : rule.type;
  if (type === 'boolean') return 'boolean';
  if (type === 'number' || type === 'integer') return 'number';
  if (type === 'array') return 'array';
  if (type === 'object') return 'object';
  return 'string';
}

function rulesFromSchema(parameters: Record<string, unknown>): Record<string, ArgRule> | null {
  const properties = isRecord(parameters.properties) ? parameters.properties : {};
  const required = Array.isArray(parameters.required)
    ? parameters.required.filter((value): value is string => typeof value === 'string')
    : [];
  const rules: Record<string, ArgRule> = {};
  for (const [name, raw] of Object.entries(properties)) {
    if (!isRecord(raw)) continue;
    const rule: ArgRule = {
      type: schemaType(raw),
      optional: !required.includes(name),
    };
    if (Array.isArray(raw.enum)) {
      const values = raw.enum.filter((value): value is string => typeof value === 'string');
      if (values.length) rule.values = values;
    }
    if (typeof raw.maxLength === 'number') rule.maxLength = raw.maxLength;
    rules[name] = rule;
  }
  return rules;
}

/**
 * Replace the hand-written argument rules with the server's manifest.
 *
 * Hand-written summaries and confirmation copy stay because they are human
 * wording; only argument names/types/enums come from the one Rust catalog.
 */
export function applyToolManifest(entries: ToolManifestEntry[]): void {
  for (const entry of entries) {
    const separator = entry.name.indexOf('.');
    if (separator <= 0) continue;
    const verb = entry.name.slice(0, separator) as ActionVerb;
    const action = entry.name.slice(separator + 1);
    const spec = ACTION_CATALOG[verb]?.[action];
    if (!spec || !isRecord(entry.schema)) continue;
    const rules = rulesFromSchema(entry.schema);
    if (rules) spec.args = rules;
  }
}

function checkArg(name: string, rule: ArgRule, value: unknown): string | null {
  switch (rule.type) {
    case 'string':
      if (typeof value !== 'string') return `${name} must be a string`;
      if (rule.maxLength !== undefined && value.length > rule.maxLength) {
        return `${name} is longer than ${rule.maxLength} characters`;
      }
      if (rule.values && !rule.values.includes(value)) {
        return `${name} must be one of ${rule.values.join(', ')}`;
      }
      if (!rule.optional && !value.trim()) return `${name} must not be empty`;
      return null;
    case 'array':
      if (!Array.isArray(value)) return `${name} must be an array`;
      return null;
    case 'boolean':
      return typeof value === 'boolean' ? null : `${name} must be a boolean`;
    case 'number':
      return typeof value === 'number' && Number.isFinite(value)
        ? null
        : `${name} must be a finite number`;
    case 'object':
      return isRecord(value) ? null : `${name} must be an object`;
    default:
      return `${name} has an unknown rule`;
  }
}

/** Parses and validates one untrusted envelope; the caller never passes raw LLM JSON through. */
export function validateEnvelope(input: unknown): ValidationResult {
  if (!isRecord(input)) return { ok: false, error: 'action must be an object' };
  const verb = input.verb;
  const action = input.action;
  if (typeof verb !== 'string' || !(verb in ACTION_CATALOG)) {
    return { ok: false, error: `unknown action verb: ${String(verb)}` };
  }
  if (typeof action !== 'string') return { ok: false, error: 'action name must be a string' };
  const spec = ACTION_CATALOG[verb as ActionVerb][action];
  if (!spec) return { ok: false, error: `unknown action: ${verb}.${action}` };

  const rawArgs = input.args === undefined ? {} : input.args;
  if (!isRecord(rawArgs)) return { ok: false, error: 'args must be an object' };

  for (const [name, rule] of Object.entries(spec.args)) {
    const value = rawArgs[name];
    if (value === undefined) {
      if (!rule.optional) return { ok: false, error: `${name} is required for ${verb}.${action}` };
      continue;
    }
    const problem = checkArg(name, rule, value);
    if (problem) return { ok: false, error: problem };
  }

  if (input.reason !== undefined && typeof input.reason !== 'string') {
    return { ok: false, error: 'reason must be a string when present' };
  }

  return {
    ok: true,
    envelope: {
      verb: verb as ActionVerb,
      action,
      args: rawArgs,
      ...(typeof input.reason === 'string' && input.reason.trim()
        ? { reason: input.reason.trim() }
        : {}),
    },
  };
}

/** True when the envelope must wait for explicit user consent. */
export function isDestructiveEnvelope(envelope: ActionEnvelope): boolean {
  const spec = ACTION_CATALOG[envelope.verb]?.[envelope.action];
  if (!spec) return false;
  if (envelope.verb === 'workspace' && envelope.action === 'generateCode') {
    return envelope.args.dryRun === false;
  }
  return spec.destructive === true;
}

/** Consequence sentence for a confirmation card. */
export function previewAction(envelope: ActionEnvelope): string {
  const spec = ACTION_CATALOG[envelope.verb]?.[envelope.action];
  if (!spec) return 'Unknown action';
  return spec.preview ? spec.preview(envelope.args) : spec.summary(envelope.args);
}

/** Short result line for a chat chip. */
export function summarizeAction(envelope: ActionEnvelope): string {
  const spec = ACTION_CATALOG[envelope.verb]?.[envelope.action];
  if (!spec) return `${envelope.verb}.${envelope.action}`;
  return spec.summary(envelope.args);
}

/**
 * Pure builders for the assistant session export.
 *
 * The export keeps the archive ids (`mN`), the user/assistant content and the
 * resolved tool calls, including their observations and child scopes. The panel
 * only chooses the format and downloads the string.
 */
import type {
  AgentEventView,
  AgentRuntime,
  AgentTraceEntry,
  AssistantContextSummary,
  AssistantMessageStatus,
  ScopeDescriptor,
} from '../types/index';
import type { Turn } from './AssistantProvider';

/** One resolved tool call in the exported session. */
export interface ExportedToolCall {
  /** Agent scope that owns the call. */
  scopeId: string;
  /** Provider call id used by ActionProposed/Observation. */
  callId: string;
  tool: string;
  argsPreview: string;
  /** Full model-supplied arguments when the persisted event carried them. */
  args?: unknown;
  risk: string;
  reason?: string;
  permission?: {
    resources?: string[];
    preview?: string;
    reply?: string;
    feedback?: string;
  };
  observation?: {
    ok: boolean;
    summary: string;
    simulated: boolean;
    durationMs?: number;
    output?: string;
    childScopeId?: string;
    /** Temp file containing the complete unedited tool output when spilled. */
    spillPath?: string;
    totalLines?: number;
  };
  failure?: string;
}

/** Complete model reasoning for one step, kept unedited for export. */
export interface ExportedThinking {
  step: number;
  summary?: string;
  durationMs?: number;
  text: string;
}

/** One archived message plus its durable events. */
export interface ExportedMessage {
  id: number;
  ref: string;
  role: 'user' | 'assistant';
  content: string;
  status?: AssistantMessageStatus;
  seq?: number;
  /** Non-human author stamp such as `watcher:<id>`, when the server set one. */
  origin?: string;
  context?: AssistantContextSummary;
  mentions?: unknown[];
  replyTo?: { seq: number; snippet?: string };
  actions?: unknown[];
  thinking: ExportedThinking[];
  toolCalls: ExportedToolCall[];
  events: AgentEventView[];
  childScopes: Record<string, AgentEventView[]>;
  /** Persisted runtime/MCP/poll diagnostics for this turn, when recorded. */
  trace?: AgentTraceEntry[];
}

/** Everything the Markdown and JSON exports share. */
export interface SessionExport {
  schema: 'fnscope.session.v1';
  sessionId: string | null;
  scope: {
    id: string;
    label: string;
    rootDir: string;
  };
  focus: { id: string; name: string; filePath: string } | null;
  exportedAt: string;
  mode: 'plan' | 'build';
  access: 'full' | 'limited';
  /** Effective assistant runtime/engine when the export was taken. */
  runtime?: {
    agent: AgentRuntime | null;
    engineName?: string;
    engineSessionId?: string | null;
    /** Tool interface in effect for the session (`mcp`, `cli` or `both`). */
    toolMode?: string;
  };
  messages: ExportedMessage[];
  toolCalls: ExportedToolCall[];
}

/** Inputs owned by the AssistantProvider. */
export interface SessionExportInput {
  sessionId: string | null;
  scope: ScopeDescriptor;
  turns: Turn[];
  mode: 'plan' | 'build';
  access: 'full' | 'limited';
  focus?: { id: string; name: string; filePath: string } | null;
  /** Persisted trace entries keyed by execution scope id (`s2`, ...). */
  traces?: Record<string, AgentTraceEntry[]>;
  /** Effective assistant runtime at export time. */
  runtime?: {
    agent: AgentRuntime | null;
    engineName?: string;
    engineSessionId?: string | null;
    /** Tool interface in effect for the session (`mcp`, `cli` or `both`). */
    toolMode?: string;
  };
  now?: Date;
}

function text(value: unknown): string {
  return typeof value === 'string' ? value : value == null ? '' : String(value);
}

function eventPayload(event: AgentEventView): Record<string, unknown> {
  return event.payload && typeof event.payload === 'object' ? event.payload : {};
}

function callKey(scopeId: string, callId: string): string {
  return `${scopeId}\u0000${callId}`;
}

function asRecord(value: unknown): Record<string, unknown> | null {
  return typeof value === 'object' && value !== null && !Array.isArray(value)
    ? (value as Record<string, unknown>)
    : null;
}

/**
 * Drops live-only streaming fragments from an export. Older archives may still
 * contain ThoughtDelta rows; new logs persist only the completed thought.
 */
export function exportableEvents(events: readonly AgentEventView[]): AgentEventView[] {
  return events.filter((event) => event.kind !== 'ThoughtDelta');
}

/**
 * Collects only the single completed thought per step. Word-by-word
 * ThoughtDelta fragments are live UI data and are never exported.
 */
export function collectThinking(events: readonly AgentEventView[]): ExportedThinking[] {
  const byStep = new Map<number, { summary?: string; fullText?: string; durationMs?: number }>();
  for (const event of events) {
    if (event.kind !== 'ThoughtCompleted') continue;
    const payload = eventPayload(event);
    const step = Number(payload.step ?? 0);
    const entry = byStep.get(step) ?? {};
    const summary = text(payload.summary).trim();
    if (summary) entry.summary = summary;
    const fullText = text(payload.fullText);
    if (fullText) entry.fullText = fullText;
    if (typeof payload.durationMs === 'number' && Number.isFinite(payload.durationMs)) {
      entry.durationMs = payload.durationMs;
    }
    byStep.set(step, entry);
  }
  return [...byStep.entries()]
    .sort((left, right) => left[0] - right[0])
    .map(([step, entry]) => {
      const body = entry.fullText || entry.summary || '';
      return {
        step,
        ...(entry.summary ? { summary: entry.summary } : {}),
        ...(entry.durationMs !== undefined ? { durationMs: entry.durationMs } : {}),
        text: body,
      };
    })
    .filter((entry) => entry.text);
}

/**
 * Collects ActionProposed rows and folds the matching permission, observation
 * and failure events into one record per call.
 */
export function collectToolCalls(
  scopeId: string,
  events: readonly AgentEventView[]
): ExportedToolCall[] {
  const calls = new Map<string, ExportedToolCall>();
  const order: string[] = [];
  for (const event of events) {
    const payload = eventPayload(event);
    const callId = text(payload.callId) || text(event.callId);
    if (!callId) continue;
    const key = callKey(scopeId, callId);
    if (event.kind === 'ActionProposed') {
      if (!calls.has(key)) {
        order.push(key);
        calls.set(key, {
          scopeId,
          callId,
          tool: text(payload.tool) || 'unknown',
          argsPreview: text(payload.argsPreview),
          ...(payload.args !== undefined ? { args: payload.args } : {}),
          risk: text(payload.risk) || 'unknown',
          ...(text(payload.reason) ? { reason: text(payload.reason) } : {}),
        });
      }
      continue;
    }
    const call = calls.get(key);
    if (!call) continue;
    if (event.kind === 'PermissionAsked') {
      call.permission = {
        ...(Array.isArray(payload.resources)
          ? { resources: payload.resources.map((value) => text(value)) }
          : {}),
        ...(text(payload.preview) ? { preview: text(payload.preview) } : {}),
      };
    } else if (event.kind === 'PermissionReplied') {
      call.permission = {
        ...(call.permission ?? {}),
        reply: text(payload.reply),
        ...(text(payload.feedback) ? { feedback: text(payload.feedback) } : {}),
      };
    } else if (event.kind === 'Observation') {
      const output = text(payload.output);
      let spillPath: string | undefined;
      let totalLines: number | undefined;
      if (output) {
        try {
          const parsed = asRecord(JSON.parse(output));
          if (parsed && typeof parsed.spillPath === 'string' && parsed.spillPath) {
            spillPath = parsed.spillPath;
          }
          if (parsed && typeof parsed.totalLines === 'number') {
            totalLines = parsed.totalLines;
          }
        } catch {
          // Output is free text rather than a JSON object; keep it verbatim.
        }
      }
      call.observation = {
        ok: payload.ok !== false,
        summary: text(payload.summary),
        simulated: payload.simulated === true,
        ...(typeof payload.durationMs === 'number'
          ? { durationMs: payload.durationMs }
          : {}),
        ...(output ? { output } : {}),
        ...(text(payload.childScopeId)
          ? { childScopeId: text(payload.childScopeId) }
          : {}),
        ...(spillPath ? { spillPath } : {}),
        ...(typeof totalLines === 'number' ? { totalLines } : {}),
      };
    } else if (event.kind === 'ActionFailed') {
      call.failure = text(payload.error) || 'action failed';
    }
  }
  return order.map((key) => calls.get(key) as ExportedToolCall);
}

/** Builds the structured export used by both formats. */
export function buildSessionExport(input: SessionExportInput): SessionExport {
  const now = input.now ?? new Date();
  const messages: ExportedMessage[] = [];
  const toolCalls: ExportedToolCall[] = [];
  for (const turn of input.turns) {
    const scopeId = typeof turn.seq === 'number' ? `s${turn.seq}` : 'local';
    const events = exportableEvents(Array.isArray(turn.events) ? turn.events : []);
    const childScopes = Object.fromEntries(
      Object.entries(turn.childScopes ?? {}).map(([childId, childEvents]) => [
        childId,
        exportableEvents(Array.isArray(childEvents) ? childEvents : []),
      ])
    );
    const calls = collectToolCalls(scopeId, events);
    for (const [childId, childEvents] of Object.entries(childScopes)) {
      calls.push(...collectToolCalls(childId, Array.isArray(childEvents) ? childEvents : []));
    }
    toolCalls.push(...calls);
    const trace = input.traces?.[scopeId];
    messages.push({
      id: turn.id,
      ref:
        typeof turn.seq === 'number'
          ? `m${turn.seq}`
          : `local-${turn.id}`,
      role: turn.role,
      content: turn.content,
      ...(turn.status ? { status: turn.status } : {}),
      ...(typeof turn.seq === 'number' ? { seq: turn.seq } : {}),
      ...(turn.origin ? { origin: turn.origin } : {}),
      ...(turn.context ? { context: turn.context } : {}),
      ...(turn.mentions ? { mentions: turn.mentions } : {}),
      ...(turn.replyTo ? { replyTo: turn.replyTo } : {}),
      ...(turn.actions ? { actions: turn.actions } : {}),
      thinking: collectThinking(events),
      toolCalls: calls,
      events,
      childScopes,
      ...(trace && trace.length ? { trace } : {}),
    });
  }
  return {
    schema: 'fnscope.session.v1',
    sessionId: input.sessionId,
    scope: {
      id: input.scope.id,
      label: input.scope.label || input.scope.id,
      rootDir: input.scope.rootDir,
    },
    focus: input.focus ?? null,
    exportedAt: now.toISOString(),
    mode: input.mode,
    access: input.access,
    ...(input.runtime ? { runtime: input.runtime } : {}),
    messages,
    toolCalls,
  };
}

/** Stable, filesystem-safe export name. */
export function exportSessionFilename(
  exportValue: Pick<SessionExport, 'scope' | 'exportedAt'>,
  format: 'md' | 'json'
): string {
  const slug = (value: string) =>
    value
      .toLowerCase()
      .replace(/[^a-z0-9]+/g, '-')
      .replace(/^-+|-+$/g, '')
      .slice(0, 48) || 'session';
  const stamp = exportValue.exportedAt.replace(/[:.]/g, '-').replace('T', '_').slice(0, 19);
  return `fnscope-${slug(exportValue.scope.label)}-${stamp}.${format}`;
}

function markdownContent(value: string): string {
  return value.trim() || '_empty_';
}

function appendTraceMarkdown(
  lines: string[],
  heading: string,
  trace: readonly AgentTraceEntry[]
): void {
  if (!trace.length) return;
  lines.push('', heading, '');
  for (const entry of trace) {
    lines.push(`- #${entry.seq} ${entry.at} \`${entry.stage}\` — ${entry.message}`);
    if (entry.data !== undefined) {
      lines.push('  ```json');
      for (const line of JSON.stringify(entry.data, null, 2).split('\n')) {
        lines.push(`  ${line}`);
      }
      lines.push('  ```');
    }
  }
}

function appendEventsMarkdown(lines: string[], heading: string, events: readonly AgentEventView[]): void {
  const exportable = exportableEvents(events);
  if (!exportable.length) return;
  lines.push('', heading, '');
  for (const event of exportable) {
    lines.push(
      `- #${event.seq} ${event.kind}${event.callId ? ` (${event.callId})` : ''}`
    );
    lines.push('  ```json');
    for (const line of JSON.stringify(event.payload, null, 2).split('\n')) {
      lines.push(`  ${line}`);
    }
    lines.push('  ```');
  }
}

/** Pretty-prints JSON payloads so output blocks are readable multi-line fences. */
function formatToolOutput(raw: string): { text: string; language: string } {
  const trimmed = raw.trim();
  if (trimmed.startsWith('{') || trimmed.startsWith('[')) {
    try {
      return { text: JSON.stringify(JSON.parse(trimmed), null, 2), language: 'json' };
    } catch {
      // Not valid JSON; keep the raw text.
    }
  }
  return { text: raw, language: 'text' };
}

/** Appends one indented fenced block used by args and tool output. */
function appendFencedBlock(
  lines: string[],
  label: string,
  body: string,
  language: string,
  indent: string
): void {
  lines.push(`${indent}- ${label}:`, `${indent}  \`\`\`${language}`);
  for (const line of body.split('\n')) lines.push(`${indent}  ${line}`);
  lines.push(`${indent}  \`\`\``);
}

function toolCallLine(call: ExportedToolCall): string {
  const result = call.observation
    ? `${call.observation.ok ? 'ok' : 'failed'} · ${call.observation.summary}`
    : call.failure
      ? `failed · ${call.failure}`
      : 'no observation';
  const simulated = call.observation?.simulated ? ' · simulated' : '';
  const duration =
    call.observation?.durationMs !== undefined
      ? ` · ${call.observation.durationMs}ms`
      : '';
  return `- \`${call.tool}\` (\`${call.callId}\`, ${call.scopeId}) — ${result}${simulated}${duration}`;
}

/** Human-readable Markdown export with ids, content and tool calls. */
export function renderSessionMarkdown(exportValue: SessionExport): string {
  const lines: string[] = [
    '# fnscope assistant session',
    '',
    `- Session: ${exportValue.sessionId ?? 'not archived'}`,
    `- Scope: ${exportValue.scope.label} (${exportValue.scope.id})`,
    `- Root: ${exportValue.scope.rootDir}`,
    `- Exported: ${exportValue.exportedAt}`,
    `- Mode: ${exportValue.mode}`,
    `- Access: ${exportValue.access}`,
  ];
  if (exportValue.focus) {
    lines.push(
      `- Focus: ${exportValue.focus.name} (${exportValue.focus.filePath})`
    );
  }
  if (exportValue.runtime) {
    const engine = exportValue.runtime.engineName ?? exportValue.runtime.agent ?? 'unknown';
    lines.push(`- Runtime: ${engine}`);
    if (exportValue.runtime.engineSessionId) {
      lines.push(`- Engine session: ${exportValue.runtime.engineSessionId}`);
    }
    if (exportValue.runtime.toolMode) {
      lines.push(`- Tool mode: ${exportValue.runtime.toolMode}`);
    }
  }
  lines.push('', `Messages: ${exportValue.messages.length}`, `Tool calls: ${exportValue.toolCalls.length}`);
  for (const message of exportValue.messages) {
    lines.push(
      '',
      `## ${message.ref} · ${message.role}${message.status ? ` · ${message.status}` : ''}${message.origin ? ` · ${message.origin}` : ''}`,
      ''
    );
    lines.push(markdownContent(message.content));
    if (message.context) {
      lines.push(
        '',
        `Context: ${message.context.name || message.context.fnId} · callers ${message.context.callers} · callees ${message.context.callees} · steps ${message.context.steps}`
      );
    }
    if (message.replyTo) {
      lines.push('', `Replying to #m${message.replyTo.seq}${message.replyTo.snippet ? ` · ${message.replyTo.snippet}` : ''}`);
    }
    if (message.thinking.length) {
      lines.push('', '### Thinking', '');
      for (const thought of message.thinking) {
        const duration =
          thought.durationMs !== undefined ? ` (${thought.durationMs}ms)` : '';
        lines.push(`#### Step ${thought.step}${duration}`, '', '```text', thought.text, '```', '');
      }
    }
    if (message.toolCalls.length) {
      lines.push('', '### Tool calls', '');
      for (const call of message.toolCalls) {
        lines.push(toolCallLine(call));
        if (call.args !== undefined) {
          appendFencedBlock(
            lines,
            'args JSON',
            JSON.stringify(call.args, null, 2),
            'json',
            '  '
          );
        } else if (call.argsPreview) {
          lines.push(`  - args: \`${call.argsPreview}\``);
        }
        if (call.reason) lines.push(`  - reason: ${call.reason}`);
        if (call.permission?.reply) lines.push(`  - permission: ${call.permission.reply}`);
        if (call.observation?.spillPath) {
          lines.push(`  - spillPath: \`${call.observation.spillPath}\``);
        }
        if (call.observation?.output) {
          const formatted = formatToolOutput(call.observation.output);
          appendFencedBlock(lines, 'output', formatted.text, formatted.language, '  ');
        }
      }
    }
    if (message.actions?.length) {
      lines.push('', `Actions: ${message.actions.length} (see JSON export for envelopes)`);
    }
    appendTraceMarkdown(lines, '### Trace', message.trace ?? []);
    appendEventsMarkdown(lines, '### Persisted events', message.events);
    for (const [childId, childEvents] of Object.entries(message.childScopes)) {
      appendEventsMarkdown(
        lines,
        `### Child scope ${childId} events`,
        Array.isArray(childEvents) ? childEvents : []
      );
    }
  }
  lines.push('');
  return lines.join('\n');
}

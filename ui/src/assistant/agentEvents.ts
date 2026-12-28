/**
 * Pure projection from the append-only agent event stream to Execution Scope
 * rows. Kept DOM-free so the trace, the task bar and the header summary are all
 * testable without React.
 */
import type { AgentEventView, AgentFocus, AgentFocusKind } from '../types/index';

/** Visual state of one timeline row. */
export type ScopeEventStepState = 'queued' | 'working' | 'done' | 'failed' | 'approval' | 'info';

/** One task in the agent's task manager. */
export interface ScopeTask {
  id: string;
  title: string;
  status: 'pending' | 'in_progress' | 'completed';
}

/** One file change rendered as a diff pill. */
export interface ScopeFileChange {
  path: string;
  added: number;
  removed: number;
  diff: string;
  /** True only when the server reported the file as newly created. */
  created?: boolean;
}

/** One shell call rendered as an OpenDevin-style terminal block. */
export interface ScopeShellRun {
  /** Server terminal session id, shown in the header. */
  id: string;
  command: string;
  output: string;
  /** Process exit code; null when the payload did not carry one. */
  exitCode: number | null;
}

/** One rendered row inside an Execution Scope. */
export interface ScopeEventStep {
  id: string;
  kind: string;
  label: string;
  detail?: string;
  state: ScopeEventStepState;
  /** Provider call id for a pending permission row. */
  callId?: string;
  /** True when an invocation was simulated, not executed. */
  simulated?: boolean;
  /** Child scope opened by this observation, when it delegated. */
  childScopeId?: string;
  /** Full structured tool result, rendered in an expandable drawer. */
  output?: string;
  /** Frozen elapsed milliseconds once the row finished. */
  durationMs?: number;
  /** Arrival time in milliseconds, used for a live timer while running. */
  startedAt?: number;
  /** File change carried by a write/patch/generate observation. */
  file?: ScopeFileChange;
  /** Every file change in one observation (a patch can touch several files). */
  files?: ScopeFileChange[];
  /** Shell call carried by a `terminal.run` observation. */
  shell?: ScopeShellRun;
  /** Files or commands named by an approval request. */
  resources?: string[];
  /** Tool name behind this row, when known. */
  tool?: string;
  /** Short 800-char header shown for a completed thought row. */
  summary?: string;
}

function text(value: unknown): string {
  return typeof value === 'string' ? value : '';
}

function record(value: unknown): Record<string, unknown> {
  return typeof value === 'object' && value !== null && !Array.isArray(value)
    ? (value as Record<string, unknown>)
    : {};
}

function startedAt(event: AgentEventView): number | undefined {
  const parsed = Date.parse(event.createdAt);
  return Number.isFinite(parsed) ? parsed : undefined;
}

/** Parses one file change from a JSON record; shared by list and single shapes. */
function parseFileChange(value: Record<string, unknown>): ScopeFileChange | undefined {
  const path = text(value.path);
  const diff = text(value.diff);
  const added = Number(value.linesAdded ?? 0);
  const removed = Number(value.linesRemoved ?? 0);
  const created = value.created === true || value.isNew === true;
  // Unchanged/blocked entries have no diff and no counters; never show them.
  if (!path || (!diff && added === 0 && removed === 0 && !created)) {
    return undefined;
  }
  return {
    path,
    added: Number.isFinite(added) ? added : 0,
    removed: Number.isFinite(removed) ? removed : 0,
    diff,
    ...(created ? { created: true } : {}),
  };
}

/** Parses every file diff out of an observation output object. */
function fileChanges(output: string): ScopeFileChange[] | undefined {
  if (!output) return undefined;
  try {
    const value = JSON.parse(output) as Record<string, unknown>;
    if (Array.isArray(value.changes)) {
      const changes = value.changes
        .map((entry) => parseFileChange(record(entry)))
        .filter((entry): entry is ScopeFileChange => Boolean(entry));
      if (changes.length) return changes;
    }
    const single = parseFileChange(value);
    return single ? [single] : undefined;
  } catch {
    // Not a JSON object; no diff pill.
  }
  return undefined;
}

/** Parses a shell run payload out of an observation output object. */
function shellRun(output: string): ScopeShellRun | undefined {
  if (!output) return undefined;
  try {
    const value = JSON.parse(output) as Record<string, unknown>;
    const id = text(value.shellId);
    const command = text(value.command);
    // A shell payload always names its session or the command it ran; anything
    // else stays a generic output drawer instead of an empty terminal block.
    if (!id && !command) return undefined;
    const rawExit = value.exitCode;
    const exitCode =
      typeof rawExit === 'number' && Number.isFinite(rawExit) ? Math.trunc(rawExit) : null;
    return { id, command, output: text(value.output), exitCode };
  } catch {
    // Not a JSON object; no shell block.
  }
  return undefined;
}

/** Converts one event to a row, or null when it belongs elsewhere. */
export function scopeEventStep(event: AgentEventView): ScopeEventStep | null {
  const payload = record(event.payload);
  const id = `event-${event.seq}`;
  switch (event.kind) {
    case 'StepStarted':
      // Internal turn boundary; never a spinner row.
      return null;
    case 'ThoughtStarted': {
      const step = Number(payload.step ?? 0);
      return {
        id: `thought-${step}`,
        kind: event.kind,
        label: 'Thought',
        state: 'working',
        ...(startedAt(event) ? { startedAt: startedAt(event) } : {}),
      };
    }
    case 'ThoughtDelta': {
      const step = Number(payload.step ?? 0);
      const chunk = text(payload.text);
      return {
        id: `thought-${step}`,
        kind: 'ThoughtStarted',
        label: 'Thought',
        state: 'working',
        ...(chunk ? { detail: chunk } : {}),
        ...(startedAt(event) ? { startedAt: startedAt(event) } : {}),
      };
    }
    case 'ThoughtCompleted': {
      const step = Number(payload.step ?? 0);
      const summary = text(payload.summary).trim();
      const fullText = text(payload.fullText);
      return {
        id: `thought-${step}`,
        kind: event.kind,
        label: 'Thought',
        state: 'done',
        ...(summary ? { summary } : {}),
        ...(fullText || summary ? { detail: fullText || summary } : {}),
        durationMs: Number(payload.durationMs ?? 0),
      };
    }
    case 'TasksUpdated':
    case 'WorkspaceInvalidated':
      return null;
    case 'PlanUpdated':
      return null;
    case 'ThoughtSummary': {
      const summary = text(payload.summary).trim();
      return summary ? { id, kind: event.kind, label: 'Thought', detail: summary, state: 'info' } : null;
    }
    case 'ActionProposed': {
      const tool = text(payload.tool) || 'action';
      return {
        id,
        kind: event.kind,
        label: tool,
        state: 'queued',
        tool,
        ...(startedAt(event) ? { startedAt: startedAt(event) } : {}),
      };
    }
    case 'ActionStarted': {
      const label = text(payload.label) || 'Running';
      return { id, kind: event.kind, label, state: 'working' };
    }
    case 'PermissionAsked': {
      const action = text(payload.action) || 'Action';
      const preview = text(payload.preview);
      const resources = Array.isArray(payload.resources)
        ? payload.resources.map((entry) => text(entry)).filter(Boolean)
        : [];
      return {
        id,
        kind: event.kind,
        label: `${action} needs approval`,
        ...(preview ? { detail: preview } : {}),
        ...(resources.length ? { resources } : {}),
        state: 'approval',
        ...(event.callId ? { callId: event.callId } : {}),
      };
    }
    case 'PermissionReplied': {
      const reply = text(payload.reply) || 'replied';
      const feedback = text(payload.feedback);
      return {
        id,
        kind: event.kind,
        label: `Approval  ${reply}`,
        ...(feedback ? { detail: feedback } : {}),
        state: reply === 'reject' ? 'failed' : 'info',
      };
    }
    case 'Observation': {
      const summary = text(payload.summary) || 'Observed';
      const ok = payload.ok !== false;
      const simulated = payload.simulated === true;
      const childScopeId = text(payload.childScopeId);
      const output = text(payload.output);
      const shell = shellRun(output);
      const files = shell ? undefined : fileChanges(output);
      const file = files?.[0];
      return {
        id,
        kind: event.kind,
        label: summary,
        detail: simulated ? `${summary} (simulated)` : summary,
        state: ok ? 'done' : 'failed',
        durationMs: Number(payload.durationMs ?? 0),
        ...(simulated ? { simulated: true } : {}),
        ...(childScopeId ? { childScopeId } : {}),
        // A shell payload renders as a terminal block, never as raw JSON.
        ...(shell ? { shell } : output ? { output } : {}),
        ...(file ? { file } : {}),
        ...(files ? { files } : {}),
      };
    }
    case 'Diagnostics': {
      const command = text(payload.command) || 'diagnostics';
      const errors = Array.isArray(payload.errors)
        ? payload.errors.map((entry) => text(entry)).filter(Boolean)
        : [];
      const checked = Array.isArray(payload.checked)
        ? payload.checked.map((entry) => text(entry)).filter(Boolean)
        : [];
      const ok = payload.ok !== false;
      const detailParts = errors.length ? errors : [command];
      if (checked.length) detailParts.push(`Checked: ${checked.join(', ')}`);
      return {
        id,
        kind: event.kind,
        label: `Diagnostics  ${command}`,
        detail: detailParts.join('\n'),
        state: ok ? 'done' : 'failed',
        durationMs: 0,
      };
    }
    case 'ActionFailed': {
      const error = text(payload.error) || 'Action failed';
      return { id, kind: event.kind, label: 'Action failed', detail: error, state: 'failed' };
    }
    default:
      // ScopeOpened, ScopeSealed, FinalReply and unknown events are not rows.
      return null;
  }
}

/**
 * Maps a whole event list, merging one tool call into one row and one thought
 * into one row. A sealed scope never leaves a spinner behind.
 */
export function scopeEventSteps(
  events: readonly AgentEventView[] | undefined,
  sealed = false
): ScopeEventStep[] {
  if (!Array.isArray(events) || !events.length) return [];
  const steps: ScopeEventStep[] = [];
  const byCall = new Map<string, number>();
  const byId = new Map<string, number>();
  const permissionByTool = new Map<string, number>();
  for (const event of events) {
    const step = scopeEventStep(event);
    if (!step) continue;
    const callId = event.callId ?? undefined;
    const payload = record(event.payload);
    const permissionTool = event.kind === 'PermissionAsked' ? text(payload.action) : '';
    const callIndex = callId ? byCall.get(callId) : undefined;
    const idIndex = byId.get(step.id);
    let index = callIndex ?? idIndex;
    // OpenCode permission requests use their own `per_…` id, while the tool part
    // that follows uses `call_…`. Reuse the approval row when the canonical tool
    // matches so one real call never renders as two rows.
    if (
      index === undefined &&
      event.kind === 'ActionProposed' &&
      step.tool &&
      permissionByTool.has(step.tool)
    ) {
      const candidate = permissionByTool.get(step.tool);
      const previousKind = candidate !== undefined ? steps[candidate]?.kind : undefined;
      if (
        candidate !== undefined &&
        (previousKind === 'PermissionAsked' || previousKind === 'PermissionReplied')
      ) {
        index = candidate;
        permissionByTool.delete(step.tool);
      }
    }
    if (index !== undefined) {
      const previous = steps[index];
      if (event.kind === 'ActionProposed') {
        steps[index] = {
          ...previous,
          kind: step.kind,
          label: step.label,
          tool: step.tool ?? previous.tool,
          state: 'queued',
          callId: undefined,
          resources: undefined,
          detail: undefined,
          ...(previous.startedAt ? {} : step.startedAt ? { startedAt: step.startedAt } : {}),
        };
        if (callId) byCall.set(callId, index);
        continue;
      }
      if (event.kind === 'ActionStarted') {
        steps[index] = {
          ...previous,
          label: step.label,
          state: 'working',
          ...(previous.startedAt ? {} : step.startedAt ? { startedAt: step.startedAt } : {}),
        };
        continue;
      }
      if (event.kind === 'Observation' || event.kind === 'ActionFailed') {
        steps[index] = {
          ...previous,
          // A shell row is named by its command from the observation, not by the
          // proposed tool name above it.
          label: step.shell || step.state === 'failed' ? step.label : previous.label,
          state: step.state,
          ...(step.detail ? { detail: step.detail } : {}),
          ...(step.output && !step.shell ? { output: step.output } : {}),
          ...(step.file ? { file: step.file } : {}),
          ...(step.files ? { files: step.files } : {}),
          ...(step.shell ? { shell: step.shell } : {}),
          ...(step.simulated ? { simulated: true } : {}),
          ...(step.childScopeId ? { childScopeId: step.childScopeId } : {}),
          durationMs: step.durationMs ?? previous.durationMs,
        };
        continue;
      }
      if (event.kind === 'PermissionAsked') {
        steps[index] = {
          ...previous,
          kind: 'PermissionAsked',
          label: previous.label,
          state: 'approval',
          ...(step.detail ? { detail: step.detail } : {}),
          ...(step.resources ? { resources: step.resources } : {}),
          ...(step.callId ? { callId: step.callId } : {}),
        };
        continue;
      }
      if (event.kind === 'PermissionReplied') {
        steps[index] = {
          ...previous,
          kind: 'PermissionReplied',
          label: previous.label,
          state: step.state,
          callId: undefined,
          ...(step.detail ? { detail: step.detail } : {}),
        };
        continue;
      }
      if (event.kind === 'ThoughtStarted') {
        // A delta or an earlier start already opened this row; duplicate start
        // frames must not append a second, empty thought row.
        continue;
      }
      if (event.kind === 'ThoughtCompleted') {
        const completed = record(event.payload);
        const fullText = text(completed.fullText);
        const summary = text(completed.summary).trim();
        // Never replace accumulated streaming text with the short summary; keep
        // fullText (or the streamed fragments) as the expandable body.
        const detail = fullText || previous.detail || summary;
        steps[index] = {
          ...previous,
          kind: 'ThoughtCompleted',
          state: 'done',
          ...(summary || previous.summary ? { summary: summary || previous.summary } : {}),
          ...(detail ? { detail } : {}),
          durationMs: step.durationMs,
        };
        continue;
      }
      if (event.kind === 'ThoughtDelta') {
        // Streaming fragments append verbatim to the same thought row.
        const merged = `${previous.detail ?? ''}${step.detail ?? ''}`;
        steps[index] = {
          ...previous,
          kind: 'ThoughtStarted',
          state: 'working',
          ...(merged ? { detail: merged } : {}),
        };
        continue;
      }
    }
    steps.push(step);
    byId.set(step.id, steps.length - 1);
    if (callId) byCall.set(callId, steps.length - 1);
    if (permissionTool) permissionByTool.set(permissionTool, steps.length - 1);
  }
  // At most one row may be active at a time, and it must be the newest row. A
  // later phase (tool run, interim prose, final reply, retry, cancel or error)
  // implicitly closes every earlier open thought even when its explicit
  // completion frame never arrived. The built-in loop runs calls serially, so
  // the last row is the only legitimate live phase.
  const last = steps.length - 1;
  const settled = steps.map((step, index) =>
    index !== last && step.state === 'working'
      ? { ...step, state: 'done' as const, callId: undefined }
      : step
  );
  // A thought row that never received its completion carries no summary and no
  // body: it is pure visual noise (resumed turns restart step numbering), so it
  // is dropped once it is settled. The newest working row is always kept.
  const visible = settled.filter((step) => !isEmptyThought(step));
  if (!sealed) return visible;
  return visible.map((step) =>
    step.state === 'working'
      ? { ...step, state: 'done', callId: undefined }
      : step.callId
        ? { ...step, callId: undefined, state: step.state === 'approval' ? 'done' : step.state }
        : step
  );
}

/** True for a settled thought row with nothing to show. */
function isEmptyThought(step: ScopeEventStep): boolean {
  return (
    (step.kind === 'ThoughtStarted' || step.kind === 'ThoughtCompleted') &&
    step.state === 'done' &&
    !step.summary &&
    !step.detail
  );
}

/**
 * Overlays durable rows onto the live buffer without letting transient frames
 * jump the queue. `ThoughtDelta` frames carry `seq: 0`, so sorting them by seq
 * would hoist the active streamed thought above the first step; they stay at
 * the live edge until their own durable `ThoughtCompleted` arrives.
 */
export function mergeEventLists(
  current: readonly AgentEventView[],
  persisted: readonly AgentEventView[]
): AgentEventView[] {
  const bySeq = new Map<number, AgentEventView>();
  const transient: AgentEventView[] = [];
  for (const event of current) {
    if (event.seq > 0) bySeq.set(event.seq, event);
    else if (event.kind === 'ThoughtDelta') transient.push(event);
  }
  for (const event of persisted) bySeq.set(event.seq, event);
  const durable = [...bySeq.values()].sort((left, right) => left.seq - right.seq);
  const completed = new Set<number>();
  for (const event of durable) {
    if (event.kind === 'ThoughtCompleted') {
      completed.add(Number(record(event.payload).step ?? 0));
    }
  }
  const live = transient.filter(
    (event) => !completed.has(Number(record(event.payload).step ?? 0))
  );
  return [...durable, ...live];
}

/** One work group inside a turn, split by the model's interim messages. */
export interface ScopeGroup {
  /** Stable id within the turn. */
  id: string;
  /** Tools used by this group, for its own `Used N ...` line. */
  used: { used: number; categories: string };
  /** Rows in this group. */
  steps: ScopeEventStep[];
  /** Assistant prose that introduced this group, rendered outside the rows. */
  messages: string[];
}

/**
 * Splits a turn's events into work groups at each `InterimMessage`.
 *
 * OpenCode shows several `Used ...` blocks per turn with the model's prose
 * between them; splitting keeps our trace equally incremental instead of one
 * monolithic scope.
 */
export function scopeGroups(
  events: readonly AgentEventView[] | undefined,
  sealed = false
): ScopeGroup[] {
  if (!Array.isArray(events) || !events.length) return [];
  const groups: ScopeGroup[] = [];
  let buffer: AgentEventView[] = [];
  let messages: string[] = [];
  const flush = () => {
    if (!buffer.length && !messages.length) return;
    const steps = scopeEventSteps(buffer, sealed);
    const used = scopeToolSummary(buffer);
    if (steps.length || messages.length) {
      groups.push({
        id: `group-${groups.length}`,
        used,
        steps,
        messages,
      });
    }
    buffer = [];
    messages = [];
  };
  for (const event of events) {
    if (event.kind === 'InterimMessage') {
      const content = text(record(event.payload).content).trim();
      flush();
      if (content) messages.push(content);
      continue;
    }
    buffer.push(event);
  }
  flush();
  return groups;
}

/** Latest task list rendered above the timeline. */
export function scopeTasks(
  events: readonly AgentEventView[] | undefined,
  sealed = false
): ScopeTask[] {
  if (!Array.isArray(events) || !events.length) return [];
  for (let index = events.length - 1; index >= 0; index -= 1) {
    const event = events[index];
    if (event.kind !== 'TasksUpdated') continue;
    const tasks = event.payload.tasks;
    if (!Array.isArray(tasks)) return [];
    // The agent clears the list when the turn ends; keep the last real list so
    // the pinned tasks sticker does not vanish one second after the final step.
    if (!tasks.length) continue;
    return tasks
      .map((task) => {
        const value = record(task);
        const status = text(value.status);
        const normalized =
          status === 'completed' || status === 'in_progress' || status === 'pending'
            ? status
            : 'pending';
        return {
          id: text(value.id),
          title: text(value.title),
          // A sealed scope cannot still be working: an unfinished task renders
          // as pending, never as a spinner.
          status: sealed && normalized === 'in_progress' ? 'pending' : normalized,
        } as ScopeTask;
      })
      .filter((task) => task.id && task.title);
  }
  return [];
}

/** Maps a tool name to the word shown in the header summary. */
export function toolCategory(tool: string): string {
  if (tool === 'tools.discover') return 'Discover';
  if (tool === 'todo_write') return 'Tasks';
  // The server-side blueprint audit reads the same snapshot as `blueprint.*`,
  // so it belongs in the same header category.
  if (tool.startsWith('blueprint.') || tool === 'workspace.checkBlueprint') return 'Blueprint';
  if (tool === 'workspace.searchFunctions' || tool === 'workspace.getFunction') return 'Search';
  if (tool === 'workspace.read_file' || tool === 'workspace.list_dir') return 'Read';
  if (tool === 'workspace.write_file' || tool === 'workspace.patch_file') return 'Write';
  if (tool === 'workspace.generateCode') return 'Generate';
  if (tool === 'workspace.invokeFn') return 'Invoke';
  if (tool === 'workspace.setFocus' || tool === 'workspace.clearFocus') return 'Focus';
  if (tool.startsWith('terminal.')) return 'Shell';
  if (tool === 'task') return 'Task';
  if (tool.startsWith('ui.') || tool.startsWith('app.')) return 'UI';
  return 'Tool';
}

/** One unresolved approval request from a turn's durable events. */
export interface PendingPermission {
  /** Provider request id used by the reply route. */
  callId: string;
  /** Canonical fnscope action, e.g. `workspace.generateCode`. */
  action: string;
  /** Human-readable preview shown on the approval card. */
  preview: string;
  /** Files/commands named by the request, when any. */
  resources?: string[];
}

/** Returns approvals still waiting for a reply, in event order. */
export function pendingPermissions(
  events: readonly AgentEventView[] | undefined
): PendingPermission[] {
  if (!Array.isArray(events) || !events.length) return [];
  const asked = new Map<string, PendingPermission>();
  const replied = new Set<string>();
  for (const event of events) {
    if (event.kind === 'PermissionAsked' && event.callId) {
      const payload = record(event.payload);
      const resources = Array.isArray(payload.resources)
        ? payload.resources.map((entry) => text(entry)).filter(Boolean)
        : [];
      asked.set(event.callId, {
        callId: event.callId,
        action: text(payload.action) || 'Action',
        preview: text(payload.preview),
        ...(resources.length ? { resources } : {}),
      });
    }
    if (event.kind === 'PermissionReplied' && event.callId) {
      replied.add(event.callId);
    }
  }
  return [...asked.values()].filter((entry) => !replied.has(entry.callId));
}

/** The last resolved focus across one event list; `none` clears it. */
export function scopeFocus(
  events: readonly AgentEventView[] | undefined
): AgentFocus | null {
  if (!Array.isArray(events) || !events.length) return null;
  let focus: AgentFocus | null = null;
  for (const event of events) {
    if (event.kind !== 'FocusChanged') continue;
    const payload = record(event.payload);
    const kind = text(payload.targetKind);
    const id = text(payload.id);
    if (kind === 'none' || !id) {
      focus = null;
      continue;
    }
    if (!['function', 'class', 'file', 'module', 'project', 'draft', 'schema'].includes(kind)) continue;
    focus = {
      kind: kind as AgentFocusKind,
      id,
      name: text(payload.name) || id,
      ...(text(payload.file) ? { file: text(payload.file) } : {}),
    };
  }
  return focus;
}

/** Header text: `Used 4 Discover, Blueprint, Search`. */
export function scopeToolSummary(events: readonly AgentEventView[] | undefined): {
  used: number;
  categories: string;
} {  if (!Array.isArray(events) || !events.length) return { used: 0, categories: '' };
  const seenTools = new Set<string>();
  const categories: string[] = [];
  for (const event of events) {
    if (event.kind !== 'ActionProposed') continue;
    const tool = text(event.payload.tool);
    if (!tool || seenTools.has(tool)) continue;
    seenTools.add(tool);
    const category = toolCategory(tool);
    if (!categories.includes(category)) categories.push(category);
  }
  return { used: seenTools.size, categories: categories.join(', ') };
}

/** True when a failed call was never corrected by a later success of the same tool. */
export function hasUnresolvedFailures(events: readonly AgentEventView[] | undefined): boolean {
  if (!Array.isArray(events) || !events.length) return false;
  const tools = new Map<string, string>();
  for (const event of events) {
    if (event.kind === 'ActionProposed' && event.callId) {
      tools.set(event.callId, text(event.payload.tool));
    }
  }
  const failed = new Set<string>();
  const succeeded = new Set<string>();
  for (const event of events) {
    const tool = event.callId ? tools.get(event.callId) : undefined;
    if (!tool) continue;
    if (event.kind === 'ActionFailed') failed.add(tool);
    if (event.kind === 'Observation' && event.payload.ok !== false) succeeded.add(tool);
  }
  for (const tool of failed) {
    if (!succeeded.has(tool)) return true;
  }
  return false;
}

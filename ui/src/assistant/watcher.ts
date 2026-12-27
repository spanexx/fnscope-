/**
 * Pure watcher rules for AI Settings and the assistant supervisor strip. The
 * panel owns fetching; this module only decides labels, tones, the finding
 * roll-up and the prompt staged into the composer, so every rule is testable
 * without a DOM.
 */
import type {
  AssistantMessageStatus,
  ScopeFinding,
  WatcherCountdown,
  WatcherFinding,
  WatcherMode,
  WatcherRunResponse,
  WatcherScopeView,
  WatcherVerdict,
} from '../lib/types';

/**
 * Tools a watcher may use by default: every one only reads the project. The
 * server enforces the same allowlist; the settings grid renders this catalog
 * and a new profile starts with all of them checked.
 */
export const READ_ONLY_WATCHER_TOOLS: string[] = [
  'goal.get',
  'goal.list',
  'skill.get',
  'skill.list',
  'blueprint.listSchemas',
  'blueprint.listDrafts',
  'blueprint.getSchema',
  'blueprint.getDraft',
  'blueprint.checkBlueprint',
  'workspace.searchFunctions',
  'workspace.getFunction',
  'workspace.read_file',
  'workspace.search_file',
  'workspace.list_dir',
  'workspace.traceSymbol',
  'plan.list',
  'plan.get',
  'annotation.list',
];

/**
 * Tools that can change the workspace or the blueprint. They stay visible in
 * the grid but locked: a watcher is read-only by design, so the UI never lets
 * one be granted.
 */
export const MUTATING_WATCHER_TOOLS: string[] = [
  'workspace.write_file',
  'workspace.patch_file',
  'workspace.scanProject',
  'workspace.generateCode',
  'workspace.applyFix',
  'workspace.invokeFn',
  'flow.run',
  'task',
  'terminal.run',
  'terminal.send',
  'blueprint.upsertSchema',
  'blueprint.upsertDraft',
  'blueprint.upsertEdge',
  'blueprint.wireEdge',
  'blueprint.deleteSchema',
  'blueprint.deleteDraft',
  'goal.proposeEdit',
  'plan.upsert',
  'plan.delete',
  'annotation.note',
  'annotation.reply',
  'annotation.setStatus',
  'annotation.markInProgress',
];

/** Human label for one verdict; an unknown value stays renderable. */
export function watcherVerdictLabel(verdict: WatcherVerdict): string {
  switch (verdict) {
    case 'continue':
      return 'Continue';
    case 'nudge':
      return 'Nudge';
    case 'halt':
      return 'Halt';
    case 'complete':
      return 'Complete';
    default:
      return 'Unknown';
  }
}

/** Badge tone for one verdict: halt is the only error state. */
export function watcherVerdictTone(
  verdict: WatcherVerdict
): 'ok' | 'accent' | 'warn' | 'err' | 'neutral' {
  switch (verdict) {
    case 'nudge':
      return 'accent';
    case 'halt':
      return 'err';
    case 'complete':
      return 'ok';
    case 'continue':
    default:
      return 'neutral';
  }
}

/** Counts findings by severity; an unknown severity is ignored, not guessed. */
export function findingSummary(findings: WatcherFinding[]): {
  errors: number;
  warnings: number;
  infos: number;
} {
  const summary = { errors: 0, warnings: 0, infos: 0 };
  for (const finding of findings) {
    if (finding.severity === 'error') summary.errors += 1;
    else if (finding.severity === 'warn') summary.warnings += 1;
    else if (finding.severity === 'info') summary.infos += 1;
  }
  return summary;
}

/**
 * Whether the Stage action may fill the composer. Only a watcher-authored
 * next prompt is stageable; complete and audit-only runs carry none, and the
 * human still sends the staged text explicitly.
 */
export function canStageWatcherRun(run: WatcherRunResponse | undefined): boolean {
  if (!run || run.verdict === 'complete') return false;
  return Boolean((run.nextPrompt ?? '').trim());
}

/**
 * Text the Stage action puts in the composer; empty when the run carries no
 * next prompt. It is never sent automatically.
 */
export function stagedWatcherPrompt(run: WatcherRunResponse): string {
  if (!canStageWatcherRun(run)) return '';
  return (run.nextPrompt ?? '').trim();
}

/** Structured content read from one automatic watcher verdict message. */
export interface WatcherVerdictMessage {
  verdict: WatcherVerdict;
  rationale: string;
  nextPrompt: string;
  findings: WatcherFinding[];
}

const WATCHER_VERDICTS: readonly WatcherVerdict[] = ['continue', 'nudge', 'halt', 'complete'];

function isPlainRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === 'object' && value !== null && !Array.isArray(value);
}

/** Finds the first balanced JSON object inside free-form model text. */
function extractVerdictObject(text: string): Record<string, unknown> | null {
  const trimmed = text.trim();
  if (!trimmed) return null;
  const attempts = [trimmed];
  const fenced = trimmed.match(/```(?:json)?\s*([\s\S]*?)```/i);
  if (fenced?.[1]) attempts.push(fenced[1].trim());
  for (const attempt of attempts) {
    try {
      const parsed: unknown = JSON.parse(attempt);
      if (isPlainRecord(parsed)) return parsed;
    } catch {
      // Not bare JSON; fall through to scanning for a balanced object.
    }
    for (
      let start = attempt.indexOf('{');
      start !== -1;
      start = attempt.indexOf('{', start + 1)
    ) {
      let depth = 0;
      let inString = false;
      let escaped = false;
      for (let index = start; index < attempt.length; index += 1) {
        const char = attempt[index];
        if (inString) {
          if (escaped) escaped = false;
          else if (char === '\\') escaped = true;
          else if (char === '"') inString = false;
          continue;
        }
        if (char === '"') {
          inString = true;
        } else if (char === '{') {
          depth += 1;
        } else if (char === '}') {
          depth -= 1;
          if (depth === 0) {
            try {
              const parsed: unknown = JSON.parse(attempt.slice(start, index + 1));
              if (isPlainRecord(parsed)) return parsed;
            } catch {
              // Keep scanning from the next opening brace.
            }
            break;
          }
        }
      }
    }
  }
  return null;
}

function normalizeVerdictFindings(value: unknown): WatcherFinding[] {
  if (!Array.isArray(value)) return [];
  const out: WatcherFinding[] = [];
  const seen = new Set<string>();
  for (const item of value) {
    if (!isPlainRecord(item)) continue;
    const title = typeof item.title === 'string' ? item.title.trim() : '';
    if (!title) continue;
    const rawSeverity =
      typeof item.severity === 'string' ? item.severity.trim().toLowerCase() : '';
    const severity: WatcherFinding['severity'] =
      rawSeverity === 'error' ||
      rawSeverity === 'err' ||
      rawSeverity === 'critical' ||
      rawSeverity === 'high'
        ? 'error'
        : rawSeverity === 'warn' || rawSeverity === 'warning' || rawSeverity === 'medium'
          ? 'warn'
          : 'info';
    const rawKey = typeof item.key === 'string' ? item.key.trim() : '';
    const key = (rawKey || `llm-${title}`).slice(0, 120);
    if (seen.has(key)) continue;
    seen.add(key);
    out.push({
      key,
      severity,
      title: title.slice(0, 160),
      detail: typeof item.detail === 'string' ? item.detail.trim().slice(0, 600) : '',
    });
    if (out.length >= 20) break;
  }
  return out;
}

/**
 * Parses one stored automatic watcher reply into a verdict card; null means
 * malformed or non-JSON text that the dialog should render as a halt fallback.
 */
export function parseWatcherVerdictMessage(content: string): WatcherVerdictMessage | null {
  const object = extractVerdictObject(content);
  if (!object) return null;
  const rawVerdict = typeof object.verdict === 'string' ? object.verdict.trim().toLowerCase() : '';
  if (!WATCHER_VERDICTS.includes(rawVerdict as WatcherVerdict)) return null;
  const verdict = rawVerdict as WatcherVerdict;
  const rationale = typeof object.rationale === 'string' ? object.rationale.trim() : '';
  const rawPrompt = object.nextPrompt ?? object.next_prompt;
  const nextPrompt =
    verdict === 'complete' || typeof rawPrompt !== 'string' ? '' : rawPrompt.trim();
  return {
    verdict,
    rationale,
    nextPrompt,
    findings: normalizeVerdictFindings(object.findings),
  };
}

/** Groups persisted open findings by watcher for the supervisor strip. */
export function groupFindingsByWatcher(
  findings: ScopeFinding[]
): Record<string, WatcherFinding[]> {
  const grouped: Record<string, WatcherFinding[]> = {};
  for (const finding of findings) {
    const watcherId = finding.watcherId.trim();
    if (!watcherId) continue;
    const row: WatcherFinding = {
      key: finding.key,
      severity: finding.severity,
      title: finding.title,
      detail: finding.detail,
    };
    (grouped[watcherId] ??= []).push(row);
  }
  return grouped;
}

/** A fresh manual run wins over stored findings loaded before the run. */
export function watcherDisplayFindings(
  run: WatcherRunResponse | undefined,
  stored: WatcherFinding[] | undefined
): WatcherFinding[] {
  if (run) return run.findings ?? [];
  return stored ?? [];
}

/** Human label for one watcher mode. */
export function watcherModeLabel(mode: WatcherMode): string {
  switch (mode) {
    case 'auto_continue':
      return 'Auto-continue';
    case 'audit_only':
      return 'Audit only';
    case 'nudge':
    default:
      return 'Nudge';
  }
}

/** Display order of the 3-way mode segmented control. */
export const WATCHER_MODES: readonly WatcherMode[] = [
  'audit_only',
  'nudge',
  'auto_continue',
];

/** Audit-only runs never trigger follow-up turns, so countdown fields dim. */
export function watcherModeDimsSchedule(mode: WatcherMode): boolean {
  return mode === 'audit_only';
}

/** One namespace group of read-only watcher tools, counted from the live catalog. */
export interface WatcherToolGroup {
  namespace: string;
  label: string;
  tools: string[];
  count: number;
}

/** Groups read-only tools by their `namespace.tool` prefix without hardcoding counts. */
export function watcherToolGroups(
  tools: readonly string[] = READ_ONLY_WATCHER_TOOLS
): WatcherToolGroup[] {
  const order: string[] = [];
  const buckets = new Map<string, string[]>();
  for (const raw of tools) {
    const tool = raw.trim();
    if (!tool) continue;
    const namespace = tool.includes('.') ? tool.slice(0, tool.indexOf('.')) : tool;
    let bucket = buckets.get(namespace);
    if (!bucket) {
      bucket = [];
      buckets.set(namespace, bucket);
      order.push(namespace);
    }
    if (!bucket.includes(tool)) bucket.push(tool);
  }
  return order.map((namespace) => {
    const bucket = buckets.get(namespace) ?? [];
    return {
      namespace,
      label: `${namespace}.*`,
      tools: bucket,
      count: bucket.length,
    };
  });
}

/** Only registered read-only tools survive; duplicates and mutating names drop. */
export function sanitizeWatcherTools(
  tools: readonly string[],
  catalog: readonly string[] = READ_ONLY_WATCHER_TOOLS
): string[] {
  const allowed = new Set(catalog);
  const out: string[] = [];
  for (const raw of tools) {
    const tool = raw.trim();
    if (!tool || !allowed.has(tool) || out.includes(tool)) continue;
    out.push(tool);
  }
  return out;
}

/** Live count of allowed read-only tools (never includes mutating entries). */
export function countAllowedWatcherTools(
  allowed: readonly string[],
  catalog: readonly string[] = READ_ONLY_WATCHER_TOOLS
): number {
  return sanitizeWatcherTools(allowed, catalog).length;
}

/** True when every tool in one namespace group is allowed. */
export function watcherNamespaceAllowed(
  allowed: readonly string[],
  namespace: string,
  catalog: readonly string[] = READ_ONLY_WATCHER_TOOLS
): boolean {
  const group = watcherToolGroups(catalog).find((entry) => entry.namespace === namespace);
  if (!group) return false;
  const picked = new Set(sanitizeWatcherTools(allowed, catalog));
  return group.tools.every((tool) => picked.has(tool));
}

/** Adds or removes every read-only tool in one namespace group. */
export function toggleWatcherNamespace(
  allowed: readonly string[],
  namespace: string,
  catalog: readonly string[] = READ_ONLY_WATCHER_TOOLS
): string[] {
  const group = watcherToolGroups(catalog).find((entry) => entry.namespace === namespace);
  if (!group) return sanitizeWatcherTools(allowed, catalog);
  const picked = sanitizeWatcherTools(allowed, catalog);
  const allOn = group.tools.every((tool) => picked.includes(tool));
  if (allOn) {
    return picked.filter((tool) => !group.tools.includes(tool));
  }
  // Preserve catalog order so payloads stay deterministic across toggles.
  const wanted = new Set([...picked, ...group.tools]);
  return catalog.filter((tool) => wanted.has(tool));
}

/** Adds or removes one individual tool while keeping the read-only invariant. */
export function toggleWatcherTool(
  allowed: readonly string[],
  tool: string,
  catalog: readonly string[] = READ_ONLY_WATCHER_TOOLS
): string[] {
  if (!catalog.includes(tool)) return sanitizeWatcherTools(allowed, catalog);
  const picked = sanitizeWatcherTools(allowed, catalog);
  if (picked.includes(tool)) return picked.filter((entry) => entry !== tool);
  const wanted = new Set([...picked, tool]);
  return catalog.filter((entry) => wanted.has(entry));
}

/** Watcher id behind a `watcher:<id>` origin stamp, or null for human turns. */
export function watcherOriginId(origin: string | undefined): string | null {
  const trimmed = (origin ?? '').trim();
  const prefix = 'watcher:';
  if (!trimmed.toLowerCase().startsWith(prefix)) return null;
  const id = trimmed.slice(prefix.length).trim();
  return id || null;
}

/** Badge text for a watcher-authored turn; named when the profile is known. */
export function watcherOriginLabel(
  origin: string | undefined,
  names: Readonly<Record<string, string | undefined>> = {}
): string | null {
  const id = watcherOriginId(origin);
  if (!id) return null;
  const name = (names[id] ?? '').trim();
  return name ? `Watcher \u00b7 ${name}` : `Watcher ${id}`;
}

/** Whole-second countdown as `m:ss`, clamped to zero. */
export function countdownClock(remainingSeconds: number): string {
  const total = Number.isFinite(remainingSeconds)
    ? Math.max(0, Math.ceil(remainingSeconds))
    : 0;
  const minutes = Math.floor(total / 60);
  const seconds = total % 60;
  return `${minutes}:${String(seconds).padStart(2, '0')}`;
}

/** Fraction of a countdown still remaining, as a whole percent in 0..100. */
export function watcherCountdownPercent(
  countdown: Pick<WatcherCountdown, 'remainingSeconds' | 'totalSeconds'>
): number {
  const total = Math.max(0, countdown.totalSeconds);
  if (total === 0) return 0;
  const remaining = Math.max(0, Math.min(countdown.remainingSeconds, total));
  return Math.round((remaining / total) * 100);
}

/** Human label for why a pending auto-continue stopped. */
export function watcherStopLabel(reason: string): string {
  switch (reason.trim()) {
    case 'halt':
      return 'Halted';
    case 'activity':
      return 'Paused by activity';
    case 'paused':
      return 'Paused';
    case 'cancelled':
      return 'Cancelled';
    case 'take_over':
      return 'Taken over';
    case 'human':
      return 'Human turn';
    case 'turn_limit':
      return 'Turn limit';
    case 'dispatch_failed':
      return 'Dispatch failed';
    case 'disabled':
      return 'Disabled';
    default:
      return 'Stopped';
  }
}

/** Tone for a stop notice: halts and failures read as errors, the rest warn. */
export function watcherStopTone(reason: string): 'err' | 'warn' {
  return reason === 'halt' || reason === 'dispatch_failed' || reason === 'turn_limit'
    ? 'err'
    : 'warn';
}

/** Collapsed sticker status derived from the live scope rows. */
export function watcherStickerSummary(rows: readonly WatcherScopeView[]): {
  total: number;
  enabled: number;
  running: boolean;
  paused: boolean;
  active: boolean;
  alert: boolean;
  tone: 'err' | 'active' | 'warn' | 'ok' | 'idle';
} {
  const total = rows.length;
  const enabled = rows.filter((row) => row.enabled).length;
  const running = rows.some((row) => row.countdown?.state === 'running');
  const paused = !running && rows.some((row) => row.countdown?.state === 'paused');
  const alert = rows.some(
    (row) => row.stop !== undefined && watcherStopTone(row.stop.reason) === 'err'
  );
  return {
    total,
    enabled,
    running,
    paused,
    active: running,
    alert,
    tone: alert ? 'err' : running ? 'active' : paused ? 'warn' : enabled > 0 ? 'ok' : 'idle',
  };
}

/**
 * Watcher the sticker opens: running countdown, paused countdown, any stop,
 * first enabled profile, then first row. Returning null means no profiles.
 */
export function watcherStickerTargetId(
  rows: readonly WatcherScopeView[]
): string | null {
  const running = rows.find((row) => row.countdown?.state === 'running');
  if (running) return running.profile.id;
  const paused = rows.find((row) => row.countdown?.state === 'paused');
  if (paused) return paused.profile.id;
  const stopped = rows.find((row) => Boolean(row.stop));
  if (stopped) return stopped.profile.id;
  const enabled = rows.find((row) => row.enabled);
  if (enabled) return enabled.profile.id;
  return rows[0]?.profile.id ?? null;
}

/** Human label for a persisted transcript message's lifecycle. */
export function watcherMessageStatusLabel(status: AssistantMessageStatus): string {
  switch (status) {
    case 'streaming':
      return 'Streaming';
    case 'awaiting_confirmation':
      return 'Awaiting confirmation';
    case 'interrupted':
      return 'Interrupted';
    case 'complete':
    default:
      return 'Complete';
  }
}

/** Badge tone for a transcript message; only an interrupted turn is an error. */
export function watcherMessageStatusTone(
  status: AssistantMessageStatus
): 'neutral' | 'accent' | 'warn' | 'err' {
  switch (status) {
    case 'streaming':
      return 'accent';
    case 'awaiting_confirmation':
      return 'warn';
    case 'interrupted':
      return 'err';
    case 'complete':
    default:
      return 'neutral';
  }
}

/**
 * Manual-run notice for settings. A halted run keeps its fail-closed headline
 * and appends the first error finding detail so provider failures are visible.
 */
export function watcherRunNotice(name: string, run: WatcherRunResponse): string {
  const rationale = run.rationale.trim().replace(/\.$/, '');
  const base = `Ran ${name}: ${watcherVerdictLabel(run.verdict)}${
    rationale ? ` \u2014 ${rationale}` : ''
  }.`;
  if (run.verdict !== 'halt') return base;
  const detail = (run.findings ?? [])
    .filter((finding) => finding.severity === 'error')
    .map((finding) => finding.detail.trim())
    .find(Boolean);
  if (!detail || base.includes(detail)) return base;
  const clipped = detail.length > 240 ? `${detail.slice(0, 237)}\u2026` : detail;
  return `${base} ${clipped}`;
}

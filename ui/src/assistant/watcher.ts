/**
 * Pure watcher rules for AI Settings and the assistant supervisor strip. The
 * panel owns fetching; this module only decides labels, tones, the finding
 * roll-up and the prompt staged into the composer, so every rule is testable
 * without a DOM.
 */
import type {
  ScopeFinding,
  WatcherFinding,
  WatcherMode,
  WatcherRunResponse,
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
  'workspace.listDir',
  'workspace.traceSymbol',
  'plan.list',
  'plan.get',
  'annotation.list',
  'change.list',
  'type.list',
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
  'terminal.run',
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

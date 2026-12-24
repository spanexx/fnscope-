/**
 * Pure watcher rules for AI Settings and the assistant supervisor strip. The
 * panel owns fetching; this module only decides labels, tones, the finding
 * roll-up and the prompt staged into the composer, so every rule is testable
 * without a DOM.
 */
import type {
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

/** Most findings one digest lists; the summary line still reports the rest. */
const DIGEST_FINDING_LIMIT = 3;

/** `1 warning` vs `2 warnings`; the digest is read by a human. */
function countLabel(count: number, singular: string): string {
  return `${count} ${singular}${count === 1 ? '' : 's'}`;
}

/** Errors first, then warnings, then info; stable for equal severities. */
function severityRank(severity: WatcherFinding['severity']): number {
  if (severity === 'error') return 0;
  if (severity === 'warn') return 1;
  return 2;
}

/**
 * Text the Stage action puts in the composer. A watcher-authored next prompt
 * wins; otherwise the digest names the verdict, the rationale and the worst
 * findings so the human can still act. It is never sent automatically.
 */
export function stagedWatcherPrompt(run: WatcherRunResponse): string {
  const next = (run.nextPrompt ?? '').trim();
  if (next) return next;

  const rationale = (run.rationale ?? '').trim();
  const label = watcherVerdictLabel(run.verdict);
  const lines = [rationale ? `Watcher check \u00b7 ${label}: ${rationale}` : `Watcher check \u00b7 ${label}`];

  const findings = [...(run.findings ?? [])].sort(
    (left, right) =>
      severityRank(left.severity) - severityRank(right.severity) ||
      left.title.localeCompare(right.title)
  );
  const summary = findingSummary(findings);
  if (summary.errors || summary.warnings || summary.infos) {
    lines.push(
      `Findings \u00b7 ${countLabel(summary.errors, 'error')}, ${countLabel(summary.warnings, 'warning')}, ${countLabel(summary.infos, 'info')}`
    );
  }
  for (const finding of findings.slice(0, DIGEST_FINDING_LIMIT)) {
    lines.push(
      `- [${finding.severity}] ${finding.title}${finding.detail ? `: ${finding.detail}` : ''}`
    );
  }
  return lines.join('\n');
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

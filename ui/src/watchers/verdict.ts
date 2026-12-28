/** Watcher verdict labels, parsed verdict cards, findings roll-up and staging rules. */
import type {
  ScopeFinding,
  WatcherFinding,
  WatcherRunResponse,
  WatcherVerdict,
} from './types';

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


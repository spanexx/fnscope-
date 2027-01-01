/** Pure action/tool summary for one collapsible work group header. */
import type { ScopeEventStep } from './agentEvents';
import {
  isNewFileChange,
  normalizeToolVerb,
  parseSearchRun,
  parseShellRun,
} from './streamFormat';

/** One header-summary part with an optional semantic tone. */
export interface GroupSummaryPart {
  text: string;
  tone?: 'err';
}

/** Collapsible phase header copy plus total wall time of its rows. */
export function summarizeGroup(steps: readonly ScopeEventStep[]): {
  text: string;
  parts: GroupSummaryPart[];
  durationMs: number;
} {
  let commands = 0;
  let codeRuns = 0;
  let searches = 0;
  let failed = 0;
  let reads = 0;
  let thoughts = 0;
  let otherTools = 0;
  const edited = new Set<string>();
  const wrote = new Set<string>();
  let durationMs = 0;
  for (const step of steps) {
    if (typeof step.durationMs === 'number' && Number.isFinite(step.durationMs) && step.durationMs > 0) {
      durationMs += step.durationMs;
    }
    const isThought =
      step.kind === 'ThoughtStarted' ||
      step.kind === 'ThoughtCompleted' ||
      step.kind === 'ThoughtSummary' ||
      step.label === 'Thought';
    if (isThought) {
      thoughts += 1;
      continue;
    }
    if (step.stepLimit || step.retry || step.answeredQuestion || step.compaction || step.stop) continue;
    const tool = (step.tool ?? '').trim();
    const parts = normalizeToolVerb(step.label);
    const files = step.files ?? (step.file ? [step.file] : []);
    for (const file of files) {
      if (isNewFileChange(file)) wrote.add(file.path);
      else edited.add(file.path);
    }
    const search = parseSearchRun(step);
    if (parts.verb === 'Shell' || step.shell) {
      commands += 1;
      const shell = parseShellRun(step);
      if (shell?.failed) failed += 1;
    } else if (search) {
      searches += 1;
    } else if (parts.verb === 'Read' || tool === 'workspace.read_file' || tool === 'workspace.list_dir') {
      reads += 1;
    } else if (tool === 'code.run' || tool === 'code_run' || /^code\s*run$/i.test(step.label.trim())) {
      codeRuns += 1;
    } else if (!files.length && (tool || parts.verb !== 'Tool')) {
      otherTools += 1;
    }
  }
  const group: GroupSummaryPart[] = [];
  if (edited.size) group.push({ text: `Edited ${edited.size} file${edited.size === 1 ? '' : 's'}` });
  if (wrote.size) group.push({ text: `Wrote ${wrote.size} file${wrote.size === 1 ? '' : 's'}` });
  if (commands) group.push({ text: `Ran ${commands} command${commands === 1 ? '' : 's'}` });
  if (codeRuns) group.push({ text: `Ran ${codeRuns} code run${codeRuns === 1 ? '' : 's'}` });
  if (searches) group.push({ text: `${searches} search${searches === 1 ? '' : 'es'}` });
  if (reads) group.push({ text: `Read ${reads} file${reads === 1 ? '' : 's'}` });
  if (otherTools) group.push({ text: `Used ${otherTools} tool${otherTools === 1 ? '' : 's'}` });
  if (failed) group.push({ text: `${failed} failed`, tone: 'err' });
  if (!group.length && thoughts) {
    group.push({ text: `${thoughts} thought${thoughts === 1 ? '' : 's'}` });
  } else if (!group.length && steps.length) {
    group.push({ text: `${steps.length} action${steps.length === 1 ? '' : 's'}` });
  }
  return {
    text: group.map((part) => part.text).join(' \u00b7 '),
    parts: group,
    durationMs,
  };
}

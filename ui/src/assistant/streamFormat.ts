/**
 * Pure formatting rules for the assistant action stream: quiet tool verbs,
 * tabular durations, grouped phase summaries, unified/token diffs, search
 * hits, shell failures and test-runner cards. DOM-free so every rule is
 * testable without React.
 */
import type { ScopeEventStep, ScopeFileChange, ScopeShellRun } from './agentEvents';

/** One inline token segment of a changed line. */
export interface DiffSegment {
  text: string;
  changed: boolean;
}

/** One rendered unified-diff line. */
export interface DiffRow {
  type: 'context' | 'add' | 'del' | 'hunk';
  oldLine?: number;
  newLine?: number;
  text: string;
  segments?: DiffSegment[];
}

/** Normalized verb, target and dimmed inline flags for one tool row. */
export interface ToolVerb {
  verb: string;
  target: string;
  flags: string[];
  raw: string;
}

const VERB_MAP: Record<string, string> = {
  read: 'Read',
  'workspace.read_file': 'Read',
  'workspace.readfile': 'Read',
  'workspace.getfunction': 'Read',
  getfunction: 'Read',
  edit: 'Edit',
  patch: 'Edit',
  multiedit: 'Edit',
  'workspace.patch_file': 'Edit',
  write: 'Write',
  'workspace.write_file': 'Write',
  grep: 'Grep',
  rg: 'Grep',
  'workspace.search_file': 'Grep',
  search_file: 'Grep',
  bash: 'Shell',
  shell: 'Shell',
  terminal: 'Shell',
  'terminal.run': 'Shell',
  'terminal.send': 'Shell',
  send: 'Shell',
  blueprint: 'Blueprint',
  thought: 'Thought',
  thoughtsummary: 'Thought',
  task: 'Task',
  tasks: 'Tasks',
  todo_write: 'Tasks',
  todowrite: 'Tasks',
  focus: 'Focus',
  discover: 'Discover',
  screen: 'Screen',
  ui: 'Screen',
  app: 'Screen',
  list: 'List',
  find: 'Find',
  glob: 'Find',
  fetch: 'Fetch',
  webfetch: 'Fetch',
  scan: 'Scan',
  generate: 'Generate',
  invoke: 'Invoke',
  flow: 'Flow',
  search: 'Search',
  'workspace.searchfunctions': 'Search',
  diagnostics: 'Diagnostics',
  action: 'Action',
};

const FLAG_TOKEN = /^(?:offset|limit|line|lines|max|maxMatches|timeout)=\S+$/;

function canonicalVerb(word: string): string | null {
  const key = word.trim().toLowerCase();
  if (!key) return null;
  const mapped = VERB_MAP[key];
  if (mapped) return mapped;
  // Namespaced fallbacks such as `workspace.searchFunctions` arrive lowercase.
  if (key.includes('.')) {
    const tail = key.split('.').pop() ?? '';
    if (VERB_MAP[tail]) return VERB_MAP[tail];
  }
  return null;
}

/** Strips the `Run` prefix and maps routine tool labels onto quiet verbs. */
export function normalizeToolVerb(label: string): ToolVerb {
  const raw = label.trim();
  const doubleSplit = raw.split(/\s{2,}/);
  let head = (doubleSplit[0] ?? '').trim();
  let tail = doubleSplit.slice(1).join('  ').trim();
  if (doubleSplit.length === 1 && raw.includes(' ')) {
    const single = raw.indexOf(' ');
    head = raw.slice(0, single).trim();
    tail = raw.slice(single + 1).trim();
  }
  let verb = canonicalVerb(head);
  if (head.toLowerCase() === 'run') {
    const [firstWord, ...restWords] = tail.split(/\s+/).filter(Boolean);
    const inner = canonicalVerb(firstWord ?? '');
    if (inner) {
      verb = inner;
      tail = restWords.join(' ');
    } else if (firstWord) {
      verb = /^[a-z]/.test(firstWord)
        ? `${firstWord[0].toUpperCase()}${firstWord.slice(1)}`
        : firstWord;
      tail = restWords.join(' ');
    } else {
      verb = 'Run';
    }
  }
  if (!verb) {
    if (/^[a-z]/.test(head)) verb = `${head[0].toUpperCase()}${head.slice(1)}`;
    else verb = head || 'Tool';
  }
  const flags: string[] = [];
  let target = tail;
  if (verb !== 'Shell' && target) {
    const kept: string[] = [];
    for (const token of target.split(/\s+/).filter(Boolean)) {
      if (FLAG_TOKEN.test(token)) flags.push(token);
      else kept.push(token);
    }
    target = kept.join(' ');
  }
  return { verb, target, flags, raw };
}

/** Tabular duration label; empty for missing or zero timings. */
export function formatDuration(ms: number | undefined | null): string {
  if (typeof ms !== 'number' || !Number.isFinite(ms) || ms <= 0) return '';
  if (ms < 1000) return `${Math.max(0.1, Math.round(ms / 100) / 10).toFixed(1)}s`;
  if (ms < 10000) {
    const rounded = Math.round(ms / 100) / 10;
    return Number.isInteger(rounded) ? `${rounded}s` : `${rounded.toFixed(1)}s`;
  }
  return `${Math.round(ms / 1000)}s`;
}

/** Thought rows hide noisy 0–1 second durations; live work keeps its timer. */
export function shouldShowThoughtDuration(
  ms: number | undefined,
  working = false
): boolean {
  if (working) return typeof ms === 'number' && ms > 0;
  return typeof ms === 'number' && Number.isFinite(ms) && ms > 1500;
}

/** Splits a path into dim directory prefix and bold filename. */
export function splitFilePath(path: string): { dir: string; name: string } {
  const normalized = path.replace(/\\/g, '/');
  const index = normalized.lastIndexOf('/');
  if (index < 0) return { dir: '', name: normalized };
  return { dir: normalized.slice(0, index + 1), name: normalized.slice(index + 1) };
}

/** Compact uppercase file-type badge (`TS`, `TSX`, `RS`, `JS`, `MD`, ...). */
export function fileTypeBadge(path: string): string {
  const name = splitFilePath(path).name;
  const dot = name.lastIndexOf('.');
  const ext = dot > 0 ? name.slice(dot + 1).toLowerCase() : '';
  switch (ext) {
    case 'ts':
      return 'TS';
    case 'tsx':
      return 'TSX';
    case 'js':
    case 'jsx':
    case 'mjs':
    case 'cjs':
      return 'JS';
    case 'rs':
      return 'RS';
    case 'md':
    case 'mdx':
      return 'MD';
    case 'json':
      return 'JSON';
    case 'css':
    case 'scss':
      return 'CSS';
    case 'html':
      return 'HTML';
    case 'py':
      return 'PY';
    case 'go':
      return 'GO';
    case 'sql':
      return 'SQL';
    case 'sh':
    case 'bash':
      return 'SH';
    case 'yml':
    case 'yaml':
      return 'YML';
    case 'toml':
      return 'TOML';
    case 'java':
      return 'JAVA';
    case 'kt':
      return 'KT';
    case 'rb':
      return 'RB';
    case 'php':
      return 'PHP';
    case 'swift':
      return 'SWIFT';
    default:
      return ext ? ext.slice(0, 2).toUpperCase() : 'TXT';
  }
}

/** True when the change represents a brand-new file (`NEW` badge). */
export function isNewFileChange(file: ScopeFileChange): boolean {
  if (file.created === true) return true;
  const diff = file.diff || '';
  return (
    diff.includes('new file mode') ||
    diff.split(/\r?\n/).some((line) => line.trim() === '--- /dev/null')
  );
}

function tokenizeLine(text: string): string[] {
  return text.match(/\s+|[A-Za-z0-9_]+|[^\sA-Za-z0-9_]+/g) ?? [];
}

function pushSegment(out: DiffSegment[], text: string, changed: boolean): void {
  if (!text) return;
  const last = out[out.length - 1];
  if (last && last.changed === changed) last.text += text;
  else out.push({ text, changed });
}

/** Token-level LCS diff for one removed/added line pair. */
export function tokenSegments(
  before: string,
  after: string
): { removed: DiffSegment[]; added: DiffSegment[] } {
  if (before === after) {
    return {
      removed: [{ text: before, changed: false }],
      added: [{ text: after, changed: false }],
    };
  }
  const left = tokenizeLine(before);
  const right = tokenizeLine(after);
  if (left.length * right.length > 90000) {
    // Very long lines fall back to a whole-line highlight; still bounded work.
    return {
      removed: [{ text: before, changed: true }],
      added: [{ text: after, changed: true }],
    };
  }
  const rows = left.length + 1;
  const cols = right.length + 1;
  const table: Uint32Array[] = Array.from({ length: rows }, () => new Uint32Array(cols));
  for (let i = left.length - 1; i >= 0; i -= 1) {
    for (let j = right.length - 1; j >= 0; j -= 1) {
      table[i][j] =
        left[i] === right[j]
          ? table[i + 1][j + 1] + 1
          : Math.max(table[i + 1][j], table[i][j + 1]);
    }
  }
  const keptLeft = new Array<boolean>(left.length).fill(false);
  const keptRight = new Array<boolean>(right.length).fill(false);
  let i = 0;
  let j = 0;
  while (i < left.length && j < right.length) {
    if (left[i] === right[j]) {
      keptLeft[i] = true;
      keptRight[j] = true;
      i += 1;
      j += 1;
    } else if (table[i + 1][j] >= table[i][j + 1]) {
      i += 1;
    } else {
      j += 1;
    }
  }
  const removed: DiffSegment[] = [];
  left.forEach((token, index) => pushSegment(removed, token, !keptLeft[index]));
  const added: DiffSegment[] = [];
  right.forEach((token, index) => pushSegment(added, token, !keptRight[index]));
  return { removed, added };
}

const HUNK_HEADER = /^@@ -(\d+)(?:,\d+)? \+(\d+)(?:,\d+)? @@/;

/** Parses one unified diff into numbered rows with token-level segments. */
export function parseUnifiedDiff(diff: string): DiffRow[] {
  const raw = (diff || '').replace(/\r\n?/g, '\n');
  if (!raw.trim()) return [];
  const rows: DiffRow[] = [];
  let oldNo: number | undefined;
  let newNo: number | undefined;
  let sawHeader = false;
  for (const line of raw.split('\n')) {
    if (
      line.startsWith('diff --git') ||
      line.startsWith('index ') ||
      line.startsWith('--- ') ||
      line.startsWith('+++ ') ||
      line.startsWith('\\ No newline')
    ) {
      continue;
    }
    const hunk = HUNK_HEADER.exec(line);
    if (hunk) {
      oldNo = Number(hunk[1]);
      newNo = Number(hunk[2]);
      sawHeader = true;
      rows.push({ type: 'hunk', text: line });
      continue;
    }
    if (!sawHeader && oldNo === undefined && newNo === undefined) {
      // Synthetic diffs without a hunk header still get sequential line numbers.
      oldNo = 1;
      newNo = 1;
    }
    if (line.startsWith('+')) {
      rows.push({ type: 'add', newLine: newNo, text: line.slice(1) });
      if (typeof newNo === 'number') newNo += 1;
    } else if (line.startsWith('-')) {
      rows.push({ type: 'del', oldLine: oldNo, text: line.slice(1) });
      if (typeof oldNo === 'number') oldNo += 1;
    } else if (line.startsWith(' ')) {
      rows.push({
        type: 'context',
        oldLine: oldNo,
        newLine: newNo,
        text: line.slice(1),
      });
      if (typeof oldNo === 'number') oldNo += 1;
      if (typeof newNo === 'number') newNo += 1;
    } else if (line.length === 0) {
      rows.push({
        type: 'context',
        oldLine: oldNo,
        newLine: newNo,
        text: '',
      });
      if (typeof oldNo === 'number') oldNo += 1;
      if (typeof newNo === 'number') newNo += 1;
    }
  }
  // Pair adjacent deleted/added runs so only changed tokens are highlighted.
  let index = 0;
  while (index < rows.length) {
    if (rows[index].type === 'del') {
      const delStart = index;
      while (index < rows.length && rows[index].type === 'del') index += 1;
      const addStart = index;
      while (index < rows.length && rows[index].type === 'add') index += 1;
      const delCount = addStart - delStart;
      const addCount = index - addStart;
      const pairs = Math.min(delCount, addCount);
      for (let pair = 0; pair < pairs; pair += 1) {
        const { removed, added } = tokenSegments(
          rows[delStart + pair].text,
          rows[addStart + pair].text
        );
        rows[delStart + pair].segments = removed;
        rows[addStart + pair].segments = added;
      }
      for (let pair = pairs; pair < delCount; pair += 1) {
        rows[delStart + pair].segments = [{ text: rows[delStart + pair].text, changed: true }];
      }
      for (let pair = pairs; pair < addCount; pair += 1) {
        rows[addStart + pair].segments = [{ text: rows[addStart + pair].text, changed: true }];
      }
      continue;
    }
    if (rows[index].type === 'add') {
      rows[index].segments = [{ text: rows[index].text, changed: true }];
    }
    index += 1;
  }
  return rows;
}

/** One search match hit rendered under a `Grep` row. */
export interface SearchMatch {
  path: string;
  line: number;
  text: string;
}

/** Structured search run shown as a match pill plus optional hit list. */
export interface SearchRun {
  pattern: string;
  scope: string;
  glob: string;
  matches: SearchMatch[];
  count: number;
}

function tryJsonObject(output: string | undefined): Record<string, unknown> | null {
  if (!output) return null;
  const trimmed = output.trim();
  if (!trimmed.startsWith('{')) return null;
  try {
    const parsed = JSON.parse(trimmed) as unknown;
    return typeof parsed === 'object' && parsed !== null && !Array.isArray(parsed)
      ? (parsed as Record<string, unknown>)
      : null;
  } catch {
    return null;
  }
}

function parseColonHits(
  output: string,
  defaultPath = ''
): SearchMatch[] {
  const matches: SearchMatch[] = [];
  for (const line of output.replace(/\r\n?/g, '\n').split('\n')) {
    const trimmed = line.trimEnd();
    if (!trimmed.trim()) continue;
    // Greedy path group keeps Windows drive letters and nested colons intact.
    const hit = /^(.+):(\d+):(?:(\d+):)?(.*)$/.exec(trimmed);
    if (!hit) continue;
    const lineNo = Number(hit[2]);
    if (!Number.isFinite(lineNo) || lineNo <= 0) continue;
    const path = hit[1].trim() || defaultPath;
    if (!path) continue;
    matches.push({
      path,
      line: lineNo,
      text: (hit[4] ?? '').trim(),
    });
  }
  return matches;
}

/** Parses a `Grep` row from structured JSON, a shell search or its label. */
export function parseSearchRun(step: ScopeEventStep): SearchRun | null {
  const parts = normalizeToolVerb(step.label);
  // Shell search commands render as shell blocks (Exit N, error detail) so
  // only dedicated Grep rows become search rows with hit lists.
  if (parts.verb === 'Shell') return null;
  const parsed = tryJsonObject(step.output);
  if (parsed && Array.isArray(parsed.matches)) {
    const defaultPath = typeof parsed.path === 'string' ? parsed.path : '';
    const matches: SearchMatch[] = [];
    for (const entry of parsed.matches) {
      if (typeof entry !== 'object' || entry === null) continue;
      const record = entry as Record<string, unknown>;
      const line = Number(record.line);
      if (!Number.isFinite(line) || line <= 0) continue;
      matches.push({
        path: typeof record.path === 'string' && record.path ? record.path : defaultPath,
        line,
        text: typeof record.text === 'string' ? record.text.trim() : '',
      });
    }
    const total = Number(parsed.totalMatches ?? parsed.matchCount ?? matches.length);
    const scope =
      typeof parsed.scope === 'string' && parsed.scope
        ? parsed.scope
        : defaultPath;
    const pattern = typeof parsed.pattern === 'string' ? parsed.pattern : parts.target;
    if (!pattern && !matches.length) return null;
    return {
      pattern,
      scope,
      glob:
        typeof parsed.glob === 'string'
          ? parsed.glob
          : typeof parsed.include === 'string'
            ? parsed.include
            : '',
      matches,
      count: Number.isFinite(total) && total > 0 ? Math.floor(total) : matches.length,
    };
  }
  if (parts.verb !== 'Grep') return null;
  const rawOutput = typeof step.output === 'string' ? step.output : '';
  const matches = parseColonHits(rawOutput);
  return {
    pattern: parts.target,
    scope: '',
    glob: '',
    matches,
    count: matches.length,
  };
}

/** One concise shell failure line; empty when the command succeeded. */
export function shellErrorDetail(output: string): string {
  const lines = (output || '')
    .replace(/\r\n?/g, '\n')
    .split('\n')
    .map((line) => line.trim())
    .filter((line) => line && !isPowerShellWrapperLine(line));
  if (!lines.length) return '';
  const preferred = lines.find((line) =>
    /error|invalid|failed|cannot|not found|exception|unknown|denied|missing/i.test(line)
  );
  const chosen = preferred ?? lines[0];
  return chosen.length > 200 ? `${chosen.slice(0, 199)}\u2026` : chosen;
}

/** Normalized shell run for header pills and the expanded output block. */
export interface ShellRunView {
  command: string;
  output: string;
  exitCode: number | null;
  failed: boolean;
  errorLine: string;
  lineCount: number;
  trivial: boolean;
}

/** Resolves a shell step from `step.shell`, JSON output or its label. */
export function parseShellRun(step: ScopeEventStep): ShellRunView | null {
  const parts = normalizeToolVerb(step.label);
  let run: ScopeShellRun | null = step.shell ? { ...step.shell } : null;
  if (!run) {
    const parsed = tryJsonObject(step.output);
    if (parsed && typeof parsed.command === 'string' && parsed.command.trim()) {
      const rawExit = parsed.exitCode;
      run = {
        id: typeof parsed.shellId === 'string' ? parsed.shellId : '',
        command: parsed.command,
        output: typeof parsed.output === 'string' ? parsed.output : '',
        exitCode:
          typeof rawExit === 'number' && Number.isFinite(rawExit)
            ? Math.trunc(rawExit)
            : null,
      };
    }
  }
  if (!run && parts.verb === 'Shell') {
    run = {
      id: '',
      command: parts.target,
      output: typeof step.output === 'string' ? step.output : '',
      exitCode: null,
    };
  }
  if (!run) return null;
  const output = run.output || '';
  const failed =
    (run.exitCode !== null && run.exitCode !== 0) ||
    (run.exitCode === null && step.state === 'failed');
  const nonEmpty = output
    .replace(/\r\n?/g, '\n')
    .split('\n')
    .filter((line) => line.trim().length > 0);
  return {
    command: run.command,
    output,
    exitCode: run.exitCode,
    failed,
    errorLine: failed ? shellErrorDetail(output) || step.detail || '' : '',
    lineCount: nonEmpty.length,
    trivial: nonEmpty.length <= 1,
  };
}

/** True when a shell command is a test-runner invocation. */
export function isTestCommand(command: string): boolean {
  const text = command.trim();
  if (!text) return false;
  return (
    /(^|[\s;&|])(npm|pnpm|yarn|bun)\s+(run\s+)?test\b/i.test(text) ||
    /\bnode\s+--test\b/i.test(text) ||
    /\b(vitest|jest|mocha|ava|pytest|cargo\s+test|go\s+test)\b/i.test(text)
  );
}

/** True for PowerShell's stderr-wrapper noise around native commands. */
export function isPowerShellWrapperLine(line: string): boolean {
  return (
    /NativeCommandError|CategoryInfo|FullyQualifiedErrorId|RemoteException/i.test(line) ||
    /^\s*At line:[0-9]+\s+char:[0-9]+/i.test(line) ||
    /^\s*\+(\s|~)/.test(line) ||
    /^\s*~+\s*$/.test(line)
  );
}

/** One parsed test row with duration and failure detail lines. */
export interface TestRow {
  name: string;
  status: 'passed' | 'failed';
  durationMs?: number;
  details: string[];
  expected?: string;
  received?: string;
}

/** Structured test output rendered by the test-runner card. */
export interface TestOutputModel {
  recognized: boolean;
  passed: number;
  failed: number;
  rows: TestRow[];
  wrappers: string[];
  summary: string | null;
  otherLines: string[];
}

const ANSI = /\u001b\[[0-9;?]*[ -/]*[@-~]/g;
const PASS_ROW = /^\s*(?:[\u2714\u2713\u221a]|ok\s+\d+\s+-|PASS(?:\s|$))\s*(.+)$/;
const FAIL_ROW = /^\s*(?:[\u2716\u2717\u00d7]|not ok\s+\d+\s+-|FAIL(?:\s|$))\s*(.+)$/;
const ROW_DURATION = /\s*\(?(\d+(?:\.\d+)?)\s*(ms|s)\)?\s*$/;

function extractRowDuration(name: string): { name: string; durationMs?: number } {
  const hit = ROW_DURATION.exec(name);
  if (!hit) return { name: name.trim() };
  const value = Number(hit[1]);
  if (!Number.isFinite(value)) return { name: name.trim() };
  const durationMs = hit[2] === 's' ? value * 1000 : value;
  return {
    name: name.slice(0, hit.index).trim() || name.trim(),
    durationMs,
  };
}

/** Wrapper lines plus the `node.exe : ...` line immediately above them. */
function markWrapperLines(lines: string[]): boolean[] {
  const marked = lines.map((line) => isPowerShellWrapperLine(line));
  for (let index = 0; index < lines.length; index += 1) {
    if (marked[index]) continue;
    const line = lines[index];
    if (!/[ \t]:[ \t]/.test(line)) continue;
    const lookahead = lines.slice(index + 1, index + 4);
    if (
      lookahead.some((next) =>
        /At line:[0-9]+|CategoryInfo|RemoteException|NativeCommandError|FullyQualifiedErrorId/i.test(
          next
        )
      )
    ) {
      marked[index] = true;
    }
  }
  return marked;
}

/** Parses test-runner output into pass/fail rows, wrappers and counts. */
export function parseTestOutput(output: string): TestOutputModel {
  const clean = (output || '').replace(ANSI, '').replace(/\r\n?/g, '\n');
  const lines = clean.split('\n');
  const wrapperFlags = markWrapperLines(lines);
  const wrappers: string[] = [];
  lines.forEach((line, index) => {
    if (wrapperFlags[index] && line.trim()) wrappers.push(line.trim());
  });

  const rows: TestRow[] = [];
  const otherLines: string[] = [];
  const summaryCounts: { tests?: number; pass?: number; fail?: number } = {};
  let summary: string | null = null;
  let currentFailed: TestRow | null = null;

  const recordSummary = (line: string): boolean => {
    const hash = /^(?:\u2139|#)\s*(tests|pass|fail|suites)\s+(\d+)/i.exec(line.trim());
    if (hash) {
      const key = hash[1].toLowerCase();
      const count = Number(hash[2]);
      if (key === 'tests') summaryCounts.tests = count;
      if (key === 'pass') summaryCounts.pass = count;
      if (key === 'fail') summaryCounts.fail = count;
      summary = summary ?? line.trim();
      return true;
    }
    const jest = /^Tests:[ \t]+(.+)$/.exec(line.trim());
    if (jest) {
      const failed = /(\d+)\s+failed/.exec(jest[1]);
      const passed = /(\d+)\s+passed/.exec(jest[1]);
      if (failed) summaryCounts.fail = Number(failed[1]);
      if (passed) summaryCounts.pass = Number(passed[1]);
      summary = line.trim();
      return true;
    }
    if (
      /^(?:Test Suites:|Test Files|Ran all test suites|Snapshots:|Time:|Duration\b)/.test(
        line.trim()
      )
    ) {
      return true;
    }
    return false;
  };

  for (let index = 0; index < lines.length; index += 1) {
    if (wrapperFlags[index]) continue;
    const line = lines[index];
    if (!line.trim()) continue;
    if (recordSummary(line)) {
      currentFailed = null;
      continue;
    }
    const fail = FAIL_ROW.exec(line);
    if (fail) {
      const parsed = extractRowDuration(fail[1]);
      const row: TestRow = {
        name: parsed.name,
        status: 'failed',
        ...(parsed.durationMs !== undefined ? { durationMs: parsed.durationMs } : {}),
        details: [],
      };
      rows.push(row);
      currentFailed = row;
      continue;
    }
    const pass = PASS_ROW.exec(line);
    if (pass && !line.trim().startsWith('#')) {
      const parsed = extractRowDuration(pass[1]);
      rows.push({
        name: parsed.name,
        status: 'passed',
        ...(parsed.durationMs !== undefined ? { durationMs: parsed.durationMs } : {}),
        details: [],
      });
      currentFailed = null;
      continue;
    }
    if (currentFailed && (/^\s+/.test(line) || /^expected:|^received:/i.test(line.trim()))) {
      const trimmed = line.trim();
      currentFailed.details.push(trimmed);
      const expected = /^expected:[ \t]*(.*)$/i.exec(trimmed);
      if (expected) currentFailed.expected = expected[1];
      const received = /^received:[ \t]*(.*)$/i.exec(trimmed);
      if (received) currentFailed.received = received[1];
      continue;
    }
    currentFailed = null;
    if (otherLines.length < 60) otherLines.push(line.trimEnd());
  }

  const rowPassed = rows.filter((row) => row.status === 'passed').length;
  const rowFailed = rows.filter((row) => row.status === 'failed').length;
  const passed = summaryCounts.pass ?? rowPassed;
  const failed = summaryCounts.fail ?? rowFailed;
  return {
    recognized: rows.length > 0 || passed + failed > 0 || summary !== null,
    passed,
    failed,
    rows,
    wrappers,
    summary,
    otherLines,
  };
}

/** Splits one expected/received value into plain and highlighted segments. */
export function testValueSegments(
  text: string
): Array<{ text: string; tone: 'plain' | 'err' | 'ok' }> {
  const out: Array<{ text: string; tone: 'plain' | 'err' | 'ok' }> = [];
  const pattern = /\b(false|true|null|undefined|error|failed)\b/gi;
  let cursor = 0;
  let match: RegExpExecArray | null;
  while ((match = pattern.exec(text)) !== null) {
    if (match.index > cursor) out.push({ text: text.slice(cursor, match.index), tone: 'plain' });
    const word = match[1].toLowerCase();
    const tone = word === 'true' || word === 'ok' ? 'ok' : word === 'false' || word === 'error' || word === 'failed' ? 'err' : 'plain';
    out.push({ text: match[0], tone });
    cursor = match.index + match[0].length;
  }
  if (cursor < text.length) out.push({ text: text.slice(cursor), tone: 'plain' });
  return out;
}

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
  let searches = 0;
  let failed = 0;
  let reads = 0;
  const edited = new Set<string>();
  const wrote = new Set<string>();
  let durationMs = 0;
  for (const step of steps) {
    if (typeof step.durationMs === 'number' && Number.isFinite(step.durationMs) && step.durationMs > 0) {
      durationMs += step.durationMs;
    }
    const parts = normalizeToolVerb(step.label);
    const files = step.files ?? (step.file ? [step.file] : []);
    for (const file of files) {
      if (isNewFileChange(file)) wrote.add(file.path);
      else edited.add(file.path);
    }
    const search = parseSearchRun(step);
    if (parts.verb === 'Shell') {
      commands += 1;
      const shell = parseShellRun(step);
      if (shell?.failed) failed += 1;
    } else if (search) {
      searches += 1;
    } else if (parts.verb === 'Read') {
      reads += 1;
    }
  }
  const group: GroupSummaryPart[] = [];
  if (commands) group.push({ text: `Ran ${commands} command${commands === 1 ? '' : 's'}` });
  if (searches) group.push({ text: `${searches} search${searches === 1 ? '' : 'es'}` });
  if (failed) group.push({ text: `${failed} failed`, tone: 'err' });
  if (reads) group.push({ text: `Read ${reads} file${reads === 1 ? '' : 's'}` });
  if (edited.size) group.push({ text: `Edited ${edited.size} file${edited.size === 1 ? '' : 's'}` });
  if (wrote.size) group.push({ text: `Wrote ${wrote.size} file${wrote.size === 1 ? '' : 's'}` });
  if (!group.length && steps.length) {
    group.push({ text: `${steps.length} step${steps.length === 1 ? '' : 's'}` });
  }
  return {
    text: group.map((part) => part.text).join(' \u00b7 '),
    parts: group,
    durationMs,
  };
}

/** Elapsed label for a live or frozen row; working thoughts keep a timer. */
export function elapsedRowLabel(
  step: Pick<ScopeEventStep, 'durationMs' | 'startedAt' | 'state'>,
  nowMs: number
): string {
  if (step.state === 'working') {
    if (step.startedAt) {
      const elapsed = Math.max(0, nowMs - step.startedAt);
      return formatDuration(elapsed);
    }
    if (typeof step.durationMs === 'number' && step.durationMs > 0) {
      return formatDuration(step.durationMs);
    }
    return '';
  }
  return formatDuration(step.durationMs);
}

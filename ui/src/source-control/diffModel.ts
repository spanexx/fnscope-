/** Pure unified-diff parsing shared by the popover and the Source Control drawer. */

export type DiffRowType = 'add' | 'del' | 'ctx' | 'meta';

/** One rendered diff line with its old/new 1-based source line numbers. */
export interface DiffRow {
  type: DiffRowType;
  oldLine: number | null;
  newLine: number | null;
  text: string;
}

/** One split-view row: a left deletion/context side and a right addition/context side. */
export interface SplitDiffRow {
  left: DiffRow | null;
  right: DiffRow | null;
}

export interface DiffStats {
  added: number;
  removed: number;
  hunks: number;
  rows: DiffRow[];
}

/** Parse a bounded unified diff into rows without trusting header shape. */
export function parseUnifiedDiff(diffText?: string): DiffRow[] {
  if (!diffText) return [];
  const lines = diffText.replace(/\r\n/g, '\n').split('\n');
  if (lines.length && lines[lines.length - 1] === '') lines.pop();
  const rows: DiffRow[] = [];
  let oldLine = 1;
  let newLine = 1;
  for (const line of lines) {
    if (line.startsWith('@@')) {
      const match = /-(\d+)(?:,\d+)?\s+\+(\d+)/.exec(line);
      if (match) {
        oldLine = Number(match[1]);
        newLine = Number(match[2]);
      }
      rows.push({ type: 'meta', oldLine: null, newLine: null, text: line });
      continue;
    }
    if (line === '--- previous' || line === '+++ current') {
      rows.push({ type: 'meta', oldLine: null, newLine: null, text: line });
      continue;
    }
    if (line.startsWith('+')) {
      rows.push({ type: 'add', oldLine: null, newLine: newLine++, text: line.slice(1) });
      continue;
    }
    if (line.startsWith('-')) {
      rows.push({ type: 'del', oldLine: oldLine++, newLine: null, text: line.slice(1) });
      continue;
    }
    const text = line.startsWith(' ') ? line.slice(1) : line;
    rows.push({ type: 'ctx', oldLine: oldLine++, newLine: newLine++, text });
  }
  return rows;
}

/** Counts and rows for one diff; an empty string has zero hunks. */
export function diffStats(diffText?: string): DiffStats {
  const rows = parseUnifiedDiff(diffText);
  let added = 0;
  let removed = 0;
  let hunks = 0;
  for (const row of rows) {
    if (row.type === 'add') added += 1;
    else if (row.type === 'del') removed += 1;
    else if (row.type === 'meta' && row.text.startsWith('@@')) hunks += 1;
  }
  return { added, removed, hunks: hunks || (rows.length ? 1 : 0), rows };
}

/** Pair consecutive removal/addition blocks for the Split view. */
export function buildSplitRows(rows: DiffRow[]): SplitDiffRow[] {
  const out: SplitDiffRow[] = [];
  let index = 0;
  while (index < rows.length) {
    const row = rows[index];
    if (row.type === 'meta') {
      out.push({ left: row, right: null });
      index += 1;
      continue;
    }
    if (row.type === 'ctx') {
      out.push({ left: row, right: row });
      index += 1;
      continue;
    }
    if (row.type === 'del') {
      const dels: DiffRow[] = [];
      while (index < rows.length && rows[index].type === 'del') dels.push(rows[index++]);
      const adds: DiffRow[] = [];
      while (index < rows.length && rows[index].type === 'add') adds.push(rows[index++]);
      const count = Math.max(dels.length, adds.length);
      for (let i = 0; i < count; i += 1) {
        out.push({ left: dels[i] ?? null, right: adds[i] ?? null });
      }
      continue;
    }
    out.push({ left: null, right: row });
    index += 1;
  }
  return out;
}

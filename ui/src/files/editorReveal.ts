/** Pure function-to-line-range rules shared by explorer, editor and sync. */
import type { FnRecord } from '../types/index';

/** One function selected for in-file reveal and highlight. */
export interface EditorReveal {
  fnId: string;
  startLine: number;
  endLine: number;
}

/** Inclusive 1-based line span of one parsed function. */
export interface FunctionLineRange {
  startLine: number;
  endLine: number;
}

/**
 * Derives the function's line span from its declaration line and exact source
 * slice. Older manifests without sourceCode fall back to the last step line.
 */
export function functionLineRange(
  fn: Pick<FnRecord, 'line' | 'sourceCode' | 'steps'>
): FunctionLineRange {
  const rawLine = Math.floor(Number(fn.line));
  const startLine = Number.isFinite(rawLine) && rawLine > 0 ? rawLine : 1;
  const source = typeof fn.sourceCode === 'string' ? fn.sourceCode : '';
  if (source.length > 0) {
    const lines = source.replace(/\r\n/g, '\n').split('\n');
    if (lines.length > 1 && lines[lines.length - 1] === '') lines.pop();
    return { startLine, endLine: startLine + Math.max(0, lines.length - 1) };
  }
  let last = startLine;
  for (const step of fn.steps ?? []) {
    const line = Math.max(Number(step.endLine ?? 0), Number(step.line ?? 0));
    if (Number.isFinite(line) && line > last) last = line;
  }
  return { startLine, endLine: last };
}

/** Builds the reveal payload that scrolls and highlights one function in its file. */
export function revealForFunction(
  fn: Pick<FnRecord, 'id' | 'line' | 'sourceCode' | 'steps'>
): EditorReveal {
  const span = functionLineRange(fn);
  return { fnId: fn.id, ...span };
}

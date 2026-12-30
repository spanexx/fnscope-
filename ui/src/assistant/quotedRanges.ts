/** Pure quoted file-range rules shared by the file editor and both composers. */

/** One selected editor range attached through the shared composer context. */
export interface QuotedFileRange {
  id: string;
  path: string;
  startLine: number;
  endLine: number;
  text: string;
  /** Optional user comment passed with the quoted lines as context. */
  comment?: string;
}

/** Cap on simultaneous quoted ranges, mirroring the explicit context limit. */
export const QUOTED_RANGE_LIMIT = 4;

/** Stable identity for one path/line span; a new selection replaces the old one. */
export function quoteRangeId(path: string, startLine: number, endLine: number): string {
  return `${path}:${startLine}-${endLine}`;
}

/** Normalizes an untrusted range from an event or cross-window message. */
export function normalizeQuotedRange(value: unknown): QuotedFileRange | null {
  if (typeof value !== 'object' || value === null || Array.isArray(value)) return null;
  const record = value as Record<string, unknown>;
  const path = typeof record.path === 'string' ? record.path.trim() : '';
  const text = typeof record.text === 'string' ? record.text : '';
  const startLine = Math.floor(Number(record.startLine));
  const endLine = Math.floor(Number(record.endLine));
  if (!path || !text || !Number.isFinite(startLine) || !Number.isFinite(endLine)) return null;
  const start = Math.max(1, startLine);
  const end = Math.max(start, endLine);
  const id =
    typeof record.id === 'string' && record.id.trim()
      ? record.id.trim()
      : quoteRangeId(path, start, end);
  const comment = typeof record.comment === 'string' ? record.comment.trim().slice(0, 500) : '';
  return {
    id,
    path,
    startLine: start,
    endLine: end,
    text,
    ...(comment ? { comment } : {}),
  };
}

/** Adds or replaces one range while keeping the newest few chips. */
export function mergeQuotedRange(
  existing: readonly QuotedFileRange[],
  next: QuotedFileRange
): QuotedFileRange[] {
  const filtered = existing.filter((entry) => entry.id !== next.id);
  return [...filtered, next].slice(-QUOTED_RANGE_LIMIT);
}

/** Removes one chip by id. */
export function removeQuotedRange(
  existing: readonly QuotedFileRange[],
  id: string
): QuotedFileRange[] {
  return existing.filter((entry) => entry.id !== id);
}

/** Short chip label such as `src/app.ts:9-20`. */
export function quotedRangeLabel(range: QuotedFileRange): string {
  const span =
    range.startLine === range.endLine
      ? `${range.startLine}`
      : `${range.startLine}-${range.endLine}`;
  return `${range.path}:${span}`;
}

/** Serializes attached ranges for the typed `quotedRanges` request field. */
export function toQuotedRanges(ranges: readonly QuotedFileRange[]): QuotedFileRange[] {
  return ranges.map((range) => ({
    id: range.id,
    path: range.path,
    startLine: range.startLine,
    endLine: range.endLine,
    text: range.text,
    ...(range.comment?.trim() ? { comment: range.comment.trim() } : {}),
  }));
}

/** Builds the hidden prompt tail for every attached range; never archived. */
export function quotedRangesPrompt(ranges: readonly QuotedFileRange[]): string {
  if (!ranges.length) return '';
  const blocks = ranges.map((range) => {
    const comment = range.comment?.trim();
    return `${range.path} lines ${range.startLine}-${range.endLine}:${
      comment ? `\nUser comment: ${comment}` : ''
    }\n${range.text}`;
  });
  return ['Quoted file ranges attached by the user:', ...blocks].join('\n\n');
}

/**
 * Builds a quote from one CodeMirror-style selection. Lines are 1-based and a
 * selection ending at the next line's start still belongs to the previous line.
 */
export function quoteRangeFromSelection(
  path: string,
  content: string,
  from: number,
  to: number
): QuotedFileRange | null {
  const start = Math.max(0, Math.min(content.length, Math.floor(from)));
  const end = Math.max(start, Math.min(content.length, Math.floor(to)));
  if (end <= start) return null;
  const lineAt = (offset: number) => {
    let line = 1;
    for (let index = 0; index < offset; index += 1) {
      if (content.charCodeAt(index) === 10) line += 1;
    }
    return line;
  };
  const startLine = lineAt(start);
  const endOffset = content.charCodeAt(end - 1) === 10 ? end - 1 : end;
  const endLine = Math.max(startLine, lineAt(Math.max(start, endOffset)));
  const text = content.slice(start, end);
  return {
    id: quoteRangeId(path, startLine, endLine),
    path,
    startLine,
    endLine,
    text,
  };
}

/**
 * Pure composer rules for the unified drawer card. The context pill must never
 * imply more is sent than the selection, and `@m` always points at the newest
 * archived turn so the reference can never dangle.
 */

/** The only function fields the context pill needs. */
export interface ComposerContextFn {
  name: string;
}

/** One-line context pill; a bare scope is a project conversation, not a function. */
export function composerContextLabel(fn: ComposerContextFn | null): string {
  return fn ? `${fn.name}() \u00b7 selected` : 'Scope \u00b7 project';
}

/** Newest archived seq in the working view, or null before the first save. */
export function latestArchivedSeq(turns: readonly { seq?: number }[]): number | null {
  for (let index = turns.length - 1; index >= 0; index -= 1) {
    const seq = turns[index]?.seq;
    if (typeof seq === 'number' && Number.isFinite(seq) && seq > 0) return seq;
  }
  return null;
}

/** Longest quoted excerpt kept for a reply chip. */
export const REPLY_SNIPPET_CHARS = 140;

/** One-line excerpt of a replied-to message, with a hard character cap. */
export function replySnippet(text: string, limit = REPLY_SNIPPET_CHARS): string {
  const single = text.replace(/\s+/g, ' ').trim();
  if ([...single].length <= limit) return single;
  return `${[...single].slice(0, limit - 1).join('')}\u2026`;
}

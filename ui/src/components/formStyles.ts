/**
 * One class set for every drawer form control.
 *
 * Both inspectors (schema and draft) render the same primitives; keeping the
 * strings in one module is what stops the 28px/32px height drift D-28 records.
 */

/** Base field surface shared by inputs, textareas and selects. */
export const FIELD =
  'w-full rounded-md border border-line bg-bg px-3 font-mono text-[12px] text-ink placeholder:text-faint focus-visible:border-accent/60 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/30';

/** Standard single-line control: 36px tall so every drawer row aligns. */
export const INPUT = `${FIELD} h-9`;

/** Multi-line control; resizing is disabled so the drawer never grows a grip. */
export const TEXTAREA = `${FIELD} resize-none py-2`;

/** Dense secondary input used inside a card (default value, step detail). */
export const SMALL_INPUT = `${FIELD} h-8 px-2.5 text-[11px]`;

/** Uppercase micro-label above a control. */
export const LABEL = 'mb-1.5 block font-mono text-[10px] uppercase tracking-[0.08em] text-faint';

/** Group surface for one field, input or step row. */
export const CARD = 'rounded-lg border border-line bg-surface p-3';

/** Read-only constraint chip. */
export const PILL =
  'inline-flex h-[26px] items-center gap-1 rounded-md border border-line bg-raised px-2 font-mono text-[10px] text-muted';

/** Amber "add a row" affordance in a section header. */
export const ADD =
  'inline-flex items-center gap-1 rounded-md px-2 py-1 font-mono text-[11px] text-accent hover:bg-accent/10';

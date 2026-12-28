/** CodeMirror function-range highlight and scroll helpers for the file editor. */
import { StateEffect, StateField } from '@codemirror/state';
import { Decoration, EditorView, type DecorationSet } from '@codemirror/view';
import type { EditorReveal } from '../files/editorReveal';

/** Sets (or clears) the warm highlighted function line span. */
export const setFunctionHighlight = StateEffect.define<{
  startLine: number;
  endLine: number;
} | null>();

const highlightLine = Decoration.line({ class: 'cm-fn-highlight-line' });

function buildHighlight(
  state: EditorView['state'],
  span: { startLine: number; endLine: number } | null
): DecorationSet {
  if (!span) return Decoration.none;
  const doc = state.doc;
  const start = Math.max(1, Math.min(doc.lines, Math.floor(span.startLine)));
  const end = Math.max(start, Math.min(doc.lines, Math.floor(span.endLine)));
  const ranges = [];
  for (let number = start; number <= end; number += 1) {
    ranges.push(highlightLine.range(doc.line(number).from));
  }
  return Decoration.set(ranges, true);
}

const functionHighlightField = StateField.define<DecorationSet>({
  create: () => Decoration.none,
  update(deco, tr) {
    let next = deco.map(tr.changes);
    for (const effect of tr.effects) {
      if (effect.is(setFunctionHighlight)) {
        next = buildHighlight(tr.state, effect.value);
      }
    }
    return next;
  },
  provide: (field) => EditorView.decorations.from(field),
});

/** Extension that renders the selected function's line span. */
export function functionHighlightExtension() {
  return functionHighlightField;
}

/** Applies the highlight and centers the editor on the first function line. */
export function revealEditorRange(view: EditorView, reveal: EditorReveal | null) {
  if (!reveal) {
    view.dispatch({ effects: setFunctionHighlight.of(null) });
    return;
  }
  const doc = view.state.doc;
  const start = Math.max(1, Math.min(doc.lines, reveal.startLine));
  const end = Math.max(start, Math.min(doc.lines, reveal.endLine));
  view.dispatch({
    effects: [
      setFunctionHighlight.of({ startLine: start, endLine: end }),
      EditorView.scrollIntoView(doc.line(start).from, { y: 'center' }),
    ],
  });
}

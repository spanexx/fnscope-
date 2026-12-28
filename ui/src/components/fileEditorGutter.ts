/**
 * Combined line-number + fold gutter. Fold chevrons share the exact line
 * number slot and only reveal on gutter hover, so nothing shifts horizontally.
 */
import { RangeSet, RangeSetBuilder } from '@codemirror/state';
import {
  EditorView,
  GutterMarker,
  ViewPlugin,
  gutter,
  type ViewUpdate,
} from '@codemirror/view';
import {
  codeFolding,
  foldEffect,
  foldState,
  foldable,
  foldedRanges,
  language,
  syntaxTree,
  unfoldEffect,
} from '@codemirror/language';

type FoldState = 'open' | 'closed' | null;

interface FoldedSpan {
  from: number;
  to: number;
}

function findFold(view: EditorView, from: number, to: number): FoldedSpan | null {
  let found: FoldedSpan | null = null;
  foldedRanges(view.state).between(from, to, (start, end) => {
    if (!found || start < found.from) found = { from: start, to: end };
  });
  return found;
}

class LineNumberFoldMarker extends GutterMarker {
  constructor(
    readonly number: number,
    readonly fold: FoldState
  ) {
    super();
  }

  eq(other: GutterMarker): boolean {
    return (
      other instanceof LineNumberFoldMarker &&
      other.number === this.number &&
      other.fold === this.fold
    );
  }

  get elementClass(): string {
    if (this.fold === 'closed') return 'cm-fn-folded';
    if (this.fold === 'open') return 'cm-fn-foldable';
    return '';
  }

  toDOM(): Node {
    const wrap = document.createElement('span');
    wrap.className = 'cm-fn-line-marker';
    const number = document.createElement('span');
    number.className = 'cm-fn-line-number';
    number.textContent = String(this.number);
    const arrow = document.createElement('span');
    arrow.className = 'cm-fn-fold-arrow';
    arrow.setAttribute('aria-hidden', 'true');
    arrow.textContent = this.fold === 'closed' ? '\u25B8' : '\u25BE';
    wrap.append(number, arrow);
    return wrap;
  }
}

const markerPlugin = ViewPlugin.fromClass(
  class {
    markers: RangeSet<GutterMarker>;

    constructor(view: EditorView) {
      this.markers = this.build(view);
    }

    update(update: ViewUpdate) {
      if (
        update.docChanged ||
        update.viewportChanged ||
        update.geometryChanged ||
        update.startState.facet(language) !== update.state.facet(language) ||
        update.startState.field(foldState, false) !== update.state.field(foldState, false) ||
        syntaxTree(update.startState) !== syntaxTree(update.state)
      ) {
        this.markers = this.build(update.view);
      }
    }

    private build(view: EditorView): RangeSet<GutterMarker> {
      const builder = new RangeSetBuilder<GutterMarker>();
      for (const line of view.viewportLineBlocks) {
        const number = view.state.doc.lineAt(line.from).number;
        const folded = findFold(view, line.from, line.to);
        const fold: FoldState = folded
          ? 'closed'
          : foldable(view.state, line.from, line.to)
            ? 'open'
            : null;
        builder.add(line.from, line.from, new LineNumberFoldMarker(number, fold));
      }
      return builder.finish();
    }
  }
);

function spacerFor(lines: number): LineNumberFoldMarker {
  const digits = Math.max(1, String(Math.max(1, lines)).length);
  return new LineNumberFoldMarker(10 ** digits - 1, null);
}

/** Line numbers with in-place hover fold arrows and no extra gutter width. */
export function fileNumberFoldGutter() {
  return [
    markerPlugin,
    gutter({
      class: 'cm-fn-line-gutter',
      markers(view) {
        return view.plugin(markerPlugin)?.markers ?? RangeSet.empty;
      },
      initialSpacer(view) {
        return spacerFor(view.state.doc.lines);
      },
      updateSpacer(spacer, update) {
        const expected = spacerFor(update.view.state.doc.lines);
        return expected.number === (spacer as LineNumberFoldMarker).number
          ? spacer
          : expected;
      },
      domEventHandlers: {
        click(view, line) {
          const folded = findFold(view, line.from, line.to);
          if (folded) {
            view.dispatch({ effects: unfoldEffect.of(folded) });
            return true;
          }
          const range = foldable(view.state, line.from, line.to);
          if (range) {
            view.dispatch({ effects: foldEffect.of(range) });
            return true;
          }
          return false;
        },
      },
    }),
    codeFolding(),
  ];
}

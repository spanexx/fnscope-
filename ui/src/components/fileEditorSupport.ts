/** CodeMirror 6 language selection, theme and keymaps for the file editor. */
import { EditorState, type Extension } from '@codemirror/state';
import {
  EditorView,
  crosshairCursor,
  drawSelection,
  dropCursor,
  highlightActiveLine,
  highlightActiveLineGutter,
  highlightSpecialChars,
  keymap,
  lineNumbers,
  rectangularSelection,
} from '@codemirror/view';
import {
  defaultKeymap,
  history,
  historyKeymap,
  indentWithTab,
} from '@codemirror/commands';
import {
  HighlightStyle,
  bracketMatching,
  foldGutter,
  foldKeymap,
  indentOnInput,
  syntaxHighlighting,
} from '@codemirror/language';
import { search, searchKeymap } from '@codemirror/search';
import { javascript } from '@codemirror/lang-javascript';
import { python } from '@codemirror/lang-python';
import { rust } from '@codemirror/lang-rust';
import { go } from '@codemirror/lang-go';
import { json } from '@codemirror/lang-json';
import { markdown } from '@codemirror/lang-markdown';
import { css } from '@codemirror/lang-css';
import { html } from '@codemirror/lang-html';
import { sql } from '@codemirror/lang-sql';
import { tags as t } from '@lezer/highlight';

/** CodeMirror theme bound to fnscope's Paper/Graphite CSS palette tokens. */
export const fileEditorTheme = EditorView.theme({
  '&': {
    height: '100%',
    backgroundColor: 'rgb(var(--bg))',
    color: 'rgb(var(--ink))',
    fontSize: '12.5px',
  },
  '.cm-scroller': {
    overflow: 'auto',
    fontFamily: 'var(--font-mono)',
    lineHeight: '1.55',
  },
  '.cm-content': {
    caretColor: 'rgb(var(--accent))',
    padding: '8px 0',
  },
  '.cm-line': {
    padding: '0 10px',
  },
  '.cm-gutters': {
    backgroundColor: 'rgb(var(--surface))',
    color: 'rgb(var(--faint))',
    borderRight: '1px solid rgb(var(--line))',
    fontFamily: 'var(--font-mono)',
  },
  '.cm-activeLineGutter': {
    backgroundColor: 'rgb(var(--raised))',
    color: 'rgb(var(--ink))',
  },
  '.cm-activeLine': {
    backgroundColor: 'rgb(var(--raised) / 0.55)',
  },
  '.cm-selectionBackground, &.cm-focused .cm-selectionBackground, ::selection': {
    backgroundColor: 'rgb(var(--accent) / 0.18)',
  },
  '.cm-cursor, .cm-dropCursor': {
    borderLeftColor: 'rgb(var(--accent))',
  },
  '&.cm-focused .cm-matchingBracket': {
    backgroundColor: 'rgb(var(--accent) / 0.18)',
    outline: '1px solid rgb(var(--accent) / 0.45)',
  },
  '.cm-searchMatch': {
    backgroundColor: 'rgb(var(--warn) / 0.25)',
    outline: '1px solid rgb(var(--warn) / 0.5)',
  },
  '.cm-searchMatch.cm-searchMatch-selected': {
    backgroundColor: 'rgb(var(--accent) / 0.25)',
  },
  '.cm-panels': {
    backgroundColor: 'rgb(var(--panel))',
    color: 'rgb(var(--ink))',
    borderColor: 'rgb(var(--line))',
  },
  '.cm-panel.cm-search': {
    padding: '6px 8px',
    fontFamily: 'var(--font-mono)',
    fontSize: '11.5px',
  },
  '.cm-textfield': {
    backgroundColor: 'rgb(var(--panel))',
    color: 'rgb(var(--ink))',
    border: '1px solid rgb(var(--line))',
    borderRadius: '4px',
  },
  '.cm-button': {
    backgroundColor: 'rgb(var(--raised))',
    backgroundImage: 'none',
    color: 'rgb(var(--ink))',
    border: '1px solid rgb(var(--line))',
    borderRadius: '4px',
  },
  '.cm-foldGutter .cm-gutterElement': {
    color: 'rgb(var(--faint))',
  },
});

/** Syntax palette reusing the app's semantic tokens in both themes. */
export const fileEditorHighlightStyle = HighlightStyle.define([
  {
    tag: [t.keyword, t.modifier, t.operatorKeyword, t.controlKeyword, t.definitionKeyword, t.moduleKeyword],
    color: 'rgb(var(--accent))',
  },
  { tag: [t.bool, t.null, t.atom], color: 'rgb(var(--accent))' },
  { tag: [t.string, t.special(t.string), t.regexp, t.escape], color: 'rgb(var(--ok))' },
  { tag: [t.comment, t.lineComment, t.blockComment, t.docComment], color: 'rgb(var(--faint))', fontStyle: 'italic' },
  { tag: [t.number, t.integer, t.float], color: 'rgb(var(--info))' },
  { tag: [t.function(t.variableName), t.function(t.propertyName), t.definition(t.function(t.variableName))], color: 'rgb(var(--info))' },
  { tag: [t.typeName, t.className, t.namespace, t.definition(t.typeName)], color: 'rgb(var(--warn))' },
  { tag: [t.propertyName, t.attributeName], color: 'rgb(var(--muted))' },
  { tag: [t.tagName], color: 'rgb(var(--accent))' },
  { tag: [t.heading], color: 'rgb(var(--accent))', fontWeight: '600' },
  { tag: [t.emphasis], fontStyle: 'italic' },
  { tag: [t.strong], fontWeight: '600' },
  { tag: [t.link], color: 'rgb(var(--info))', textDecoration: 'underline' },
]);

/** Picks the installed language parser for a file path; unknown extensions stay plain. */
export function languageExtensionForPath(path: string): Extension {
  const clean = String(path || '').toLowerCase();
  const dot = clean.lastIndexOf('.');
  const ext = dot >= 0 ? clean.slice(dot + 1) : '';
  switch (ext) {
    case 'ts':
    case 'tsx':
      return javascript({ jsx: true, typescript: true });
    case 'js':
    case 'jsx':
    case 'mjs':
    case 'cjs':
      return javascript({ jsx: ext === 'jsx', typescript: false });
    case 'py':
      return python();
    case 'rs':
      return rust();
    case 'go':
      return go();
    case 'json':
      return json();
    case 'md':
    case 'markdown':
      return markdown();
    case 'css':
      return css();
    case 'html':
    case 'htm':
      return html();
    case 'sql':
      return sql();
    default:
      return [];
  }
}

/** Builds the shared editor extensions with a file-scoped Mod-s save binding. */
export function fileEditorExtensions(path: string, onSave: () => void): Extension[] {
  return [
    lineNumbers(),
    highlightActiveLineGutter(),
    highlightActiveLine(),
    highlightSpecialChars(),
    drawSelection(),
    dropCursor(),
    rectangularSelection(),
    crosshairCursor(),
    history(),
    foldGutter(),
    indentOnInput(),
    bracketMatching(),
    search({ top: true }),
    syntaxHighlighting(fileEditorHighlightStyle),
    languageExtensionForPath(path),
    EditorState.tabSize.of(2),
    EditorView.lineWrapping,
    keymap.of([
      { key: 'Mod-s', run: () => { onSave(); return true; } },
      ...searchKeymap,
      ...historyKeymap,
      ...foldKeymap,
      ...defaultKeymap,
      indentWithTab,
    ]),
    fileEditorTheme,
  ];
}

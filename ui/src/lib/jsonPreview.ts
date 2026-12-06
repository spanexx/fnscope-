/**
 * JSON preview helpers copied from the flashcards mode editor: one escaped,
 * syntax-coloured string for a read-only pane, plus a short shape summary.
 */

const ENTITIES: Record<string, string> = {
  '&': '&amp;',
  '<': '&lt;',
  '>': '&gt;',
  // Quotes stay literal: the highlighter matches on them and they are safe in
  // text content. Only markup-significant characters are escaped.
  "'": '&#39;',
};

/** Escape one JSON string before it is handed to dangerouslySetInnerHTML. */
export function escapeHtml(text: unknown): string {
  return String(text).replace(/[&<>"']/g, (char) => ENTITIES[char] ?? char);
}

/**
 * Colour a pretty JSON string. The preview pane mirrors the text; it never
 * edits it, so a simple token pass is enough and avoids a parser dependency.
 */
export function highlightJson(json: string): string {
  return escapeHtml(json).replace(
    /("(?:\\.|[^"\\])*")(\s*:)?|(\b(?:true|false|null)\b)|(-?\d+(?:\.\d+)?(?:[eE][+-]?\d+)?)/g,
    (match, str: string | undefined, colon: string | undefined, bool: string | undefined) => {
      let cls = 'json-num';
      if (str) cls = colon ? 'json-key' : 'json-string';
      if (bool) cls = bool === 'null' ? 'json-null' : 'json-bool';
      return `<span class="${cls}">${match}</span>`;
    }
  );
}

/** Pretty JSON that never throws on a cyclic or unserializable value. */
export function prettyJson(value: unknown, fallback = ''): string {
  try {
    const text = JSON.stringify(value, null, 2);
    return text === undefined ? fallback : text;
  } catch {
    return fallback;
  }
}

/** A one-line count for the preview header. */
export function jsonSummary(value: unknown): string {
  if (value === undefined) return 'empty';
  if (value === null) return 'null';
  if (Array.isArray(value)) {
    const count = value.length;
    return `array \u00b7 ${count} item${count === 1 ? '' : 's'}`;
  }
  if (typeof value === 'object') {
    const count = Object.keys(value as Record<string, unknown>).length;
    return `object \u00b7 ${count} key${count === 1 ? '' : 's'}`;
  }
  if (typeof value === 'string') {
    return `string \u00b7 ${value.length} char${value.length === 1 ? '' : 's'}`;
  }
  if (typeof value === 'number') return 'number';
  if (typeof value === 'boolean') return 'boolean';
  return typeof value;
}

/** Parse text for a summary; invalid text is reported, never disguised. */
export function parseJsonText(
  text: string
): { ok: true; value: unknown } | { ok: false; message: string } {
  try {
    return { ok: true, value: JSON.parse(text) };
  } catch (error) {
    return { ok: false, message: error instanceof Error ? error.message : String(error) };
  }
}

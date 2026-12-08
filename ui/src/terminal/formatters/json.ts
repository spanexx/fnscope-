/** JSON / NDJSON output becomes the app's read-only JSON block. */
import type { TerminalDocument, TerminalFormatter } from '../document';

function parseJson(text: string): TerminalDocument | null {
  const trimmed = text.trim();
  if (!trimmed) return null;
  try {
    return { version: 1, blocks: [{ kind: 'json', value: JSON.parse(trimmed), label: 'JSON' }] };
  } catch {
    // Fall through to NDJSON.
  }
  const lines = trimmed.split('\n').filter((line) => line.trim());
  if (lines.length < 2) return null;
  const values: unknown[] = [];
  for (const line of lines) {
    try {
      values.push(JSON.parse(line));
    } catch {
      return null;
    }
  }
  return { version: 1, blocks: [{ kind: 'json', value: values, label: `NDJSON \u00b7 ${values.length} records` }] };
}

export const jsonFormatter: TerminalFormatter = {
  id: 'json',
  priority: 90,
  match: (output) => {
    const trimmed = output.trimStart();
    return trimmed.startsWith('{') || trimmed.startsWith('[') || trimmed.split('\n')[0]?.trimStart().startsWith('{');
  },
  parse: (output) => parseJson(output),
};

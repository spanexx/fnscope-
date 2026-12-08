/**
 * Canonical terminal document.
 *
 * Formatters turn a tool's raw text into this small, versioned model; one
 * renderer turns the model into the app's visual language. No block carries
 * HTML, so a future adapter cannot inject markup.
 */

/** Semantic colour of a text/cell/callout. */
export type TerminalTone = 'default' | 'muted' | 'ok' | 'warn' | 'err' | 'accent';

/** Column metadata for a parsed table. */
export interface TableColumn {
  label: string;
  align?: 'left' | 'right' | 'center';
  kind?: 'text' | 'name' | 'size' | 'date' | 'mode';
}

/** One key/value pair. */
export interface KeyValueEntry {
  key: string;
  value: string;
  tone?: TerminalTone;
}

/** One metric card. */
export interface MetricItem {
  label: string;
  value: string;
  tone?: TerminalTone;
}

/** One row in a tree block. */
export interface TreeItem {
  depth: number;
  name: string;
  kind: 'dir' | 'file' | 'link' | 'other';
  meta?: string;
}

/** One diff line. */
export interface DiffLine {
  kind: 'add' | 'del' | 'context' | 'hunk' | 'meta';
  text: string;
}

/** Every block the renderer understands. */
export type TerminalBlock =
  | { kind: 'heading'; text: string; level?: 1 | 2 | 3 }
  | { kind: 'text'; text: string; tone?: TerminalTone }
  | { kind: 'code'; text: string; language?: string; tone?: TerminalTone }
  | {
      kind: 'table';
      columns: TableColumn[];
      rows: string[][];
      rowKinds?: Array<'dir' | 'file' | 'link' | 'other'>;
      caption?: string;
    }
  | { kind: 'keyValue'; entries: KeyValueEntry[]; title?: string }
  | { kind: 'list'; items: Array<{ text: string; tone?: TerminalTone }>; title?: string }
  | { kind: 'tree'; items: TreeItem[]; title?: string }
  | { kind: 'json'; value: unknown; label?: string }
  | { kind: 'callout'; tone: 'info' | 'ok' | 'warn' | 'err'; title?: string; text: string }
  | { kind: 'metrics'; items: MetricItem[]; title?: string }
  | { kind: 'diff'; lines: DiffLine[] }
  | { kind: 'raw'; text: string };

/** A formatted command output, safe to cap and render. */
export interface TerminalDocument {
  version: 1;
  blocks: TerminalBlock[];
  truncated?: boolean;
}

/** Command metadata available to a formatter. */
export interface FormatterContext {
  command: string;
  cwd: string | null;
  exitCode: number;
}

/** One entry in the ordered formatter registry. */
export interface TerminalFormatter {
  id: string;
  priority: number;
  match: (output: string, context: FormatterContext) => boolean;
  parse: (output: string, context: FormatterContext) => TerminalDocument | null;
}

/** Hard ceilings shared by every formatter. */
export const MAX_DOCUMENT_BLOCKS = 240;
/** Keeps one command's formatted output bounded in the webview. */
export const MAX_DOCUMENT_CHARS = 120_000;

/** An empty document; formatters always return at least one block. */
export function emptyDocument(): TerminalDocument {
  return { version: 1, blocks: [] };
}

/** Plain text length used by the cap; JSON is stringified for the estimate. */
function blockLength(block: TerminalBlock): number {
  switch (block.kind) {
    case 'heading':
    case 'text':
    case 'code':
    case 'raw':
      return block.text.length;
    case 'table':
      return block.columns.length * 8 + block.rows.reduce((sum, row) => sum + row.join('').length, 0);
    case 'keyValue':
      return block.entries.reduce((sum, entry) => sum + entry.key.length + entry.value.length, 0);
    case 'list':
      return block.items.reduce((sum, item) => sum + item.text.length, 0);
    case 'tree':
      return block.items.reduce((sum, item) => sum + item.name.length + (item.meta?.length ?? 0), 0);
    case 'json':
      try {
        return JSON.stringify(block.value).length;
      } catch {
        return 32;
      }
    case 'callout':
      return (block.title?.length ?? 0) + block.text.length;
    case 'metrics':
      return block.items.reduce((sum, item) => sum + item.label.length + item.value.length, 0);
    case 'diff':
      return block.lines.reduce((sum, line) => sum + line.text.length, 0);
    default:
      return 0;
  }
}

/** Clamp a document to the shared block/character ceilings. */
export function clampDocument(document: TerminalDocument): TerminalDocument {
  let chars = 0;
  const blocks: TerminalBlock[] = [];
  let truncated = document.truncated === true;
  for (const block of document.blocks) {
    if (blocks.length >= MAX_DOCUMENT_BLOCKS) {
      truncated = true;
      break;
    }
    const length = blockLength(block);
    if (chars + length > MAX_DOCUMENT_CHARS) {
      truncated = true;
      if (block.kind === 'text' || block.kind === 'code' || block.kind === 'raw') {
        const remaining = Math.max(0, MAX_DOCUMENT_CHARS - chars);
        if (remaining > 0) {
          blocks.push({ kind: 'text', text: block.text.slice(0, remaining), tone: 'muted' });
        }
      }
      break;
    }
    blocks.push(block);
    chars += length;
  }
  return { version: 1, blocks, truncated };
}

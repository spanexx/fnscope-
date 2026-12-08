/** Generic aligned-column table detection for tools without a dedicated adapter. */
import type { TableColumn, TerminalDocument, TerminalFormatter } from '../document';

function isSeparator(line: string): boolean {
  return /^[-\s=]+$/.test(line.trim()) && (line.match(/-/g)?.length ?? 0) >= 3;
}

export const tableFormatter: TerminalFormatter = {
  id: 'table',
  priority: 60,
  match: (output) => {
    const lines = output.split('\n');
    for (let index = 0; index < lines.length - 1; index += 1) {
      if (isSeparator(lines[index + 1]) && lines[index].trim().split(/\s{2,}/).length >= 2) {
        return true;
      }
    }
    return false;
  },
  parse: (output) => {
    const lines = output.split('\n');
    for (let index = 0; index < lines.length - 1; index += 1) {
      const header = lines[index].trim();
      if (!header || !isSeparator(lines[index + 1])) continue;
      const labels = header.split(/\s{2,}/).filter(Boolean);
      if (labels.length < 2) continue;
      const rows: string[][] = [];
      for (let rowIndex = index + 2; rowIndex < lines.length; rowIndex += 1) {
        const line = lines[rowIndex];
        if (!line.trim()) break;
        const cells = line.trim().split(/\s{2,}/);
        if (cells.length < 2) break;
        rows.push(labels.map((_, cellIndex) => cells[cellIndex] ?? ''));
      }
      if (!rows.length) continue;
      const numeric = labels.map((_, cellIndex) =>
        rows.every((row) => /^[\d.,%+-]+$/.test(row[cellIndex] ?? ''))
      );
      const columns: TableColumn[] = labels.map((label, cellIndex) => ({
        label,
        align: numeric[cellIndex] ? 'right' : 'left',
      }));
      const blocks: TerminalDocument['blocks'] = [{ kind: 'table', columns, rows }];
      const tail = lines.slice(index + 2 + rows.length).join('\n').trim();
      if (tail) blocks.push({ kind: 'text', text: tail, tone: 'muted' });
      return { version: 1, blocks };
    }
    return null;
  },
};

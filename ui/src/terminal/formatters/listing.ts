/**
 * Directory listings.
 *
 * PowerShell's `Mode / LastWriteTime / Length / Name` table and Unix `ls -l`
 * both become the same name/size/date table with folder/file row markers.
 */
import type { TerminalBlock, TerminalDocument, TerminalFormatter } from '../document';

function splitColumns(line: string): string[] {
  return line.trim().split(/\s{2,}/);
}

function kindOfMode(mode: string): 'dir' | 'file' | 'link' | 'other' {
  if (mode.startsWith('d')) return 'dir';
  if (mode.startsWith('l')) return 'link';
  if (mode.startsWith('-')) return 'file';
  return 'other';
}

function parsePowerShell(lines: string[]): TerminalDocument | null {
  const directory = lines.map((line) => line.match(/^Directory:[ \t]*(.+)$/)).find(Boolean)?.[1] ?? null;
  const headerIndex = lines.findIndex((line) => /^Mode\s+LastWriteTime\s+(Length\s+)?Name\s*$/i.test(line.trim()));
  if (headerIndex < 0) return null;
  const separator = lines[headerIndex + 1]?.trim() ?? '';
  if (!/^[-\s]+$/.test(separator) || !separator.includes('-')) return null;

  const rows: string[][] = [];
  const rowKinds: Array<'dir' | 'file' | 'link' | 'other'> = [];
  for (let index = headerIndex + 2; index < lines.length; index += 1) {
    const line = lines[index];
    if (!line.trim()) break;
    const match = line
      .trim()
      .match(
        /^(\S+)\s+(\d{1,4}[\/.\-]\d{1,2}[\/.\-]\d{1,4})\s+(\d{1,2}:\d{2}(?::\d{2})?\s*(?:AM|PM)?)\s+(\d+)?\s*(.+)$/i
      );
    let mode: string;
    let modified: string;
    let size: string;
    let name: string;
    if (match) {
      mode = match[1];
      modified = `${match[2]} ${match[3]}`;
      size = match[4] ?? '';
      name = match[5];
    } else {
      const parts = splitColumns(line);
      if (parts.length < 3) break;
      mode = parts[0];
      modified = parts[1] ?? '';
      size = parts.length >= 4 ? parts[2] : '';
      name = parts.slice(3).join('  ') || parts[parts.length - 1];
    }
    rows.push([name, modified, size, mode]);
    rowKinds.push(kindOfMode(mode));
  }
  if (!rows.length) return null;
  const blocks: TerminalBlock[] = [
    {
      kind: 'table',
      caption: directory ?? undefined,
      columns: [
        { label: 'Name', kind: 'name' },
        { label: 'Modified', kind: 'date' },
        { label: 'Size', kind: 'size', align: 'right' },
        { label: 'Mode', kind: 'mode' },
      ],
      rows,
      rowKinds,
    },
  ];
  return { version: 1, blocks };
}

function parseUnix(lines: string[]): TerminalDocument | null {
  const pattern =
    /^([bcdlps-][rwxStTs-]{9})\s+\d+\s+\S+\s+\S+\s+(\d+)\s+([A-Z][a-z]{2}\s+\d{1,2}\s+[\d:]{4,5})\s+(.+)$/;
  const rows: string[][] = [];
  const rowKinds: Array<'dir' | 'file' | 'link' | 'other'> = [];
  let caption: string | undefined;
  for (const line of lines) {
    if (/^total\s+\d+/i.test(line.trim())) {
      caption = line.trim();
      continue;
    }
    const match = line.match(pattern);
    if (!match) continue;
    const [, mode, size, modified, name] = match;
    rows.push([name, modified, size, mode]);
    rowKinds.push(kindOfMode(mode));
  }
  if (!rows.length) return null;
  return {
    version: 1,
    blocks: [
      {
        kind: 'table',
        caption,
        columns: [
          { label: 'Name', kind: 'name' },
          { label: 'Modified', kind: 'date' },
          { label: 'Size', kind: 'size', align: 'right' },
          { label: 'Mode', kind: 'mode' },
        ],
        rows,
        rowKinds,
      },
    ],
  };
}

function parseNames(lines: string[]): TerminalDocument | null {
  const items = lines
    .filter((line) => line.trim() && !/^total\s+\d+/i.test(line.trim()))
    .flatMap((line) => splitColumns(line).filter(Boolean))
    .map((name) => ({ depth: 0, name, kind: name.endsWith('/') ? ('dir' as const) : ('file' as const) }));
  if (!items.length || items.length > 400) return null;
  return { version: 1, blocks: [{ kind: 'tree', items }] };
}

function isListingCommand(command: string): boolean {
  return /^(ls|dir|get-childitem|gci)(\s|$)/i.test(command.trim());
}

export const listingFormatter: TerminalFormatter = {
  id: 'listing',
  priority: 70,
  match: (output, context) =>
    isListingCommand(context.command) ||
    /^Directory:/m.test(output) ||
    /^Mode\s+LastWriteTime\s+/m.test(output),
  parse: (output) => {
    const lines = output.split('\n');
    return parsePowerShell(lines) ?? parseUnix(lines) ?? parseNames(lines);
  },
};

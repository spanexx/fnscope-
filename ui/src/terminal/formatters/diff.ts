/** Unified diff output gets its own line-coloured block. */
import type { DiffLine, TerminalDocument, TerminalFormatter } from '../document';

function looksLikeDiff(output: string): boolean {
  const lines = output.split('\n');
  return lines.some((line) => line.startsWith('diff --git') || line.startsWith('@@')) ||
    (lines.some((line) => line.startsWith('--- ')) && lines.some((line) => line.startsWith('+++ ')));
}

function classify(line: string): DiffLine['kind'] {
  if (line.startsWith('diff --git') || line.startsWith('index ') || line.startsWith('--- ') || line.startsWith('+++ ')) {
    return 'meta';
  }
  if (line.startsWith('@@')) return 'hunk';
  if (line.startsWith('+')) return 'add';
  if (line.startsWith('-')) return 'del';
  return 'context';
}

export const diffFormatter: TerminalFormatter = {
  id: 'diff',
  priority: 80,
  match: (output) => looksLikeDiff(output),
  parse: (output) => ({
    version: 1,
    blocks: [
      {
        kind: 'diff',
        lines: output.split('\n').map((line) => ({ kind: classify(line), text: line })),
      },
    ],
  }),
};

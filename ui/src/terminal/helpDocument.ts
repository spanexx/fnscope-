import type { TerminalDocument } from './document';

/** Built-in `help` output kept separate so Terminal.tsx stays under its line cap. */
export const HELP_DOCUMENT: TerminalDocument = {
  version: 1,
  blocks: [
    {
      kind: 'keyValue',
      title: 'Shortcuts',
      entries: [
        { key: 'Ctrl+J', value: 'Toggle this terminal' },
        { key: 'Ctrl+L', value: 'Clear the log (same as clear / cls)' },
        { key: 'Tab', value: 'Complete the highlighted suggestion' },
        { key: 'Enter', value: 'Run exactly what you typed' },
        { key: 'Up / Down', value: 'Move through suggestions, then history' },
        { key: 'Maximize', value: 'Expand the terminal to the workspace view' },
      ],
    },
    {
      kind: 'list',
      title: 'Built-in commands',
      items: [
        { text: 'clear / cls — clear the log' },
        { text: 'help — show this panel' },
      ],
    },
    {
      kind: 'text',
      text: 'Everything else runs through the platform shell in the active workspace. Output is parsed into readable blocks; Raw shows the exact text.',
      tone: 'muted',
    },
  ],
};

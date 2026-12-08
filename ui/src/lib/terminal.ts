/**
 * Terminal helpers shared by the panel and the Node tests.
 *
 * Commands are executed by the Tauri backend; these functions only tokenize a
 * line, recognise an fnscope scan/open and shorten the prompt path.
 */

/** Split a shell line while keeping quoted arguments together. */
export function tokenizeCommand(command: string): string[] {
  const tokens: string[] = [];
  let current = '';
  let quote: '"' | "'" | null = null;
  for (const character of command) {
    if (quote) {
      if (character === quote) quote = null;
      else current += character;
    } else if (character === '"' || character === "'") {
      quote = character;
    } else if (/\s/.test(character)) {
      if (current) {
        tokens.push(current);
        current = '';
      }
    } else {
      current += character;
    }
  }
  if (current) tokens.push(current);
  return tokens;
}

/**
 * True when the line invokes `fnscope scan` or `fnscope open` (path or exe).
 * The backend remains the authority; this drives the UI's refresh hint.
 */
export function isWorkspaceCommand(command: string): boolean {
  const tokens = tokenizeCommand(command);
  const first = tokens[0]?.split(/[\\/]/).pop()?.replace(/\.exe$/i, '');
  if (first?.toLowerCase() !== 'fnscope') return false;
  return tokens.slice(1).some((token) => token === 'scan' || token === 'open');
}

/** Last two path segments, keeping a drive or root marker readable. */
export function shortCwd(cwd: string): string {
  const normalized = cwd.replace(/\\/g, '/').replace(/\/+$/, '');
  if (!normalized) return '/';
  const parts = normalized.split('/').filter(Boolean);
  if (parts.length <= 2) return normalized.startsWith('/') ? `/${parts.join('/')}` : parts.join('/');
  return `…/${parts.slice(-2).join('/')}`;
}

/** Prompt prefix shown before the input. */
export function promptFor(cwd: string | null): string {
  return `${cwd ? shortCwd(cwd) : 'workspace'} $`;
}

/**
 * Rank command completions: recent history first, then the starter list.
 * An exact match is omitted because Enter should run it, not suggest it.
 */
export function suggestCommands(
  value: string,
  history: string[],
  commands: readonly string[],
  limit = 8
): string[] {
  const query = value.trim().toLowerCase();
  if (!query) return [];
  return [...new Set([...history.slice().reverse(), ...commands])]
    .filter((command) => {
      const lower = command.toLowerCase();
      return lower.startsWith(query) && lower !== query;
    })
    .slice(0, limit);
}

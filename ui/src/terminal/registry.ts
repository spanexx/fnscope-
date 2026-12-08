/**
 * Ordered terminal formatter registry.
 *
 * A dedicated tool adapter wins over generic structured sniffers, which win over
 * the plain-text fallback. Adding a tool means adding one adapter here; the
 * renderer never changes.
 */
import { clampDocument, type FormatterContext, type TerminalDocument, type TerminalFormatter } from './document';
import { diffFormatter } from './formatters/diff';
import { fnscopeFormatter } from './formatters/fnscope';
import { genericFormatter } from './formatters/generic';
import { jsonFormatter } from './formatters/json';
import { listingFormatter } from './formatters/listing';
import { tableFormatter } from './formatters/table';
import { testsFormatter } from './formatters/tests';

const FORMATTERS: TerminalFormatter[] = [
  fnscopeFormatter,
  jsonFormatter,
  diffFormatter,
  listingFormatter,
  tableFormatter,
  testsFormatter,
  genericFormatter,
].sort((left, right) => right.priority - left.priority);

/** Remove ANSI CSI/OSC sequences so formatters see plain text. */
export function stripAnsi(text: string): string {
  return text
    .replace(/\u001b\][^\u0007]*(?:\u0007|\u001b\\)/g, '')
    .replace(/\u001b\[[0-?]*[ -/]*[@-~]/g, '');
}

/** Normalize line endings and terminal carriage returns. */
export function normalizeOutput(text: string): string {
  return stripAnsi(text).replace(/\r\n/g, '\n').replace(/\r/g, '\n');
}

/**
 * Format one command's captured output. An empty result is still a document so
 * the UI never has to special-case a missing body.
 */
export function formatTerminalOutput(
  raw: string,
  context: FormatterContext
): TerminalDocument {
  const clean = normalizeOutput(raw);
  if (!clean.trim()) {
    return {
      version: 1,
      blocks: [
        {
          kind: 'text',
          text:
            context.exitCode === 0
              ? 'Command finished with no output.'
              : `Command exited with code ${context.exitCode}.`,
          tone: context.exitCode === 0 ? 'muted' : 'err',
        },
      ],
    };
  }

  for (const formatter of FORMATTERS) {
    if (!formatter.match(clean, context)) continue;
    const document = formatter.parse(clean, context);
    if (document && document.blocks.length) return clampDocument(document);
  }

  return clampDocument({ version: 1, blocks: [{ kind: 'raw', text: clean }] });
}

/** The ordered ids, used by tests and future settings. */
export function formatterIds(): string[] {
  return FORMATTERS.map((formatter) => formatter.id);
}

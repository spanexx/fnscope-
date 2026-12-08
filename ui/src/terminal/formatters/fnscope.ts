/**
 * fnscope's own output adapter.
 *
 * The CLI's human scan/open lines become metrics and detail rows; unknown lines
 * stay readable text. A future structured mode can add a JSON block without
 * changing the renderer.
 */
import { tokenizeCommand } from '../../lib/terminal';
import type {
  FormatterContext,
  MetricItem,
  KeyValueEntry,
  TerminalBlock,
  TerminalDocument,
  TerminalFormatter,
} from '../document';

function executable(command: string): string {
  const token = tokenizeCommand(command)[0] ?? '';
  return (token.split(/[\\/]/).pop() ?? '').replace(/\.exe$/i, '').toLowerCase();
}

function jsonBlock(output: string): TerminalDocument | null {
  const trimmed = output.trim();
  if (!trimmed.startsWith('{') && !trimmed.startsWith('[')) return null;
  try {
    return { version: 1, blocks: [{ kind: 'json', value: JSON.parse(trimmed), label: 'fnscope output' }] };
  } catch {
    return null;
  }
}

export const fnscopeFormatter: TerminalFormatter = {
  id: 'fnscope',
  priority: 100,
  match: (_output, context) => executable(context.command) === 'fnscope',
  parse: (output) => {
    const structured = jsonBlock(output);
    if (structured) return structured;

    const blockList: TerminalBlock[] = [];
    const metrics: MetricItem[] = [];
    const details: KeyValueEntry[] = [];
    const leftovers: string[] = [];

    const setMetric = (label: string, value: string) => {
      const existing = metrics.find((metric) => metric.label === label);
      if (existing) existing.value = value;
      else metrics.push({ label, value });
    };

    for (const rawLine of output.split('\n')) {
      const line = rawLine.trim();
      if (!line) continue;
      let match: RegExpMatchArray | null;

      if ((match = line.match(/^scanned\s+(\d+)\s+functions?\s+in\s+(\d+)\s+files?/i))) {
        setMetric('Functions', match[1]);
        setMetric('Files', match[2]);
        continue;
      }
      if ((match = line.match(/^stored\s+(\d+)\s+functions?\s+in\s+(\d+)\s+files?\s+in\s+(.+)$/i))) {
        setMetric('Functions', match[1]);
        setMetric('Files', match[2]);
        details.push({ key: 'Store', value: match[3] });
        continue;
      }
      if ((match = line.match(/^wrote\s+(.+)$/i))) {
        details.push({ key: 'Manifest', value: match[1] });
        continue;
      }
      if ((match = line.match(/^fnscope UI on\s+(.+)$/i))) {
        details.push({ key: 'UI', value: match[1] });
        continue;
      }
      if ((match = line.match(/^enrich:[ \t]*(.+)$/i))) {
        blockList.push({ kind: 'text', text: match[1], tone: 'muted' });
        continue;
      }
      if (/^(scanning|opening)\s+/i.test(line) || /^scope\s+\S+:\s*scanning/i.test(line)) {
        blockList.push({ kind: 'heading', text: line, level: 2 });
        continue;
      }
      if (/^forgot\s+/i.test(line)) {
        blockList.push({ kind: 'callout', tone: 'ok', text: line });
        continue;
      }
      if (/^error[:\s]/i.test(line) || /^fatal[:\s]/i.test(line)) {
        blockList.push({ kind: 'callout', tone: 'err', text: line });
        continue;
      }
      if (/^warning[:\s]/i.test(line)) {
        blockList.push({ kind: 'callout', tone: 'warn', text: line });
        continue;
      }
      leftovers.push(line);
    }

    if (metrics.length) {
      blockList.unshift({ kind: 'metrics', title: 'Scan result', items: metrics });
    }
    if (details.length) {
      blockList.push({ kind: 'keyValue', title: 'Details', entries: details });
    }
    if (leftovers.length) {
      blockList.push({ kind: 'text', text: leftovers.join('\n'), tone: 'muted' });
    }
    return blockList.length ? { version: 1, blocks: blockList } : null;
  },
};

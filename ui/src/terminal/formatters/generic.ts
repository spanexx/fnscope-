/** Fallback formatter: readable text, headings, lists, key/value and tones. */
import type {
  KeyValueEntry,
  TerminalDocument,
  TerminalFormatter,
  TerminalTone,
} from '../document';

function toneForLine(line: string): TerminalTone {
  if (/^(error|fatal|exception)\b|failed|cannot|not found|denied/i.test(line)) return 'err';
  if (/^(warning|warn|deprecated)\b/i.test(line)) return 'warn';
  if (/^(ok|success|done|complete|passed)\b/i.test(line)) return 'ok';
  if (/^#|^\s*$/.test(line)) return 'muted';
  return 'default';
}

export const genericFormatter: TerminalFormatter = {
  id: 'generic',
  priority: 0,
  match: () => true,
  parse: (output) => {
    const blocks: TerminalDocument['blocks'] = [];
    let paragraph: string[] = [];
    let paragraphTone: TerminalTone = 'default';
    let listItems: string[] = [];
    let keyValues: KeyValueEntry[] = [];

    const flushParagraph = () => {
      if (!paragraph.length) return;
      blocks.push({ kind: 'text', text: paragraph.join('\n'), tone: paragraphTone });
      paragraph = [];
    };
    const flushList = () => {
      if (!listItems.length) return;
      blocks.push({ kind: 'list', items: listItems.map((text) => ({ text })) });
      listItems = [];
    };
    const flushKeyValues = () => {
      if (!keyValues.length) return;
      if (keyValues.length >= 2) {
        blocks.push({ kind: 'keyValue', entries: keyValues });
      } else {
        const [entry] = keyValues;
        blocks.push({ kind: 'text', text: `${entry.key}: ${entry.value}` });
      }
      keyValues = [];
    };
    const flushAll = () => {
      flushParagraph();
      flushList();
      flushKeyValues();
    };

    for (const rawLine of output.split('\n')) {
      const line = rawLine.replace(/\s+$/, '');
      const trimmed = line.trim();
      if (!trimmed) {
        flushAll();
        continue;
      }
      const heading = trimmed.match(/^(#{1,3})\s+(.+)$/);
      if (heading) {
        flushAll();
        blocks.push({
          kind: 'heading',
          text: heading[2],
          level: heading[1].length as 1 | 2 | 3,
        });
        continue;
      }
      const list = trimmed.match(/^[-*•]\s+(.+)$/);
      if (list) {
        flushParagraph();
        flushKeyValues();
        listItems.push(list[1]);
        continue;
      }
      const keyValue = trimmed.match(/^([^:]{1,48}):\s+(.+)$/);
      if (keyValue && toneForLine(trimmed) === 'default') {
        flushParagraph();
        flushList();
        keyValues.push({ key: keyValue[1], value: keyValue[2] });
        continue;
      }
      flushList();
      flushKeyValues();
      const tone = toneForLine(trimmed);
      if (paragraph.length && tone !== paragraphTone) flushParagraph();
      paragraphTone = tone;
      paragraph.push(line);
    }
    flushAll();
    return { version: 1, blocks };
  },
};

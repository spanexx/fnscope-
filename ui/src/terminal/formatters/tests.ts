/** Test-runner summaries get metrics and a pass/fail callout. */
import type { MetricItem, TerminalDocument, TerminalFormatter } from '../document';

export const testsFormatter: TerminalFormatter = {
  id: 'tests',
  priority: 50,
  match: (output) => /^test result:[ \t]+(ok|FAILED)\./m.test(output) || /^tests[ \t]+\d+$/m.test(output),
  parse: (output) => {
    const summary = output.match(
      /^test result:[ \t]+(ok|FAILED)\.[ \t]+(\d+)[ \t]+passed;[ \t]+(\d+)[ \t]+failed;[ \t]+(\d+)[ \t]+ignored/m
    );
    if (!summary) return null;
    const [, status, passed, failed, ignored] = summary;
    const metrics: MetricItem[] = [
      { label: 'Passed', value: passed, tone: 'ok' },
      { label: 'Failed', value: failed, tone: Number(failed) > 0 ? 'err' : 'muted' },
      { label: 'Ignored', value: ignored, tone: 'muted' },
    ];
    const failures = output
      .split('\n')
      .filter((line) => /^test .* \.\.\. FAILED$/i.test(line.trim()) || /^FAILED\b/.test(line.trim()))
      .map((line) => line.trim());
    const blocks: TerminalDocument['blocks'] = [
      { kind: 'metrics', title: 'Test result', items: metrics },
      {
        kind: 'callout',
        tone: status === 'ok' ? 'ok' : 'err',
        title: status === 'ok' ? 'Tests passed' : 'Tests failed',
        text: `${passed} passed, ${failed} failed, ${ignored} ignored.`,
      },
    ];
    if (failures.length) {
      blocks.push({ kind: 'list', title: 'Failures', items: failures.map((text) => ({ text, tone: 'err' })) });
    }
    return { version: 1, blocks };
  },
};

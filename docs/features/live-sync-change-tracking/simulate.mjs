/**
 * Post-impl simulation for live sync change tracking.
 *
 * Imports the real `ui/src/lib/changeFeed.ts` (bundled with the UI's own
 * esbuild) and walks the display scenarios from the PRD. Run from the repo root:
 *
 *   node docs/features/live-sync-change-tracking/simulate.mjs
 *
 * Requires the UI dependencies (`npm --prefix ui install`).
 */
import { createRequire } from 'node:module';
import { fileURLToPath } from 'node:url';

const require = createRequire(new URL('../../../ui/package.json', import.meta.url));
const { build } = require('esbuild');

const entry = fileURLToPath(new URL('../../../ui/src/lib/changeFeed.ts', import.meta.url));
const bundled = await build({
  entryPoints: [entry],
  bundle: true,
  format: 'esm',
  write: false,
  logLevel: 'silent',
});
const code = bundled.outputFiles[0].text;
const {
  changeMarksFromEvent,
  changeMarkFromRow,
  mergeChangeMarks,
  clearJustUpdated,
  changeBadgeLabel,
  changeBadgeTone,
  changeSourceLabel,
  fileChangeRollup,
} = await import(`data:text/javascript;base64,${Buffer.from(code).toString('base64')}`);

let failures = 0;
const check = (label, actual, expected) => {
  const pass = JSON.stringify(actual) === JSON.stringify(expected);
  if (!pass) failures += 1;
  console.log(`${pass ? 'PASS' : 'FAIL'} ${label}: ${JSON.stringify(actual)}`);
};

console.log('--- event merge ---');
const event = {
  revision: 7,
  source: 'shell',
  changedPaths: ['src/a.ts'],
  addedFnIds: ['fn-new'],
  modifiedFnIds: ['fn-edit'],
  removedFnIds: ['fn-gone'],
  movedFnIds: ['fn-moved'],
  formattedFnIds: ['fn-fmt'],
};
const marks = changeMarksFromEvent(event);
check(
  'kinds',
  [...marks.entries()].map(([id, mark]) => [id, mark.kind, mark.source]),
  [
    ['fn-new', 'added', 'shell'],
    ['fn-edit', 'modified', 'shell'],
    ['fn-gone', 'removed', 'shell'],
    ['fn-moved', 'moved', 'shell'],
    ['fn-fmt', 'formatted', 'shell'],
  ]
);

console.log('--- ledger row merge ---');
const row = changeMarkFromRow({
  id: 'gfc1',
  revision: 7,
  functionId: 'fn-edit',
  functionName: 'edit',
  filePath: 'src/a.ts',
  changeKind: 'modified',
  addedLines: 18,
  removedLines: 2,
  diffText: '@@ -1 +1 @@\n-old\n+new',
  changedStepIds: ['step-2'],
  createdAt: '2026-12-19T00:00:00Z',
});
const merged = mergeChangeMarks(marks, new Map([['fn-edit', row]]), true);
check('source preserved', merged.get('fn-edit').source, 'shell');
check('line counts', [merged.get('fn-edit').addedLines, merged.get('fn-edit').removedLines], [18, 2]);
check('step ids', merged.get('fn-edit').changedStepIds, ['step-2']);
check('pulse set', merged.get('fn-edit').justUpdated, true);
check('pulse cleared', [...clearJustUpdated(merged).values()].every((m) => !m.justUpdated), true);

console.log('--- labels ---');
const base = { source: 'shell', revision: 1, addedLines: 0, removedLines: 0, changedStepIds: [], createdAt: '', justUpdated: false };
check('new', changeBadgeLabel({ ...base, kind: 'added' }), 'New');
check('updated both', changeBadgeLabel({ ...base, kind: 'modified', addedLines: 18, removedLines: 2 }), 'Updated +18/-2');
check('updated add only', changeBadgeLabel({ ...base, kind: 'modified', addedLines: 18 }), 'Updated +18');
check('updated no counts', changeBadgeLabel({ ...base, kind: 'modified' }), 'Updated');
check('moved', changeBadgeLabel({ ...base, kind: 'moved' }), 'Moved');
check('formatted', changeBadgeLabel({ ...base, kind: 'formatted' }), 'Formatted');
check('removed', changeBadgeLabel({ ...base, kind: 'removed' }), 'Removed');
check('tones', [
  changeBadgeTone({ ...base, kind: 'added' }),
  changeBadgeTone({ ...base, kind: 'modified' }),
  changeBadgeTone({ ...base, kind: 'formatted' }),
], ['ok', 'accent', 'neutral']);
check('source labels', [changeSourceLabel('agent'), changeSourceLabel('watcher'), changeSourceLabel('custom')], ['Agent', 'File watcher', 'custom']);

console.log('--- file rollup ---');
const rollup = fileChangeRollup(
  new Map([
    ['fn-new', { ...base, kind: 'added' }],
    ['fn-edit', { ...base, kind: 'modified' }],
    ['fn-unknown', { ...base, kind: 'moved' }],
  ]),
  new Map([
    ['fn-new', 'src/a.ts'],
    ['fn-edit', 'src/a.ts'],
  ])
);
check('known file', rollup.get('src/a.ts'), { added: 1, modified: 1, removed: 0, moved: 0, formatted: 0 });
check('unknown file', rollup.get('unknown'), { added: 0, modified: 0, removed: 0, moved: 1, formatted: 0 });

if (failures > 0) {
  console.log(`SIM_FAIL: ${failures} scenario(s) failed`);
  process.exit(1);
}
console.log('SIM_OK');

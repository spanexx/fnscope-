/**
 * Post-impl simulation for the token quick wins' UI headline.
 *
 * Imports the real `ui/src/assistant/replyMeta.ts` (bundled with the UI's own
 * esbuild) and walks the display scenarios from the PRD. Run from the repo root:
 *
 *   node docs/features/token-quick-wins/simulate.mjs
 *
 * Requires the UI dependencies (`npm --prefix ui install`, which `ui/build.sh`
 * does on demand).
 */
import { createRequire } from 'node:module';
import { fileURLToPath } from 'node:url';

const require = createRequire(new URL('../../../ui/package.json', import.meta.url));
const { build } = require('esbuild');

const entry = fileURLToPath(
  new URL('../../../ui/src/assistant/replyMeta.ts', import.meta.url)
);
const bundled = await build({
  entryPoints: [entry],
  bundle: true,
  format: 'esm',
  write: false,
  logLevel: 'silent',
});
const code = bundled.outputFiles[0].text;
const { replyMetaItems, replyMetaTitle } =
  await import(`data:text/javascript;base64,${Buffer.from(code).toString('base64')}`);

let failures = 0;
const check = (label, actual, expected) => {
  const pass = JSON.stringify(actual) === JSON.stringify(expected);
  if (!pass) failures += 1;
  console.log(`${pass ? 'PASS' : 'FAIL'} ${label}: ${JSON.stringify(actual)}`);
};

console.log('--- headline ---');
check(
  'cached > 0 splits in/cached/out',
  replyMetaItems({
    usage: { inputTokens: 72_292, outputTokens: 6_026, reasoningTokens: 2_799, cachedTokens: 284_704, totalTokens: 365_821 },
  }),
  ['72.3k in', '285k cached', '8.8k out']
);
check(
  'cached = 0 stays concise',
  replyMetaItems({
    usage: { inputTokens: 1_200, outputTokens: 340, reasoningTokens: 60, cachedTokens: 0, totalTokens: 1_600 },
  }),
  ['1.2k in', '400 out']
);
check(
  'reasoning folds into out',
  replyMetaItems({
    usage: { inputTokens: 469, outputTokens: 150, reasoningTokens: 496, cachedTokens: 23_808, totalTokens: 24_923 },
  }),
  ['469 in', '23.8k cached', '646 out']
);
check(
  'total-only usage keeps a clear label',
  replyMetaItems({ usage: { inputTokens: 0, outputTokens: 0, reasoningTokens: 0, cachedTokens: 0, totalTokens: 24_923 } }),
  ['24.9k tokens']
);

console.log('--- tooltip ---');
check(
  'exact integers for every component',
  replyMetaTitle({
    model: 'm',
    durationMs: 1000,
    usage: { inputTokens: 1200, outputTokens: 340, reasoningTokens: 0, cachedTokens: 800, totalTokens: 1540 },
  }),
  'm · 1s · 1.2k in · 800 cached · 340 out\ninput 1,200 · cached 800 · output 340 · total processed 1,540'
);
check('empty tooltip', replyMetaTitle({}), '');

if (failures > 0) {
  console.log(`SIM_FAIL: ${failures} scenario(s) failed`);
  process.exit(1);
}
console.log('SIM_OK');

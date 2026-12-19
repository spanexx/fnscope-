/**
 * Post-impl simulation for assistant reply metadata.
 *
 * Imports the real `ui/src/assistant/replyMeta.ts` (bundled with the UI's own
 * esbuild) and walks the display scenarios from the PRD. Run from the repo root:
 *
 *   node docs/features/assistant-reply-meta/simulate.mjs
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
const { formatReplyDuration, formatReplyTokens, replyMetaItems, replyMetaTitle } =
  await import(`data:text/javascript;base64,${Buffer.from(code).toString('base64')}`);

let failures = 0;
const check = (label, actual, expected) => {
  const pass = JSON.stringify(actual) === JSON.stringify(expected);
  if (!pass) failures += 1;
  console.log(`${pass ? 'PASS' : 'FAIL'} ${label}: ${JSON.stringify(actual)}`);
};

console.log('--- duration ---');
check('850ms', formatReplyDuration(850), '850ms');
check('32s', formatReplyDuration(32000), '32s');
check('1m 05s', formatReplyDuration(65000), '1m 05s');
check('1h 02m', formatReplyDuration(3_720_000), '1h 02m');
check('absent', formatReplyDuration(undefined), '');

console.log('--- tokens ---');
check('980', formatReplyTokens(980), '980');
check('24.9k', formatReplyTokens(24_923), '24.9k');
check('123k', formatReplyTokens(123_400), '123k');
check('1.2M', formatReplyTokens(1_234_567), '1.2M');
check('zero', formatReplyTokens(0), '');

console.log('--- row ---');
check(
  'all parts',
  replyMetaItems({ model: 'fnscope/deepseek-v4.1-flash', durationMs: 32000, usage: { totalTokens: 24923 } }),
  ['fnscope/deepseek-v4.1-flash', '32s', '24.9k tokens']
);
check('nothing reported', replyMetaItems({}), []);
check('duration only', replyMetaItems({ durationMs: 1500 }), ['2s']);
check(
  'tooltip breakdown',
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

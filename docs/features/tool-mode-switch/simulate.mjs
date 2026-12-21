/**
 * Post-impl simulation for the tool mode switch's UI rules.
 *
 * Imports the real `ui/src/lib/toolMode.ts` (bundled with the UI's own esbuild)
 * and walks the display scenarios from the PRD. Run from the repo root:
 *
 *   node docs/features/tool-mode-switch/simulate.mjs
 *
 * Requires the UI dependencies (`npm --prefix ui install`, which `ui/build.sh`
 * does on demand).
 */
import { createRequire } from 'node:module';
import { fileURLToPath } from 'node:url';

const require = createRequire(new URL('../../../ui/package.json', import.meta.url));
const { build } = require('esbuild');

const entry = fileURLToPath(new URL('../../../ui/src/lib/toolMode.ts', import.meta.url));
const bundled = await build({
  entryPoints: [entry],
  bundle: true,
  format: 'esm',
  write: false,
  logLevel: 'silent',
});
const code = bundled.outputFiles[0].text;
const {
  TOOL_MODE_HELP,
  TOOL_MODE_LABEL,
  normalizeToolMode,
  toolModeBadge,
  toolModeBinaryStatus,
  toolModeEnvOverrideNote,
  toolModeSwitchWarning,
} = await import(`data:text/javascript;base64,${Buffer.from(code).toString('base64')}`);

let failures = 0;
const check = (label, actual, expected) => {
  const pass = JSON.stringify(actual) === JSON.stringify(expected);
  if (!pass) failures += 1;
  console.log(`${pass ? 'PASS' : 'FAIL'} ${label}: ${JSON.stringify(actual)}`);
};

console.log('--- labels and copy ---');
check('labels', Object.values(TOOL_MODE_LABEL), ['MCP', 'CLI', 'Both']);
check('mcp is the documented default', normalizeToolMode(undefined), 'mcp');
check('unknown reads as mcp', normalizeToolMode('shell'), 'mcp');
check('cli round-trips', normalizeToolMode('cli'), 'cli');
check('badge', toolModeBadge('both'), 'Both');
check('mcp helper copy', TOOL_MODE_HELP.mcp.includes('MCP tool bridge'), true);

console.log('--- switch warning ---');
check('same mode is quiet', toolModeSwitchWarning('cli', 'cli'), null);
check(
  'change warns about the fresh engine session',
  toolModeSwitchWarning('cli', 'mcp')?.includes('fresh engine session'),
  true
);

console.log('--- cli binary status ---');
check('mcp needs no binary line', toolModeBinaryStatus({ toolMode: 'mcp' }), null);
check(
  'resolved binary',
  toolModeBinaryStatus({ toolMode: 'cli', cliAvailable: true, cliBinary: 'bin/fnscope' }),
  { tone: 'ok', text: 'fnscope CLI: bin/fnscope' }
);
check(
  'missing binary fails visibly',
  toolModeBinaryStatus({ toolMode: 'both', cliAvailable: false, cliReason: 'not on PATH' }),
  { tone: 'err', text: 'fnscope CLI unavailable: not on PATH' }
);
check('env override note', toolModeEnvOverrideNote(true)?.includes('FNSCOPE_OPENCODE_TOOL_MODE'), true);
check('no override note', toolModeEnvOverrideNote(false), null);

if (failures > 0) {
  console.log(`SIM_FAIL: ${failures} scenario(s) failed`);
  process.exit(1);
}
console.log('SIM_OK');

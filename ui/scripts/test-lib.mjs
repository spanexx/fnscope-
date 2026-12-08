import { test } from 'node:test';
import assert from 'node:assert/strict';
import { build } from 'esbuild';
import { mkdtempSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';

const root = fileURLToPath(new URL('..', import.meta.url));
const outDir = mkdtempSync(join(tmpdir(), 'fnscope-lib-test-'));

async function bundle(entry, name) {
  const outfile = join(outDir, `${name}.mjs`);
  await build({
    entryPoints: [join(root, entry)],
    bundle: true,
    format: 'esm',
    platform: 'node',
    outfile,
    logLevel: 'silent',
  });
  return import(pathToFileURL(outfile).href);
}

const { shortPath, formatCount } = await bundle('src/lib/format.ts', 'format');
const { entryPointCandidates } = await bundle('src/lib/graph.ts', 'graph');
const { ENTRY_POINT_LIMIT, entryPointPage, searchFunctions } = await bundle(
  'src/explorer/entryPoints.ts',
  'entryPoints'
);
const { appendCrumb, backTrail, crumbFor, currentCrumb, prependCrumb, startTrail, truncateTrail } =
  await bundle('src/explorer/trail.ts', 'trail');
const { assistantContextLine, assistantNeighbours } = await bundle(
  'src/assistant/context.ts',
  'assistant-context'
);
const { highlightJson, jsonSummary, parseJsonText } = await bundle(
  'src/lib/jsonPreview.ts',
  'json-preview'
);
const {
  blankArrayItem,
  deleteAt,
  getAt,
  parseScalarText,
  pathText,
  renameKeyAt,
  setAt,
  treeRowsFor,
} = await bundle('src/lib/jsonTree.ts', 'json-tree');
const { buildNodeView, globalStepId } = await bundle('src/lib/nodeView.ts', 'node-view');
const {
  clampZoom,
  fitCanvas,
  isLeafFunction,
  MAX_ZOOM,
  nodeKindLabel,
  placePopover,
  zoomAtPoint,
} = await bundle('src/lib/nodeView.ts', 'node-view-helpers');
const { runStepState, runStatusText } = await bundle('src/lib/invocation.ts', 'invocation');
const { clampSidebarWidth, clampTerminalHeight, normalizeUiState } = await bundle(
  'src/state/uiState.ts',
  'ui-state'
);
const { isWorkspaceCommand, pathCompletionContext, promptFor, quoteCompletion, shortCwd, suggestCommands, tokenizeCommand } = await bundle(
  'src/lib/terminal.ts',
  'terminal'
);
const { formatTerminalOutput, stripAnsi } = await bundle(
  'src/terminal/registry.ts',
  'terminal-registry'
);
const {
  PROJECT_PRESETS,
  applyPreset,
  buildCreatePayload,
  isSafeProjectName,
  normalizeBlueprintDraft,
  validateBlueprintDraft,
} = await bundle('src/lib/blueprint.ts', 'blueprint');
const { normalizeScopeList } = await bundle('src/api.ts', 'api');

/** Minimal real-shaped FnRecord; tests override only the fields under test. */
function fnRecord(overrides) {
  return {
    id: 'id',
    name: 'name',
    module: 'src/a.ts',
    filePath: 'src/a.ts',
    line: 1,
    astHash: `sha256:${'a'.repeat(64)}`,
    version: '1',
    runtime: 'node',
    purity: 'pure',
    timeoutMs: 1000,
    permissions: [],
    description: '',
    tags: [],
    calledBy: [],
    parameters: [],
    steps: [],
    returns: { type: 'void', fields: [] },
    errors: [],
    sourceCode: '',
    ...overrides,
  };
}

function graphOf(functions) {
  return {
    tool: 'fnscope',
    schemaVersion: '1.0.0',
    generatedAt: '2026-11-26T00:00:00Z',
    rootDir: '.',
    functions,
  };
}

test('shortPath keeps the last path segments', () => {
  assert.equal(shortPath('crates/fnscope-server/src/lib.rs'), 'src/lib.rs');
  assert.equal(shortPath('src/main.tsx'), 'src/main.tsx');
  assert.equal(shortPath('main.tsx'), 'main.tsx');
  assert.equal(shortPath('crates\\a\\b\\c.rs', 1), 'c.rs');
});

test('formatCount groups numbers', () => {
  assert.equal(formatCount(981), '981');
  assert.equal(formatCount(1068), '1,068');
  assert.equal(formatCount(0), '0');
});

test('entry points exclude resolved callers and rank by step count', () => {
  const externalCaller = { fnId: null, name: 'outside', module: 'ext', callSite: 'ext:1' };
  const graph = graphOf([
    fnRecord({ id: 'called', name: 'called', calledBy: [{ fnId: 'big', name: 'big', module: 'src/a.ts', callSite: 'src/a.ts:3' }] }),
    fnRecord({ id: 'small', name: 'small', calledBy: [externalCaller], steps: [{ id: 's1' }] }),
    fnRecord({ id: 'big', name: 'big', calledBy: [externalCaller], steps: [{ id: 's1' }, { id: 's2' }] }),
  ]);

  assert.deepEqual(
    entryPointCandidates(graph).map((fn) => fn.id),
    ['big', 'small']
  );

  const firstPage = entryPointPage(graph, false, 1);
  assert.deepEqual(firstPage.items.map((fn) => fn.id), ['big']);
  assert.equal(firstPage.total, 2);
  assert.equal(firstPage.hidden, 1);

  const all = entryPointPage(graph, true, 1);
  assert.equal(all.items.length, 2);
  assert.equal(all.hidden, 1);
  assert.equal(ENTRY_POINT_LIMIT, 24);
});

test('search matches name, id, module and file path case-insensitively', () => {
  const graph = graphOf([
    fnRecord({ id: 'beta', name: 'checkout', module: 'src/billing.ts', filePath: 'src/billing.ts' }),
    fnRecord({ id: 'alpha', name: 'checkoutTotal', module: 'src/orders.ts', filePath: 'src/orders.ts' }),
    fnRecord({ id: 'gamma', name: 'unrelated', module: 'src/BILLING/legacy.ts', filePath: 'src/BILLING/legacy.ts' }),
  ]);

  const byName = searchFunctions(graph, 'CHECKOUT');
  assert.deepEqual(byName.matches.map((fn) => fn.id), ['beta', 'alpha']);
  assert.equal(byName.total, 2);

  const byPath = searchFunctions(graph, 'billing');
  assert.deepEqual(byPath.matches.map((fn) => fn.id), ['beta', 'gamma']);

  const capped = searchFunctions(graph, 'src', 2);
  assert.equal(capped.matches.length, 2);
  assert.equal(capped.total, 3);

  assert.deepEqual(searchFunctions(graph, '   '), { matches: [], total: 0 });
});

test('call-path trail helpers prepend, append, truncate and stop at the root', () => {
  const a = { id: 'a', label: 'a()' };
  const b = { id: 'b', label: 'b()' };
  const c = { id: 'c', label: 'c()' };

  assert.deepEqual(startTrail(crumbFor({ id: 'a', name: 'a' })), [a]);
  assert.deepEqual(prependCrumb([b, c], a), [a, b, c]);
  assert.deepEqual(appendCrumb([a], b), [a, b]);

  assert.deepEqual(truncateTrail([a, b, c], 1), [a, b]);
  assert.deepEqual(truncateTrail([a, b, c], 9), [a, b, c]);
  assert.deepEqual(truncateTrail([a], -1), [a]);

  assert.deepEqual(backTrail([a, b, c]), [a, b]);
  assert.deepEqual(backTrail([a]), [a]);

  assert.deepEqual(currentCrumb([a, b]), b);
  assert.equal(currentCrumb([]), null);
});

test('assistant neighbours are only direct resolved callers and callees', () => {
  const selected = fnRecord({
    id: 'target',
    name: 'target',
    calledBy: [
      { fnId: 'caller', name: 'caller', module: 'src/a.ts', callSite: 'src/a.ts:9' },
      { fnId: null, name: 'outside', module: 'ext', callSite: 'ext:1' },
      { fnId: 'caller', name: 'caller', module: 'src/a.ts', callSite: 'src/a.ts:9' },
    ],
    steps: [
      { id: 's1', callsFnId: 'callee' },
      { id: 's2', callsFnId: 'missing' },
    ],
  });
  const graph = graphOf([
    selected,
    fnRecord({ id: 'caller', name: 'caller' }),
    fnRecord({ id: 'callee', name: 'callee' }),
    fnRecord({ id: 'unrelated', name: 'unrelated' }),
  ]);

  assert.deepEqual(assistantNeighbours(graph, selected), [
    { id: 'caller', name: 'caller', kind: 'caller' },
    { id: 'callee', name: 'callee', kind: 'callee' },
  ]);
});

test('assistant context disclosure names every included part', () => {
  assert.equal(
    assistantContextLine({
      fnId: 'target',
      name: 'target',
      sourceIncluded: true,
      sourceTruncated: false,
      callers: 2,
      callees: 0,
      steps: 6,
      included: 1,
    }),
    'Context sent: selected source \u00b7 2 callers \u00b7 0 callees \u00b7 6 steps \u00b7 1 neighbour source'
  );
});

test('JSON preview summaries stay short and honest', () => {
  assert.equal(jsonSummary({ a: 1, b: 2 }), 'object \u00b7 2 keys');
  assert.equal(jsonSummary([1, 2, 3]), 'array \u00b7 3 items');
  assert.equal(jsonSummary('abc'), 'string \u00b7 3 chars');
  assert.equal(jsonSummary(null), 'null');
  assert.equal(jsonSummary(4), 'number');
  assert.equal(jsonSummary(true), 'boolean');
  assert.deepEqual(parseJsonText('{"a":1}'), { ok: true, value: { a: 1 } });
  assert.equal(parseJsonText('{').ok, false);
});

test('JSON highlight escapes markup and colours keys, strings and literals', () => {
  const html = highlightJson('{ "a": "<x>", "b": true, "c": 2 }');
  assert.ok(html.includes('json-key'));
  assert.ok(html.includes('json-string'));
  assert.ok(html.includes('json-bool'));
  assert.ok(html.includes('json-num'));
  assert.ok(html.includes('&lt;x&gt;'));
  assert.ok(!html.includes('<x>'));
});

test('run step states follow the replay index and failure marker', () => {
  const base = {
    fnId: 'f',
    phase: 'revealing',
    stepIndex: 1,
    stepIds: ['a', 'b', 'c'],
    failedStepId: null,
    startedAt: 0,
    finishedAt: null,
    ok: null,
  };
  assert.equal(runStepState(base, 'f', 0, 'a'), 'done');
  assert.equal(runStepState(base, 'f', 1, 'b'), 'active');
  assert.equal(runStepState(base, 'f', 2, 'c'), 'pending');
  assert.equal(runStepState({ ...base, phase: 'done' }, 'f', 2, 'c'), 'done');
  assert.equal(runStepState({ ...base, phase: 'failed', failedStepId: 'b' }, 'f', 0, 'a'), 'done');
  assert.equal(runStepState({ ...base, phase: 'failed', failedStepId: 'b' }, 'f', 1, 'b'), 'failed');
  assert.equal(runStepState({ ...base, phase: 'failed', failedStepId: 'b' }, 'f', 2, 'c'), 'pending');
  assert.equal(runStepState(base, 'other', 1, 'b'), 'idle');
  assert.equal(runStatusText(base, 3), 'Step 2/3');
  assert.equal(runStatusText({ ...base, phase: 'done' }, 3), 'Completed');
});

test('JSON explorer rows are preorder with depth, type and branch counts', () => {
  const rows = treeRowsFor({ a: 1, b: { c: true }, d: [null] }, 'record');
  assert.equal(rows[0].label, 'record');
  assert.equal(rows[0].kind, 'branch');
  assert.equal(rows[0].count, 3);
  assert.equal(rows[0].depth, 0);
  assert.deepEqual(rows.find((row) => row.label === 'a')?.path, ['a']);
  assert.equal(rows.find((row) => row.label === 'b')?.kind, 'branch');
  assert.equal(rows.find((row) => row.label === 'c')?.depth, 2);
  assert.equal(rows.find((row) => row.label === 'd')?.type, 'array');
  assert.equal(pathText('record', ['b', 'c']), 'record / b / c');
});

test('JSON explorer writes, renames and deletes without mutating the input', () => {
  const root = { a: 1, b: { c: true }, d: ['x', 'y'] };
  const edited = setAt(root, ['b', 'c'], false);
  assert.equal(getAt(edited, ['b', 'c']), false);
  assert.equal(root.b.c, true);

  const renamed = renameKeyAt(root, ['a'], 'alpha');
  assert.deepEqual(Object.keys(renamed), ['alpha', 'b', 'd']);

  const removed = deleteAt(root, ['d', 0]);
  assert.deepEqual(getAt(removed, ['d']), ['y']);
  assert.deepEqual(root.d, ['x', 'y']);

  assert.deepEqual(blankArrayItem([{ id: 1 }]), {});
  assert.equal(blankArrayItem([2]), 0);
  assert.equal(blankArrayItem([false]), false);
  assert.equal(blankArrayItem(['x']), '');
});

test('JSON explorer scalar parsing keeps null, booleans, numbers and text distinct', () => {
  assert.equal(parseScalarText(''), null);
  assert.equal(parseScalarText('null'), null);
  assert.equal(parseScalarText('true'), true);
  assert.equal(parseScalarText('false'), false);
  assert.equal(parseScalarText('42'), 42);
  assert.equal(parseScalarText('-1.5'), -1.5);
  assert.equal(parseScalarText('hello'), 'hello');
  assert.deepEqual(parseScalarText('{"x":1}'), { x: 1 });
  assert.deepEqual(parseScalarText('[1,2]'), [1, 2]);
});

test('node view walks forward and backward from the anchor only', () => {
  const graph = graphOf([
    fnRecord({
      id: 'a',
      name: 'a',
      steps: [{ id: 'step-1', callsFnId: 'b' }],
    }),
    fnRecord({
      id: 'b',
      name: 'b',
      steps: [{ id: 'step-1', callsFnId: 'c' }],
    }),
    fnRecord({ id: 'c', name: 'c', steps: [] }),
    fnRecord({
      id: 'x',
      name: 'x',
      steps: [{ id: 'step-1', callsFnId: 'a' }],
    }),
  ]);

  const forward = buildNodeView(graph, 'a', 'forward');
  assert.deepEqual(
    forward.nodes.map((fn) => fn.id),
    ['a', 'b', 'c']
  );
  assert.deepEqual(
    forward.edges.map((edge) => `${edge.from}->${edge.to}:${edge.stepId}`),
    ['a->b:step-1', 'b->c:step-1']
  );

  const backward = buildNodeView(graph, 'a', 'backward');
  assert.deepEqual(
    backward.nodes.map((fn) => fn.id),
    ['a', 'x']
  );
  assert.deepEqual(
    backward.edges.map((edge) => `${edge.from}->${edge.to}:${edge.stepId}`),
    ['x->a:step-1']
  );

  const limited = buildNodeView(graph, 'a', 'forward', 2);
  assert.deepEqual(
    limited.nodes.map((fn) => fn.id),
    ['a', 'b']
  );
  assert.equal(limited.truncated, true);
  assert.equal(globalStepId('a', 'step-1'), 'a:step-1');
});

test('node canvas fits and zooms around a point', () => {
  const single = fitCanvas(1000, 800, 260, 116);
  assert.ok(single.zoom > 1 && single.zoom <= 1.6, `single zoom ${single.zoom}`);
  assert.ok(single.x > 0 && single.y > 0);

  const pair = fitCanvas(1000, 800, 540, 116);
  assert.ok(pair.zoom > 1 && pair.zoom <= 1.6);

  const wide = fitCanvas(900, 600, 1380, 536);
  assert.ok(wide.zoom < 1 && wide.zoom >= 0.1);
  const centerX = wide.x + (1380 * wide.zoom) / 2;
  const centerY = wide.y + (536 * wide.zoom) / 2;
  assert.ok(Math.abs(centerX - 450) < 0.001);
  assert.ok(Math.abs(centerY - 300) < 0.001);

  const smallViewport = fitCanvas(400, 300, 800, 600);
  assert.ok(smallViewport.zoom >= 0.1 && smallViewport.zoom < 1);
  assert.ok(smallViewport.x > 0 && smallViewport.y > 0);

  assert.equal(clampZoom(99), MAX_ZOOM);
  const zoomed = zoomAtPoint({ zoom: 1, x: 0, y: 0 }, 2, 100, 100);
  assert.equal(zoomed.zoom, 2);
  assert.deepEqual({ x: zoomed.x, y: zoomed.y }, { x: -100, y: -100 });

  assert.deepEqual(placePopover({ left: 100, top: 100, width: 212, height: 68 }, [], 1000, 700), {
    left: 322,
    top: 100,
  });
  const anchor = { left: 100, top: 100, width: 212, height: 68 };
  const blockedRight = { left: 350, top: 100, width: 212, height: 68 };
  const placed = placePopover(anchor, [anchor, blockedRight], 1000, 700);
  const overlaps = (rect, other) =>
    rect.left < other.left + other.width &&
    rect.left + 324 > other.left &&
    rect.top < other.top + other.height &&
    rect.top + 260 > other.top;
  assert.equal(overlaps(placed, anchor), false);
  assert.equal(overlaps(placed, blockedRight), false);
  assert.ok(
    Math.abs(placed.left - anchor.left) + Math.abs(placed.top - (anchor.top + anchor.height)) <=
      30,
    'popover stays next to its own card'
  );
});

test('node blocks label kind and detect downstream leaves', () => {
  assert.equal(nodeKindLabel({ name: 'constructor', className: undefined }), 'CTOR');
  assert.equal(nodeKindLabel({ name: 'add', className: 'Counter' }), 'CLASS');
  assert.equal(nodeKindLabel({ name: 'add', className: undefined }), 'FN');
  assert.equal(isLeafFunction({ steps: [] }), true);
  assert.equal(isLeafFunction({ steps: [{ id: 's', callsFnId: 'next' }] }), false);
});

test('ui state normalizes persisted values and clamps panel sizes', () => {
  const saved = normalizeUiState({
    scopeId: ' project-2 ',
    selectedFnId: ' fn-1 ',
    view: 'node',
    nodeDirection: 'backward',
    sidebarOpen: true,
    sidebarWidth: 999,
    terminalOpen: true,
    terminalHeight: 4,
    theme: 'graphite',
  });
  assert.equal(saved.scopeId, 'project-2');
  assert.equal(saved.selectedFnId, 'fn-1');
  assert.equal(saved.view, 'node');
  assert.equal(saved.nodeDirection, 'backward');
  assert.equal(saved.sidebarOpen, true);
  assert.equal(saved.sidebarWidth, 480);
  assert.equal(saved.terminalOpen, true);
  assert.equal(saved.terminalHeight, 120);
  assert.equal(saved.terminalMaximized, false);
  assert.deepEqual(saved.terminalHistory, []);
  assert.equal(saved.theme, 'graphite');

  const fallback = normalizeUiState({
    view: 'bogus',
    nodeDirection: 'sideways',
    sidebarOpen: 'yes',
    sidebarWidth: Number.NaN,
    terminalHeight: 9999,
    theme: 'neon',
  });
  assert.equal(fallback.view, 'story');
  assert.equal(fallback.nodeDirection, 'forward');
  assert.equal(fallback.sidebarOpen, null);
  assert.equal(fallback.sidebarWidth, 270);
  assert.equal(fallback.terminalHeight, 480);
  assert.equal(fallback.theme, 'paper');
  assert.equal(normalizeUiState(null).scopeId, null);

  assert.equal(clampSidebarWidth(100), 220);
  assert.equal(clampSidebarWidth(500), 480);
  assert.equal(clampTerminalHeight(4), 120);
  assert.equal(clampTerminalHeight(9999), 480);

  const historyState = normalizeUiState({
    terminalHistory: [' ls ', '', 3, 'cd src'],
    terminalMaximized: true,
  });
  assert.deepEqual(historyState.terminalHistory, ['ls', 'cd src']);
  assert.equal(historyState.terminalMaximized, true);
});

test('terminal detects path completion context and quotes spaces', () => {
  assert.deepEqual(pathCompletionContext('cd Vid'), {
    command: 'cd',
    prefix: 'Vid',
    directoriesOnly: true,
  });
  assert.deepEqual(pathCompletionContext('cd '), {
    command: 'cd',
    prefix: '',
    directoriesOnly: true,
  });
  assert.deepEqual(pathCompletionContext('ls Do'), {
    command: 'ls',
    prefix: 'Do',
    directoriesOnly: false,
  });
  assert.equal(pathCompletionContext('echo hi'), null);
  assert.equal(pathCompletionContext('ls -l'), null);
  assert.equal(pathCompletionContext('cd'), null);
  assert.equal(pathCompletionContext('cd "Program Files').prefix, '"Program Files');
  assert.equal(quoteCompletion('Program Files'), '"Program Files"');
  assert.equal(quoteCompletion('Videos'), 'Videos');
});

test('terminal tokenizes commands and shortens the prompt path', () => {
  assert.deepEqual(tokenizeCommand('fnscope scan "my folder"'), ['fnscope', 'scan', 'my folder']);
  assert.equal(isWorkspaceCommand('fnscope scan .'), true);
  assert.equal(isWorkspaceCommand('./target/release/fnscope open src'), true);
  assert.equal(isWorkspaceCommand('fnscope.exe scan .'), true);
  assert.equal(isWorkspaceCommand('fnscope --help'), false);
  assert.equal(isWorkspaceCommand('echo fnscope scan .'), false);
  assert.equal(shortCwd('/home/user/project/src'), '…/project/src'); // culture-allow: absolute path: test input for POSIX cwd shortening
  assert.equal(shortCwd('C:\\Users\\me\\app'), '…/me/app'); // culture-allow: absolute path: test input for Windows cwd shortening
  assert.equal(shortCwd('/srv'), '/srv');
  assert.equal(promptFor('/home/user/project'), '…/user/project $'); // culture-allow: absolute path: test input for the prompt path
  assert.equal(promptFor(null), 'workspace $');
});

test('terminal formats listings, JSON, fnscope summaries and errors', () => {
  const listing = formatTerminalOutput(
    'Directory: ./src\n\nMode      LastWriteTime        Length Name\n----      -------------        ------ ----\nd-----    12/4/2026 8:10 PM          src\n-a----    12/4/2026 8:10 PM    567   Cargo.toml\n',
    { command: 'ls', cwd: null, exitCode: 0 }
  );
  const table = listing.blocks.find((block) => block.kind === 'table');
  assert.ok(table, 'listing becomes a table');
  assert.equal(table.caption, './src');
  assert.deepEqual(table.rows[0], ['src', '12/4/2026 8:10 PM', '', 'd-----']);
  assert.deepEqual(table.rows[1], ['Cargo.toml', '12/4/2026 8:10 PM', '567', '-a----']);
  assert.deepEqual(table.rowKinds, ['dir', 'file']);

  const json = formatTerminalOutput('{"ok":true,"count":2}', {
    command: 'echo',
    cwd: null,
    exitCode: 0,
  });
  assert.equal(json.blocks[0].kind, 'json');
  assert.deepEqual(json.blocks[0].value, { ok: true, count: 2 });

  const summary = formatTerminalOutput(
    'scanning ./app ...\nscanned 6 functions in 3 files\nstored 6 functions in 2 files in ./fnscope.db',
    { command: 'fnscope scan .', cwd: null, exitCode: 0 }
  );
  const metrics = summary.blocks.find((block) => block.kind === 'metrics');
  assert.ok(metrics, 'fnscope scan gets metrics');
  assert.deepEqual(
    metrics.items.map((item) => `${item.label}=${item.value}`),
    ['Functions=6', 'Files=2']
  );
  const details = summary.blocks.find((block) => block.kind === 'keyValue');
  assert.ok(details, 'store path is a detail row');
  assert.equal(details.entries[0].value, './fnscope.db');

  const genericTable = formatTerminalOutput(
    'NAME   READY   STATUS\n----   -----   ------\nweb    1       Running',
    { command: 'kubectl get pods', cwd: null, exitCode: 0 }
  );
  const kubernetes = genericTable.blocks.find((block) => block.kind === 'table');
  assert.ok(kubernetes, 'generic aligned columns become a table');
  assert.deepEqual(kubernetes.columns.map((column) => column.label), ['NAME', 'READY', 'STATUS']);
  assert.deepEqual(kubernetes.rows[0], ['web', '1', 'Running']);

  const failure = formatTerminalOutput('error: cannot open file', {
    command: 'cat missing.txt',
    cwd: null,
    exitCode: 1,
  });
  assert.equal(failure.blocks[0].tone, 'err');
  assert.equal(stripAnsi('\u001b[31mred\u001b[0m'), 'red');
});

test('terminal suggestions rank history and skip exact commands', () => {
  assert.deepEqual(suggestCommands('cl', [], ['clear', 'cls', 'cd']), ['clear', 'cls']);
  assert.deepEqual(suggestCommands('git', ['git status'], ['git diff']), [
    'git status',
    'git diff',
  ]);
  assert.deepEqual(suggestCommands('clear', [], ['clear', 'cls']), []);
  assert.deepEqual(suggestCommands('c', ['clear', 'cargo test'], ['cd'], 2), [
    'cargo test',
    'clear',
  ]);
  assert.deepEqual(suggestCommands('', ['clear'], ['clear']), []);
});

test('every project preset fills the stack and keeps the typed fields', () => {
  assert.equal(PROJECT_PRESETS.length, 4);
  const base = { path: './demo', name: 'demo', language: '', framework: '', database: '', notes: 'orders API' };
  for (const preset of PROJECT_PRESETS) {
    const applied = applyPreset(base, preset);
    assert.equal(applied.language, preset.language);
    assert.equal(applied.framework, preset.framework);
    assert.equal(applied.database, preset.database);
    assert.equal(applied.path, './demo');
    assert.equal(applied.name, 'demo');
    assert.equal(applied.notes, 'orders API');
  }
  assert.deepEqual(
    PROJECT_PRESETS.map((preset) => preset.label),
    [
      'TypeScript + NestJS + Prisma',
      'Python + FastAPI + SQLAlchemy',
      'Go + Gin',
      'Rust + Axum',
    ]
  );
});

test('freeform stack values survive edits and are never rejected', () => {
  const rust = applyPreset(
    { path: './demo', name: 'demo', language: '' },
    PROJECT_PRESETS[3]
  );
  const edited = { ...rust, database: 'SurrealDB' };
  assert.deepEqual(validateBlueprintDraft(edited), {});
  assert.equal(buildCreatePayload(edited).database, 'SurrealDB');
  assert.equal(buildCreatePayload(edited).framework, 'Axum');

  const unknown = { path: './x', name: 'x', language: 'Elixir', framework: 'Phoenix', database: 'None' };
  assert.deepEqual(validateBlueprintDraft(unknown), {});
  assert.equal(buildCreatePayload(unknown).language, 'Elixir');
});

test('blank path, name or language is rejected field by field', () => {
  const errors = validateBlueprintDraft({ path: '  ', name: '', language: '\t' });
  assert.deepEqual(Object.keys(errors).sort(), ['language', 'name', 'path']);
  assert.ok(errors.path && errors.name && errors.language);
  assert.deepEqual(validateBlueprintDraft({ path: './demo', name: 'demo', language: 'Go' }), {});
});

test('project names must be one normal folder component', () => {
  for (const name of ['../escape', 'a/b', 'a\\b', '.', '..', '   ']) {
    assert.equal(isSafeProjectName(name), false, `"${name}" should be unsafe`);
  }
  assert.equal(isSafeProjectName('demo'), true);
  assert.equal(isSafeProjectName(' my-api '), true);
  const errors = validateBlueprintDraft({ path: './x', name: '../escape', language: 'Go' });
  assert.ok(errors.name);
  assert.equal(errors.path, undefined);
});

test('create payload trims values and omits empty optional fields', () => {
  const payload = buildCreatePayload({
    path: ' ./demo ',
    name: ' demo ',
    language: 'TypeScript',
    framework: '  ',
    database: '',
    notes: ' orders API ',
  });
  assert.deepEqual(payload, {
    path: './demo',
    name: 'demo',
    language: 'TypeScript',
    notes: 'orders API',
  });
  assert.equal('framework' in payload, false);
  assert.equal('database' in payload, false);
  assert.deepEqual(
    normalizeBlueprintDraft({ path: './demo', name: 'demo', language: 'Go' }),
    { path: './demo', name: 'demo', language: 'Go' }
  );
});

test('an empty scope list is a welcome state, not a legacy fallback', () => {
  assert.deepEqual(normalizeScopeList({ scopes: [], defaultScope: '' }), {
    scopes: [],
    defaultScope: 'default',
  });
  assert.deepEqual(normalizeScopeList([]), { scopes: [], defaultScope: 'default' });
  assert.equal(
    normalizeScopeList({ scopes: [], defaultScope: 'project-1' }).defaultScope,
    'project-1'
  );
  const single = normalizeScopeList({
    scopes: [{ id: 'project-1', label: 'demo', available: true, functionCount: 0 }],
    defaultScope: 'project-1',
  });
  assert.equal(single.scopes.length, 1);
  assert.equal(single.defaultScope, 'project-1');
  assert.throws(() => normalizeScopeList({ ok: true }), /scope list/);
});

rmSync(outDir, { recursive: true, force: true });
console.log('UI_TEST_OK');

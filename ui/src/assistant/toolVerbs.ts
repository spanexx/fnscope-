/** Canonical tool-verb names shared by stream formatting and tests. */

const VERB_MAP: Record<string, string> = {
  read: 'Read',
  'code.run': 'Code',
  code_run: 'Code',
  'workspace.read_file': 'Read',
  'workspace.readfile': 'Read',
  'workspace.getfunction': 'Read',
  getfunction: 'Read',
  edit: 'Edit',
  patch: 'Edit',
  multiedit: 'Edit',
  'workspace.patch_file': 'Edit',
  write: 'Write',
  'workspace.write_file': 'Write',
  grep: 'Grep',
  rg: 'Grep',
  'workspace.search_file': 'Grep',
  search_file: 'Grep',
  bash: 'Shell',
  shell: 'Shell',
  terminal: 'Shell',
  'terminal.run': 'Shell',
  'terminal.send': 'Shell',
  'terminal.close': 'Shell',
  send: 'Shell',
  blueprint: 'Blueprint',
  thought: 'Thought',
  thoughtsummary: 'Thought',
  task: 'Task',
  tasks: 'Tasks',
  todo_write: 'Tasks',
  todowrite: 'Tasks',
  focus: 'Focus',
  discover: 'Discover',
  screen: 'Screen',
  ui: 'Screen',
  app: 'Screen',
  list: 'List',
  find: 'Find',
  glob: 'Find',
  fetch: 'Fetch',
  webfetch: 'Fetch',
  scan: 'Scan',
  generate: 'Generate',
  invoke: 'Invoke',
  flow: 'Flow',
  search: 'Search',
  'workspace.searchfunctions': 'Search',
  diagnostics: 'Diagnostics',
  action: 'Action',
};

/** Maps one raw verb token onto its display verb, including namespaced tails. */
export function canonicalVerb(word: string): string | null {
  const key = word.trim().toLowerCase();
  if (!key) return null;
  const mapped = VERB_MAP[key];
  if (mapped) return mapped;
  // Namespaced fallbacks such as `workspace.searchFunctions` arrive lowercase.
  if (key.includes('.')) {
    const tail = key.split('.').pop() ?? '';
    if (VERB_MAP[tail]) return VERB_MAP[tail];
  }
  return null;
}

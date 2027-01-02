/** Read-only watcher tool catalog and namespace toggle rules. */
import type {} from './types';

/**
 * Tools a watcher may use by default: every one only reads the project. The
 * server enforces the same allowlist; the settings grid renders this catalog
 * and a new profile starts with all of them checked.
 */
export const READ_ONLY_WATCHER_TOOLS: string[] = [
  'goal.get',
  'goal.list',
  'skill.get',
  'skill.list',
  'blueprint.listSchemas',
  'blueprint.listDrafts',
  'blueprint.getSchema',
  'blueprint.getDraft',
  'blueprint.checkBlueprint',
  'workspace.searchFunctions',
  'workspace.getFunction',
  'workspace.read_file',
  'workspace.search_file',
  'workspace.list_dir',
  'workspace.traceSymbol',
  'plan.list',
  'plan.get',
  'strategy.list',
  'strategy.get',
  'annotation.list',
];

/**
 * Tools that can change the workspace or the blueprint. They stay visible in
 * the grid but locked: a watcher is read-only by design, so the UI never lets
 * one be granted.
 */
export const MUTATING_WATCHER_TOOLS: string[] = [
  'workspace.write_file',
  'workspace.patch_file',
  'workspace.scanProject',
  'workspace.generateCode',
  'workspace.applyFix',
  'workspace.invokeFn',
  'flow.run',
  'task',
  'terminal.run',
  'terminal.send',
  'terminal.close',
  'blueprint.upsertSchema',
  'blueprint.upsertDraft',
  'blueprint.upsertEdge',
  'blueprint.wireEdge',
  'blueprint.deleteSchema',
  'blueprint.deleteDraft',
  'goal.proposeEdit',
  'plan.upsert',
  'plan.delete',
  'strategy.select',
  'change.preview',
  'annotation.note',
  'annotation.reply',
  'annotation.setStatus',
  'annotation.markInProgress',
];

/** One namespace group of read-only watcher tools, counted from the live catalog. */
export interface WatcherToolGroup {
  namespace: string;
  label: string;
  tools: string[];
  count: number;
}

/** Groups read-only tools by their `namespace.tool` prefix without hardcoding counts. */
export function watcherToolGroups(
  tools: readonly string[] = READ_ONLY_WATCHER_TOOLS
): WatcherToolGroup[] {
  const order: string[] = [];
  const buckets = new Map<string, string[]>();
  for (const raw of tools) {
    const tool = raw.trim();
    if (!tool) continue;
    const namespace = tool.includes('.') ? tool.slice(0, tool.indexOf('.')) : tool;
    let bucket = buckets.get(namespace);
    if (!bucket) {
      bucket = [];
      buckets.set(namespace, bucket);
      order.push(namespace);
    }
    if (!bucket.includes(tool)) bucket.push(tool);
  }
  return order.map((namespace) => {
    const bucket = buckets.get(namespace) ?? [];
    return {
      namespace,
      label: `${namespace}.*`,
      tools: bucket,
      count: bucket.length,
    };
  });
}

/** Only registered read-only tools survive; duplicates and mutating names drop. */
export function sanitizeWatcherTools(
  tools: readonly string[],
  catalog: readonly string[] = READ_ONLY_WATCHER_TOOLS
): string[] {
  const allowed = new Set(catalog);
  const out: string[] = [];
  for (const raw of tools) {
    const tool = raw.trim();
    if (!tool || !allowed.has(tool) || out.includes(tool)) continue;
    out.push(tool);
  }
  return out;
}

/** Live count of allowed read-only tools (never includes mutating entries). */
export function countAllowedWatcherTools(
  allowed: readonly string[],
  catalog: readonly string[] = READ_ONLY_WATCHER_TOOLS
): number {
  return sanitizeWatcherTools(allowed, catalog).length;
}

/** True when every tool in one namespace group is allowed. */
export function watcherNamespaceAllowed(
  allowed: readonly string[],
  namespace: string,
  catalog: readonly string[] = READ_ONLY_WATCHER_TOOLS
): boolean {
  const group = watcherToolGroups(catalog).find((entry) => entry.namespace === namespace);
  if (!group) return false;
  const picked = new Set(sanitizeWatcherTools(allowed, catalog));
  return group.tools.every((tool) => picked.has(tool));
}

/** Adds or removes every read-only tool in one namespace group. */
export function toggleWatcherNamespace(
  allowed: readonly string[],
  namespace: string,
  catalog: readonly string[] = READ_ONLY_WATCHER_TOOLS
): string[] {
  const group = watcherToolGroups(catalog).find((entry) => entry.namespace === namespace);
  if (!group) return sanitizeWatcherTools(allowed, catalog);
  const picked = sanitizeWatcherTools(allowed, catalog);
  const allOn = group.tools.every((tool) => picked.includes(tool));
  if (allOn) {
    return picked.filter((tool) => !group.tools.includes(tool));
  }
  // Preserve catalog order so payloads stay deterministic across toggles.
  const wanted = new Set([...picked, ...group.tools]);
  return catalog.filter((tool) => wanted.has(tool));
}

/** Adds or removes one individual tool while keeping the read-only invariant. */
export function toggleWatcherTool(
  allowed: readonly string[],
  tool: string,
  catalog: readonly string[] = READ_ONLY_WATCHER_TOOLS
): string[] {
  if (!catalog.includes(tool)) return sanitizeWatcherTools(allowed, catalog);
  const picked = sanitizeWatcherTools(allowed, catalog);
  if (picked.includes(tool)) return picked.filter((entry) => entry !== tool);
  const wanted = new Set([...picked, tool]);
  return catalog.filter((entry) => wanted.has(entry));
}

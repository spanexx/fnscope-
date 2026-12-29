import type {
  ApiEndpoint,
  ApiScenario,
  AuthProfile,
  LoadReport,
  ScenarioReport,
} from './types';

/** Compact live summary sent with every assistant turn while the workbench is mounted. */
let activeNote = '';
const listeners = new Set<() => void>();

function publish(note: string): void {
  if (note === activeNote) return;
  activeNote = note;
  for (const listener of listeners) listener();
}

export function setWorkbenchContext(note: string): void {
  publish(note);
}

export function clearWorkbenchContext(): void {
  publish('');
}

export function workbenchContextNote(): string {
  return activeNote;
}

/** Subscribe to workbench open/close changes so the Live Operator can drop stale focus. */
export function subscribeWorkbenchContext(listener: () => void): () => void {
  listeners.add(listener);
  return () => {
    listeners.delete(listener);
  };
}

/** What the user is currently looking at / editing in the workbench. */
export interface WorkbenchSelection {
  endpointId: string;
  endpointDirty: boolean;
  endpointCreating: boolean;
  draftMethod: string;
  draftPath: string;
  draftBodyChars: number;
  scenarioId: string;
  stepId: string;
  scenarioDirty: boolean;
}

export const EMPTY_WORKBENCH_SELECTION: WorkbenchSelection = {
  endpointId: '',
  endpointDirty: false,
  endpointCreating: false,
  draftMethod: '',
  draftPath: '',
  draftBodyChars: 0,
  scenarioId: '',
  stepId: '',
  scenarioDirty: false,
};

let activeSelection: WorkbenchSelection = EMPTY_WORKBENCH_SELECTION;
const selectionListeners = new Set<() => void>();

/** Merge one tab's selection state; no-op when every value already matches. */
export function setWorkbenchSelection(patch: Partial<WorkbenchSelection>): void {
  const next = { ...activeSelection, ...patch };
  const keys = Object.keys(next) as Array<keyof WorkbenchSelection>;
  if (keys.every((key) => next[key] === activeSelection[key])) return;
  activeSelection = next;
  for (const listener of selectionListeners) listener();
}

export function getWorkbenchSelection(): WorkbenchSelection {
  return activeSelection;
}

export function subscribeWorkbenchSelection(listener: () => void): () => void {
  selectionListeners.add(listener);
  return () => {
    selectionListeners.delete(listener);
  };
}

export interface WorkbenchContextInput {
  scopeLabel: string;
  tab: string;
  baseUrl: string;
  variables: Record<string, string>;
  endpoints: ApiEndpoint[];
  scenarios: ApiScenario[];
  authProfiles: AuthProfile[];
  reports: Record<string, ScenarioReport>;
  loadReport: LoadReport | null;
  liveOperatorEnabled: boolean;
  selection?: WorkbenchSelection;
}

/** Upper bound for the compact live context; full details stay behind api.listWorkbench. */
export const MAX_WORKBENCH_CONTEXT_CHARS = 2400;
const MAX_ENDPOINTS = 30;
const MAX_SCENARIOS = 15;
const MAX_STEPS_IN_INDEX = 8;

/** Collapses whitespace and bounds one string before it enters the prompt. */
function clip(value: string, max: number): string {
  const clean = value.replace(/\s+/g, ' ').trim();
  return clean.length > max ? `${clean.slice(0, max - 1)}\u2026` : clean;
}

/** One-line endpoint index entry: id, method, path, name. */
function endpointLine(endpoint: ApiEndpoint): string[] {
  return [endpoint.id, endpoint.method, endpoint.path, clip(endpoint.name, 40)];
}

/** One-line scenario index entry: id, name, step chain (never full bodies/assertions). */
function scenarioLine(scenario: ApiScenario): string[] {
  const chain = scenario.steps
    .slice(0, MAX_STEPS_IN_INDEX)
    .map((step) => `${step.method} ${step.path}`)
    .join(' > ');
  const rest = scenario.steps.length > MAX_STEPS_IN_INDEX ? ` > +${scenario.steps.length - MAX_STEPS_IN_INDEX}` : '';
  return [scenario.id, clip(scenario.name, 48), `${scenario.steps.length} steps: ${chain}${rest}`];
}

/**
 * Builds a bounded, secret-free live index of the workbench. Full endpoint and
 * scenario bodies are fetched on demand via api.listWorkbench({ endpointId }/
 * { scenarioId }) so the prompt grows by summary lines, not by record size.
 */
export function buildWorkbenchContext(input: WorkbenchContextInput): string {
  const { scopeLabel, tab, baseUrl, variables, endpoints, scenarios, authProfiles, reports, loadReport, selection } = input;
  const sel = selection ?? EMPTY_WORKBENCH_SELECTION;
  const onEndpoints = tab === 'endpoints';
  const onScenarios = tab === 'scenarios';
  const activeScenarioId = sel.scenarioId || scenarios[0]?.id || '';
  const activeReport = activeScenarioId ? reports[activeScenarioId] : undefined;
  const failedStep = activeReport?.steps.find((step) => step.state === 'failed');

  const payload: Record<string, unknown> = {
    open: true,
    scope: clip(scopeLabel, 48),
    tab,
    baseUrl,
    vars: Object.fromEntries(Object.entries(variables).slice(0, 20).map(([key, value]) => [key, clip(value, 120)])),
    sel: onEndpoints
      ? {
          endpointId: sel.endpointId || null,
          dirty: sel.endpointDirty,
          creating: sel.endpointCreating || undefined,
          draft:
            sel.endpointDirty || sel.endpointCreating
              ? { method: sel.draftMethod, path: clip(sel.draftPath, 120), bodyChars: sel.draftBodyChars }
              : undefined,
        }
      : onScenarios
        ? { scenarioId: sel.scenarioId || null, stepId: sel.stepId || null, dirty: sel.scenarioDirty }
        : {},
    counts: { endpoints: endpoints.length, scenarios: scenarios.length, auth: authProfiles.length },
    endpoints: endpoints.slice(0, MAX_ENDPOINTS).map(endpointLine),
    scenarios: scenarios.slice(0, MAX_SCENARIOS).map(scenarioLine),
    auth: authProfiles.slice(0, 10).map((profile) => [profile.id, profile.name, profile.kind]),
  };
  if (endpoints.length > MAX_ENDPOINTS) {
    payload.endpointNote = `+${endpoints.length - MAX_ENDPOINTS} more; call api.listWorkbench`;
  }
  if (scenarios.length > MAX_SCENARIOS) {
    payload.scenarioNote = `+${scenarios.length - MAX_SCENARIOS} more; call api.listWorkbench`;
  }
  if (activeReport) {
    payload.report = {
      scenarioId: activeScenarioId,
      ok: activeReport.ok,
      passed: activeReport.passedSteps,
      total: activeReport.totalSteps,
      failedStep: failedStep
        ? `${failedStep.method} ${failedStep.path}: ${clip(failedStep.error ?? 'failed', 120)}`
        : undefined,
      ms: Math.round(activeReport.durationMs),
    };
  }
  if (loadReport) {
    payload.load = {
      verdict: loadReport.verdict,
      users: loadReport.simulatedUsers,
      rps: Math.round(loadReport.rps),
      p99Ms: Math.round(loadReport.p99Ms),
      failed: loadReport.failed,
    };
  }
  const header =
    'API workbench live context (you are in the API workbench; use api.* tools instead of shell curl; saved records change live, unsaved drafts need Save): ';
  const text = `${header}${JSON.stringify(payload)}`;
  if (text.length <= MAX_WORKBENCH_CONTEXT_CHARS) return text;
  return `${text.slice(0, MAX_WORKBENCH_CONTEXT_CHARS - 40)}\u2026 (truncated; call api.listWorkbench)`;
}

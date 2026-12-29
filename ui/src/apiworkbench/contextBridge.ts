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
  resetWorkbenchSelection();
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

function publishSelection(next: WorkbenchSelection): void {
  const keys = Object.keys(next) as Array<keyof WorkbenchSelection>;
  if (keys.every((key) => next[key] === activeSelection[key])) return;
  activeSelection = next;
  for (const listener of selectionListeners) listener();
}

/** Merge one tab's selection state; undefined values are ignored, not dropped. */
export function setWorkbenchSelection(patch: Partial<WorkbenchSelection>): void {
  const clean: Partial<WorkbenchSelection> = {};
  for (const key of Object.keys(patch) as Array<keyof WorkbenchSelection>) {
    const value = patch[key];
    if (value !== undefined) {
      (clean as Record<string, unknown>)[key] = value;
    }
  }
  publishSelection({ ...activeSelection, ...clean });
}

export function resetWorkbenchSelection(): void {
  publishSelection({ ...EMPTY_WORKBENCH_SELECTION });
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
const MAX_AUTH = 10;
const MAX_VARS = 20;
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
  const rest =
    scenario.steps.length > MAX_STEPS_IN_INDEX
      ? ` > +${scenario.steps.length - MAX_STEPS_IN_INDEX}`
      : '';
  return [scenario.id, clip(scenario.name, 48), `${scenario.steps.length} steps: ${chain}${rest}`];
}

const CONTEXT_HEADER =
  'API workbench live context (you are in the API workbench; use api.* tools instead of shell curl; saved records change live, unsaved drafts need Save): ';

interface ContextCaps {
  endpoints: number;
  scenarios: number;
  auth: number;
  vars: number;
  report: boolean;
  load: boolean;
}

/**
 * Builds a bounded, secret-free live index of the workbench. Truncation is
 * structural (array caps + optional report/load) so the JSON stays parseable;
 * full bodies stay on demand via api.listWorkbench({ endpointId }/{ scenarioId }).
 */
export function buildWorkbenchContext(input: WorkbenchContextInput): string {
  const { scopeLabel, tab, baseUrl, variables, endpoints, scenarios, authProfiles, reports, loadReport, selection } = input;
  const sel = selection ?? EMPTY_WORKBENCH_SELECTION;
  const onEndpoints = tab === 'endpoints';
  const onScenarios = tab === 'scenarios';
  const activeScenarioId = sel.scenarioId || scenarios[0]?.id || '';
  const activeReport = activeScenarioId ? reports[activeScenarioId] : undefined;
  const failedStep = activeReport?.steps.find((step) => step.state === 'failed');
  const variableEntries = Object.entries(variables);

  const caps: ContextCaps = {
    endpoints: Math.min(endpoints.length, MAX_ENDPOINTS),
    scenarios: Math.min(scenarios.length, MAX_SCENARIOS),
    auth: Math.min(authProfiles.length, MAX_AUTH),
    vars: Math.min(variableEntries.length, MAX_VARS),
    report: Boolean(activeReport),
    load: Boolean(loadReport),
  };

  const compose = (current: ContextCaps): string => {
    const payload: Record<string, unknown> = {
      open: true,
      scope: clip(scopeLabel, 48),
      tab,
      baseUrl,
      vars: Object.fromEntries(
        variableEntries.slice(0, current.vars).map(([key, value]) => [key, clip(value, 120)]),
      ),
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
      endpoints: endpoints.slice(0, current.endpoints).map(endpointLine),
      scenarios: scenarios.slice(0, current.scenarios).map(scenarioLine),
      auth: authProfiles.slice(0, current.auth).map((profile) => [profile.id, profile.name, profile.kind]),
    };
    if (current.endpoints < endpoints.length) {
      payload.endpointNote = `+${endpoints.length - current.endpoints} more; call api.listWorkbench`;
    }
    if (current.scenarios < scenarios.length) {
      payload.scenarioNote = `+${scenarios.length - current.scenarios} more; call api.listWorkbench`;
    }
    if (current.vars < variableEntries.length) {
      payload.varNote = `+${variableEntries.length - current.vars} more`;
    }
    if (current.auth < authProfiles.length) {
      payload.authNote = `+${authProfiles.length - current.auth} more`;
    }
    if (current.report && activeReport) {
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
    if (current.load && loadReport) {
      payload.load = {
        verdict: loadReport.verdict,
        users: loadReport.simulatedUsers,
        rps: Math.round(loadReport.rps),
        p99Ms: Math.round(loadReport.p99Ms),
        failed: loadReport.failed,
      };
    }
    return `${CONTEXT_HEADER}${JSON.stringify(payload)}`;
  };

  let text = compose(caps);
  // Shrink structurally, never slicing JSON mid-token.
  while (text.length > MAX_WORKBENCH_CONTEXT_CHARS) {
    if (caps.load) caps.load = false;
    else if (caps.report) caps.report = false;
    else if (caps.endpoints > 0) caps.endpoints = Math.max(0, caps.endpoints - Math.max(1, Math.floor(caps.endpoints / 4)));
    else if (caps.scenarios > 0) caps.scenarios = Math.max(0, caps.scenarios - Math.max(1, Math.floor(caps.scenarios / 4)));
    else if (caps.vars > 0) caps.vars = Math.max(0, caps.vars - Math.max(1, Math.floor(caps.vars / 4)));
    else if (caps.auth > 0) caps.auth = Math.max(0, caps.auth - Math.max(1, Math.floor(caps.auth / 4)));
    else break;
    text = compose(caps);
  }
  return text;
}

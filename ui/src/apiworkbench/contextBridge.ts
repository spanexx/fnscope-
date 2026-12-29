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

export interface WorkbenchContextInput {
  tab: string;
  baseUrl: string;
  variables: Record<string, string>;
  endpoints: ApiEndpoint[];
  scenarios: ApiScenario[];
  authProfiles: AuthProfile[];
  reports: Record<string, ScenarioReport>;
  loadReport: LoadReport | null;
  liveOperatorEnabled: boolean;
}

/** Builds a bounded, secret-free description of the workbench state the user can see. */
export function buildWorkbenchContext(input: WorkbenchContextInput): string {
  const { tab, baseUrl, variables, endpoints, scenarios, authProfiles, reports, loadReport, liveOperatorEnabled } = input;
  const reportSummary: Record<string, unknown> = {};
  for (const scenario of scenarios) {
    const report = reports[scenario.id];
    if (!report) continue;
    reportSummary[scenario.name] = {
      ok: report.ok,
      passedSteps: report.passedSteps,
      failedSteps: report.failedSteps,
      skippedSteps: report.skippedSteps,
      assertionsPassed: report.assertionsPassed,
      assertionsFailed: report.assertionsFailed,
      durationMs: Math.round(report.durationMs),
      steps: report.steps.map((step) => ({
        name: step.name,
        method: step.method,
        path: step.path,
        state: step.state,
        status: step.status,
        durationMs: Math.round(step.durationMs),
        error: step.error,
        assertions: step.assertions.map((item) => `${item.label} ${item.ok ? 'ok' : 'fail'}`),
        captures: step.captures,
      })),
    };
  }
  const payload = {
    open: true,
    liveOperatorEnabled,
    activeTab: tab,
    baseUrl,
    variables,
    endpoints: endpoints.map((endpoint) => ({
      id: endpoint.id,
      name: endpoint.name,
      method: endpoint.method,
      path: endpoint.path,
      authProfileId: endpoint.authProfileId ?? null,
      headerCount: endpoint.headers.length,
      bodyChars: endpoint.body.length,
    })),
    scenarios: scenarios.map((scenario) => ({
      id: scenario.id,
      name: scenario.name,
      description: scenario.description,
      steps: scenario.steps.map((step) => ({
        id: step.id,
        name: step.name,
        method: step.method,
        path: step.path,
        authProfileId: step.authProfileId ?? null,
        body: step.body.slice(0, 400),
        captures: step.captures,
        assertions: step.assertions.map((item) => ({
          kind: item.kind,
          path: item.path,
          op: item.op,
          expected: item.expected,
        })),
      })),
    })),
    authProfiles: authProfiles.map((profile) => ({
      id: profile.id,
      name: profile.name,
      kind: profile.kind,
      secretSet: profile.secretSet,
    })),
    lastScenarioReports: reportSummary,
    lastLoadReport: loadReport
      ? {
          verdict: loadReport.verdict,
          simulatedUsers: loadReport.simulatedUsers,
          requestedUsers: loadReport.requestedUsers,
          concurrency: loadReport.concurrency,
          rps: Math.round(loadReport.rps),
          p99Ms: Math.round(loadReport.p99Ms),
          failed: loadReport.failed,
          summary: loadReport.summary,
        }
      : null,
  };
  const text = `API workbench live context (use api.* tools to manage and run it): ${JSON.stringify(payload)}`;
  return text.length > 7000 ? `${text.slice(0, 6990)}…` : text;
}

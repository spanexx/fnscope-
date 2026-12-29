export interface ApiHeader {
  key: string;
  value: string;
  enabled: boolean;
}

export interface ApiRequestSpec {
  method: string;
  path: string;
  headers: ApiHeader[];
  body: string;
  authProfileId?: string | null;
}

export interface ApiEndpoint extends ApiRequestSpec {
  id: string;
  name: string;
  description: string;
  createdAt?: string;
  updatedAt?: string;
}

export interface ApiAssertion {
  id: string;
  kind: string;
  path: string;
  op: string;
  expected: unknown;
  label: string;
}

export interface ScenarioCapture {
  name: string;
  from: string;
}

export interface ScenarioStep extends ApiRequestSpec {
  id: string;
  name: string;
  captures: ScenarioCapture[];
  assertions: ApiAssertion[];
}

export interface ApiScenario {
  id: string;
  name: string;
  description: string;
  steps: ScenarioStep[];
  createdAt?: string;
  updatedAt?: string;
}

export interface AuthProfile {
  id: string;
  name: string;
  kind: string;
  header?: string | null;
  queryParam?: string | null;
  secretSet?: boolean;
}

export interface ResponseHeader {
  key: string;
  value: string;
}

export interface HttpOutcome {
  ok: boolean;
  method: string;
  url: string;
  status: number | null;
  statusText: string;
  headers: ResponseHeader[];
  body: string;
  bodyJson: unknown;
  durationMs: number;
  sizeBytes: number;
  error: string | null;
}

export interface AssertionResult {
  id: string;
  label: string;
  ok: boolean;
  expected: unknown;
  actual: unknown;
  message: string;
}

export interface StepReport {
  id: string;
  name: string;
  method: string;
  path: string;
  state: 'done' | 'failed' | 'skipped';
  status: number | null;
  durationMs: number;
  response: HttpOutcome | null;
  captures: Record<string, string>;
  missingCaptures: string[];
  assertions: AssertionResult[];
  error: string | null;
}

export interface ScenarioReport {
  scenarioId: string;
  name: string;
  ok: boolean;
  durationMs: number;
  totalSteps: number;
  passedSteps: number;
  failedSteps: number;
  skippedSteps: number;
  assertionsPassed: number;
  assertionsFailed: number;
  variables: Record<string, string>;
  steps: StepReport[];
}

export interface LoadBucket {
  tMs: number;
  requests: number;
  failures: number;
  avgMs: number;
}

export interface LoadReport {
  ok: boolean;
  requestedUsers: number;
  simulatedUsers: number;
  concurrency: number;
  durationMs: number;
  rps: number;
  succeeded: number;
  failed: number;
  transportErrors: number;
  statusCounts: Record<string, number>;
  p50Ms: number;
  p95Ms: number;
  p99Ms: number;
  maxMs: number;
  verdict: string;
  summary: string;
  advice: string;
  buckets: LoadBucket[];
  error: string | null;
}

export interface LoadPayload {
  baseUrl: string;
  variables: Record<string, string>;
  request: ApiRequestSpec;
  virtualUsers: number;
  concurrency: number;
  durationMs: number;
  rampMs: number;
}

export interface HistoryEntry {
  id: string;
  kind: 'send' | 'scenario' | 'load';
  label: string;
  ok: boolean;
  status: string;
  durationMs: number;
  at: string;
}

export const HTTP_METHODS = ['GET', 'POST', 'PUT', 'PATCH', 'DELETE', 'HEAD', 'OPTIONS'];

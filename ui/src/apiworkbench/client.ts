import type {
  ApiEndpoint,
  ApiRequestSpec,
  ApiScenario,
  AuthProfile,
  HttpOutcome,
  LoadPayload,
  LoadReport,
  ScenarioReport,
} from './types';

function base(scopeId: string): string {
  return `/api/scopes/${encodeURIComponent(scopeId)}/api`;
}

async function parse<T>(response: Response): Promise<T> {
  const text = await response.text();
  let payload: unknown = null;
  try {
    payload = text ? JSON.parse(text) : null;
  } catch {
    payload = null;
  }
  if (!response.ok) {
    const message =
      payload && typeof payload === 'object' && 'error' in payload
        ? String((payload as { error: unknown }).error)
        : text || `Request failed with ${response.status}`;
    throw new Error(message);
  }
  return payload as T;
}

async function jsonRequest<T>(url: string, method: string, body?: unknown): Promise<T> {
  const response = await fetch(url, {
    method,
    headers: body === undefined ? undefined : { 'Content-Type': 'application/json' },
    body: body === undefined ? undefined : JSON.stringify(body),
  });
  return parse<T>(response);
}

export async function listEndpoints(scopeId: string): Promise<ApiEndpoint[]> {
  const result = await jsonRequest<{ endpoints: ApiEndpoint[] }>(`${base(scopeId)}/endpoints`, 'GET');
  return result.endpoints ?? [];
}

export async function saveEndpoint(scopeId: string, endpoint: ApiEndpoint): Promise<ApiEndpoint> {
  if (endpoint.id) {
    return jsonRequest<ApiEndpoint>(`${base(scopeId)}/endpoints/${encodeURIComponent(endpoint.id)}`, 'PUT', endpoint);
  }
  return jsonRequest<ApiEndpoint>(`${base(scopeId)}/endpoints`, 'POST', endpoint);
}

export async function deleteEndpoint(scopeId: string, id: string): Promise<void> {
  await jsonRequest(`${base(scopeId)}/endpoints/${encodeURIComponent(id)}`, 'DELETE');
}

export async function listScenarios(scopeId: string): Promise<ApiScenario[]> {
  const result = await jsonRequest<{ scenarios: ApiScenario[] }>(`${base(scopeId)}/scenarios`, 'GET');
  return result.scenarios ?? [];
}

export async function saveScenario(scopeId: string, scenario: ApiScenario): Promise<ApiScenario> {
  if (scenario.id) {
    return jsonRequest<ApiScenario>(`${base(scopeId)}/scenarios/${encodeURIComponent(scenario.id)}`, 'PUT', scenario);
  }
  return jsonRequest<ApiScenario>(`${base(scopeId)}/scenarios`, 'POST', scenario);
}

export async function deleteScenario(scopeId: string, id: string): Promise<void> {
  await jsonRequest(`${base(scopeId)}/scenarios/${encodeURIComponent(id)}`, 'DELETE');
}

export async function listAuthProfiles(scopeId: string): Promise<AuthProfile[]> {
  const result = await jsonRequest<{ profiles: AuthProfile[] }>(`${base(scopeId)}/auth`, 'GET');
  return result.profiles ?? [];
}

export async function saveAuthProfile(
  scopeId: string,
  profile: Partial<AuthProfile> & { secret?: string },
): Promise<AuthProfile> {
  if (profile.id) {
    return jsonRequest<AuthProfile>(`${base(scopeId)}/auth/${encodeURIComponent(profile.id)}`, 'PUT', profile);
  }
  return jsonRequest<AuthProfile>(`${base(scopeId)}/auth`, 'POST', profile);
}

export async function deleteAuthProfile(scopeId: string, id: string): Promise<void> {
  await jsonRequest(`${base(scopeId)}/auth/${encodeURIComponent(id)}`, 'DELETE');
}

export async function sendRequest(
  scopeId: string,
  request: ApiRequestSpec,
  baseUrl: string,
  variables: Record<string, string>,
): Promise<HttpOutcome> {
  return jsonRequest<HttpOutcome>(`${base(scopeId)}/send`, 'POST', {
    request,
    baseUrl,
    variables,
  });
}

export async function runScenario(
  scopeId: string,
  scenarioId: string,
  baseUrl: string,
  variables: Record<string, string>,
): Promise<ScenarioReport> {
  return jsonRequest<ScenarioReport>(
    `${base(scopeId)}/scenarios/${encodeURIComponent(scenarioId)}/run`,
    'POST',
    { baseUrl, variables, stopOnFailure: true },
  );
}

export async function runLoad(scopeId: string, payload: LoadPayload): Promise<LoadReport> {
  return jsonRequest<LoadReport>(`${base(scopeId)}/load`, 'POST', payload);
}

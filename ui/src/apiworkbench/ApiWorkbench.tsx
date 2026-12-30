import React, { useCallback, useEffect, useMemo, useRef, useState, useSyncExternalStore } from 'react';
import AuthDialog from './AuthDialog';
import EndpointsTab from './EndpointsTab';
import HistoryTab from './HistoryTab';
import LoadTab from './LoadTab';
import ScenariosTab from './ScenariosTab';
import WorkbenchHeader, { type WorkbenchTab } from './WorkbenchHeader';
import WorkbenchTabs from './WorkbenchTabs';
import * as client from './client';
import { getUiState, setUiState, subscribeUiState } from '../state/uiState';
import { buildWorkbenchContext, clearWorkbenchContext, getWorkbenchSelection, resetWorkbenchSelection, setWorkbenchContext, subscribeWorkbenchSelection } from './contextBridge';
import type {
  ApiEndpoint,
  ApiRequestSpec,
  ApiScenario,
  AuthProfile,
  HistoryEntry,
  HttpOutcome,
  LoadPayload,
  LoadReport,
  ScenarioReport,
  ScenarioStep,
} from './types';
import { formatMs } from './ui';

interface Props {
  scopeId: string;
  scopeLabel: string;
  onClose: () => void;
}

function readJson<T>(key: string, fallback: T): T {
  try {
    const raw = window.localStorage.getItem(key);
    return raw ? (JSON.parse(raw) as T) : fallback;
  } catch {
    return fallback;
  }
}

function stamp(): string {
  return new Date().toLocaleTimeString('en-US', { hour12: false });
}

function fingerprint(endpoints: ApiEndpoint[], scenarios: ApiScenario[], auth: AuthProfile[]): string {
  return JSON.stringify([
    endpoints.map((item) => [item.id, item.updatedAt, item.name, item.method, item.path]),
    scenarios.map((item) => [item.id, item.updatedAt, item.name, item.steps.length]),
    auth.map((item) => [item.id, item.name, item.kind, item.secretSet, item.updatedAt]),
  ]);
}

/** Full-screen API workbench: endpoints, scenarios, load, history and the live operator assistant. */
export default function ApiWorkbench({ scopeId, scopeLabel, onClose }: Props) {
  const [tab, setTab] = useState<WorkbenchTab>('endpoints');
  const ui = useSyncExternalStore(subscribeUiState, getUiState, getUiState);
  const workbenchSelection = useSyncExternalStore(subscribeWorkbenchSelection, getWorkbenchSelection, getWorkbenchSelection);
  const liveOperatorOn = ui.liveOperatorEnabled;
  const [endpoints, setEndpoints] = useState<ApiEndpoint[]>([]);
  const [scenarios, setScenarios] = useState<ApiScenario[]>([]);
  const [authProfiles, setAuthProfiles] = useState<AuthProfile[]>([]);
  const [activeScenarioId, setActiveScenarioId] = useState('');
  const [reports, setReports] = useState<Record<string, ScenarioReport>>({});
  const [scenarioRunning, setScenarioRunning] = useState(false);
  const [authOpen, setAuthOpen] = useState(false);
  const [history, setHistory] = useState<HistoryEntry[]>([]);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);
  const [loadReport, setLoadReport] = useState<LoadReport | null>(null);
  const [lastVerdict, setLastVerdict] = useState<{ ok: boolean; text: string } | null>(null);
  const baseKey = `fnscope.api.baseUrl.${scopeId}`;
  const varsKey = `fnscope.api.vars.${scopeId}`;
  const [baseUrl, setBaseUrl] = useState(() => window.localStorage.getItem(baseKey) || 'http://127.0.0.1:3000');
  const [variables, setVariables] = useState<Record<string, string>>(() => readJson(varsKey, {}));
  const lastServerKey = useRef('');
  useEffect(() => {
    setBaseUrl(window.localStorage.getItem(baseKey) || 'http://127.0.0.1:3000');
    setVariables(readJson(varsKey, {}));
    resetWorkbenchSelection();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [scopeId]);

  useEffect(() => {
    if (!getUiState().liveOperatorEnabled) setUiState({ liveOperatorEnabled: true });
    document.documentElement.dataset.apiWorkbench = 'true';
    return () => {
      delete document.documentElement.dataset.apiWorkbench;
    };
  }, []);

  useEffect(() => { window.localStorage.setItem(baseKey, baseUrl); }, [baseKey, baseUrl]);

  useEffect(() => { window.localStorage.setItem(varsKey, JSON.stringify(variables)); }, [varsKey, variables]);

  useEffect(() => {
    let cancelled = false;
    setLoading(true);
    setError(null);
    Promise.all([
      client.listEndpoints(scopeId),
      client.listScenarios(scopeId),
      client.listAuthProfiles(scopeId),
    ])
      .then(([loadedEndpoints, loadedScenarios, loadedAuth]) => {
        if (cancelled) return;
        lastServerKey.current = fingerprint(loadedEndpoints, loadedScenarios, loadedAuth);
        setEndpoints(loadedEndpoints);
        setScenarios(loadedScenarios);
        setAuthProfiles(loadedAuth);
        setActiveScenarioId((current) =>
          current && loadedScenarios.some((item) => item.id === current)
            ? current
            : loadedScenarios[0]?.id ?? '',
        );
      })
      .catch((err: unknown) => {
        if (!cancelled) setError(err instanceof Error ? err.message : String(err));
      })
      .finally(() => {
        if (!cancelled) setLoading(false);
      });
    return () => {
      cancelled = true;
    };
  }, [scopeId]);

  // While the workbench is open, pick up records the Live Operator created or edited live.
  useEffect(() => {
    let cancelled = false;
    const timer = window.setInterval(() => {
      Promise.all([
        client.listEndpoints(scopeId),
        client.listScenarios(scopeId),
        client.listAuthProfiles(scopeId),
      ])
        .then(([nextEndpoints, nextScenarios, nextAuth]) => {
          if (cancelled) return;
          const next = fingerprint(nextEndpoints, nextScenarios, nextAuth);
          if (next === lastServerKey.current) return;
          lastServerKey.current = next;
          setEndpoints(nextEndpoints);
          setScenarios(nextScenarios);
          setAuthProfiles(nextAuth);
          setActiveScenarioId((current) =>
            current && nextScenarios.some((item) => item.id === current)
              ? current
              : nextScenarios[0]?.id ?? '',
          );
        })
        .catch(() => undefined);
    }, 2500);
    return () => {
      cancelled = true;
      window.clearInterval(timer);
    };
  }, [scopeId]);

  const pushHistory = useCallback((entry: Omit<HistoryEntry, 'id' | 'at'>) => {
    setHistory((current) => [
      { ...entry, id: `h_${Date.now()}_${Math.random().toString(16).slice(2, 6)}`, at: stamp() },
      ...current,
    ].slice(0, 100));
  }, []);

  const saveEndpoint = useCallback(async (endpoint: ApiEndpoint) => {
    const saved = await client.saveEndpoint(scopeId, endpoint);
    lastServerKey.current = '';
    setEndpoints((current) => {
      const exists = current.some((item) => item.id === saved.id);
      return exists ? current.map((item) => (item.id === saved.id ? saved : item)) : [saved, ...current];
    });
    return saved;
  }, [scopeId]);

  const deleteEndpoint = useCallback(async (id: string) => {
    await client.deleteEndpoint(scopeId, id);
    lastServerKey.current = '';
    setEndpoints((current) => current.filter((item) => item.id !== id));
  }, [scopeId]);

  const saveScenario = useCallback(async (scenario: ApiScenario) => {
    const saved = await client.saveScenario(scopeId, scenario);
    lastServerKey.current = '';
    setScenarios((current) => {
      const exists = current.some((item) => item.id === saved.id);
      return exists ? current.map((item) => (item.id === saved.id ? saved : item)) : [saved, ...current];
    });
    setActiveScenarioId(saved.id);
    return saved;
  }, [scopeId]);

  const deleteScenario = useCallback(async (scenario: ApiScenario) => {
    await client.deleteScenario(scopeId, scenario.id);
    lastServerKey.current = '';
    setScenarios((current) => {
      const next = current.filter((item) => item.id !== scenario.id);
      setActiveScenarioId((active) => (active === scenario.id ? next[0]?.id ?? '' : active));
      return next;
    });
  }, [scopeId]);

  const createScenario = useCallback(async () => {
    try {
      const saved = await client.saveScenario(scopeId, { id: '', name: 'New scenario', description: '', steps: [] });
      lastServerKey.current = '';
      setScenarios((current) => [saved, ...current]);
      setActiveScenarioId(saved.id);
      setTab('scenarios');
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    }
  }, [scopeId]);

  const patchScenario = useCallback((scenario: ApiScenario) => {
    setScenarios((current) => current.map((item) => (item.id === scenario.id ? scenario : item)));
  }, []);

  const send = useCallback(async (spec: ApiRequestSpec): Promise<HttpOutcome> => {
    const outcome = await client.sendRequest(scopeId, spec, baseUrl, variables);
    pushHistory({
      kind: 'send',
      label: `${spec.method} ${spec.path}`,
      ok: outcome.ok && (outcome.status ?? 500) < 400,
      status: outcome.ok ? String(outcome.status ?? '') : 'error',
      durationMs: outcome.durationMs,
    });
    return outcome;
  }, [baseUrl, pushHistory, scopeId, variables]);

  const runScenario = useCallback(async (scenario: ApiScenario) => {
    setScenarioRunning(true);
    setError(null);
    setReports((current) => {
      const next = { ...current };
      delete next[scenario.id];
      return next;
    });
    try {
      const startedAt = Date.now();
      const report = await client.runScenario(scopeId, scenario.id, baseUrl, variables);
      // Keep the running sweep visible briefly even for millisecond-fast local runs.
      const remaining = 650 - (Date.now() - startedAt);
      if (remaining > 0) await new Promise((resolve) => window.setTimeout(resolve, remaining));
      setReports((current) => ({ ...current, [scenario.id]: report }));
      setLastVerdict({ ok: report.ok, text: `${report.ok ? 'PASS' : 'FAIL'} ${report.passedSteps}/${report.totalSteps} · ${formatMs(report.durationMs)}` });
      setVariables((current) => {
        const next = { ...current };
        for (const [key, value] of Object.entries(report.variables)) {
          if (key !== 'baseUrl') next[key] = value;
        }
        return next;
      });
      pushHistory({
        kind: 'scenario',
        label: scenario.name,
        ok: report.ok,
        status: `${report.ok ? 'pass' : 'fail'} ${report.passedSteps}/${report.totalSteps}`,
        durationMs: report.durationMs,
      });
    } finally {
      setScenarioRunning(false);
    }
  }, [baseUrl, pushHistory, scopeId, variables]);

  const runStep = useCallback(async (step: ScenarioStep): Promise<HttpOutcome> => {
    const outcome = await client.sendRequest(
      scopeId,
      { method: step.method, path: step.path, headers: step.headers, body: step.body, authProfileId: step.authProfileId ?? null },
      baseUrl,
      variables,
    );
    pushHistory({
      kind: 'send',
      label: `${step.method} ${step.path}`,
      ok: outcome.ok && (outcome.status ?? 500) < 400,
      status: outcome.ok ? String(outcome.status ?? '') : 'error',
      durationMs: outcome.durationMs,
    });
    return outcome;
  }, [baseUrl, pushHistory, scopeId, variables]);

  const runLoad = useCallback(async (payload: LoadPayload): Promise<LoadReport> => {
    const report = await client.runLoad(scopeId, payload);
    setLoadReport(report);
    pushHistory({
      kind: 'load',
      label: `${payload.request.method} ${payload.request.path}`,
      ok: report.ok,
      status: `${report.verdict} · ${Math.round(report.rps)} rps`,
      durationMs: report.durationMs,
    });
    return report;
  }, [pushHistory, scopeId]);

  const activeScenario = useMemo(
    () => scenarios.find((scenario) => scenario.id === activeScenarioId) ?? null,
    [activeScenarioId, scenarios],
  );
  const activeAuthNames = authProfiles.map((profile) => profile.name).slice(0, 2).join(' · ');

  useEffect(() => {
    if (loading || error) { setWorkbenchContext(''); return; }
    setWorkbenchContext(
      buildWorkbenchContext({
        scopeLabel,
        tab,
        baseUrl,
        variables,
        endpoints,
        scenarios,
        authProfiles,
        reports,
        loadReport,
        liveOperatorEnabled: liveOperatorOn,
        selection: workbenchSelection,
      }),
    );
  }, [scopeLabel, tab, baseUrl, variables, endpoints, scenarios, authProfiles, reports, loadReport, liveOperatorOn, workbenchSelection, loading, error]);

  useEffect(() => () => clearWorkbenchContext(), []);

  return (
    <div className="api-shell fixed inset-0 z-[130] flex flex-col text-ink" data-api-workbench>
      <WorkbenchHeader
        scopeLabel={scopeLabel}
        baseUrl={baseUrl}
        onBaseUrl={setBaseUrl}
        authLabel={authProfiles.length ? activeAuthNames || 'Auth' : 'Auth profiles'}
        onOpenAuth={() => setAuthOpen(true)}
        liveOperatorOn={liveOperatorOn}
        onToggleLiveOperator={() => setUiState({ liveOperatorEnabled: !getUiState().liveOperatorEnabled })}
        onClose={onClose}
        running={scenarioRunning}
      />
      {error ? (
        <div className="api-enter shrink-0 border-b border-err/40 bg-err/[0.08] px-4 py-2 text-[12px] text-err" data-workbench-error>
          {error}
        </div>
      ) : null}
      {loading ? (
        <div className="flex flex-1 items-center justify-center gap-2 text-[12.5px] text-muted">
          <span className="h-4 w-4 animate-spin rounded-full border-2 border-accent border-t-transparent" aria-hidden="true" />
          Loading the API workbench…
        </div>
      ) : (
        <>
          <div className="flex min-h-0 flex-1 flex-col">
            {tab === 'endpoints' ? (
              <EndpointsTab
                tabs={<WorkbenchTabs tab={tab} onTab={setTab} />}
                endpoints={endpoints}
                scenarios={scenarios}
                reports={reports}
                activeScenarioId={activeScenarioId}
                authProfiles={authProfiles}
                variables={variables}
                baseUrl={baseUrl}
                onVariablesChange={setVariables}
                onSaveEndpoint={saveEndpoint}
                onDeleteEndpoint={deleteEndpoint}
                onSelectScenario={(id) => {
                  setActiveScenarioId(id);
                  setTab('scenarios');
                }}
                onNewScenario={() => void createScenario()}
                onSend={send}
                onOpenAuth={() => setAuthOpen(true)}
              />
            ) : null}
            {tab === 'scenarios' ? (
              <ScenariosTab
                tabs={<WorkbenchTabs tab={tab} onTab={setTab} />}
                scenarios={scenarios}
                active={activeScenario}
                reports={reports}
                authProfiles={authProfiles}
                variables={variables}
                baseUrl={baseUrl}
                running={scenarioRunning}
                onVariablesChange={setVariables}
                onSelect={setActiveScenarioId}
                onNew={() => void createScenario()}
                onPatch={patchScenario}
                onSave={saveScenario}
                onDelete={deleteScenario}
                onRun={runScenario}
                onRunStep={runStep}
                onReset={() => {
                  if (!activeScenarioId) return;
                  setReports((current) => {
                    const next = { ...current };
                    delete next[activeScenarioId];
                    return next;
                  });
                }}
              />
            ) : null}
            {tab === 'load' ? (
              <LoadTab
                tabs={<WorkbenchTabs tab={tab} onTab={setTab} />}
                endpoints={endpoints}
                authProfiles={authProfiles}
                variables={variables}
                baseUrl={baseUrl}
                onRunLoad={runLoad}
              />
            ) : null}
            {tab === 'history' ? <HistoryTab tabs={<WorkbenchTabs tab={tab} onTab={setTab} />} entries={history} onClear={() => setHistory([])} /> : null}
          </div>
        </>
      )}
      <footer className="flex h-8 shrink-0 items-center gap-3 border-t border-line/60 bg-surface/55 px-4 font-mono text-[10.5px] text-faint backdrop-blur">
        <span className="inline-flex items-center gap-1.5">
          <span className="h-1.5 w-1.5 rounded-full bg-ok shadow-[0_0_6px_rgb(var(--ok)/0.65)]" aria-hidden="true" />
          Local only
        </span>
        <span className="truncate">
          {history[0]
            ? `${history[0].kind} ${history[0].label} ${history[0].status} · ${formatMs(history[0].durationMs)}`
            : 'no requests yet'}
        </span>
        <span className="ml-auto hidden items-center gap-3 lg:inline-flex">
          {lastVerdict ? (
            <span className={`api-pop inline-flex items-center gap-1.5 rounded-full border px-2.5 py-0.5 text-[10.5px] font-semibold ${lastVerdict.ok ? 'border-ok/40 bg-ok/10 text-ok' : 'border-err/40 bg-err/10 text-err'}`}>
              {lastVerdict.text}
            </span>
          ) : null}
          <span className="hidden xl:inline">virtual users = one HTTP request each · secrets stay server-side</span>
        </span>
      </footer>
      <AuthDialog
        open={authOpen}
        scopeId={scopeId}
        profiles={authProfiles}
        onClose={() => setAuthOpen(false)}
        onSaved={(profile) => {
          lastServerKey.current = '';
          setAuthProfiles((current) => {
            const exists = current.some((item) => item.id === profile.id);
            return exists ? current.map((item) => (item.id === profile.id ? profile : item)) : [profile, ...current];
          });
        }}
        onDeleted={(id) => {
          lastServerKey.current = '';
          setAuthProfiles((current) => current.filter((item) => item.id !== id));
        }}
      />
    </div>
  );
}

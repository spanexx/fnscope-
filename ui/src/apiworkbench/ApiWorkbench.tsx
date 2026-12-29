import React, { useCallback, useEffect, useMemo, useState } from 'react';
import { KeyRound, Waypoints, X } from 'lucide-react';
import AuthDialog from './AuthDialog';
import EndpointsTab from './EndpointsTab';
import HistoryTab from './HistoryTab';
import LoadTab from './LoadTab';
import ScenariosTab from './ScenariosTab';
import * as client from './client';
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
import { accentButtonClass, formatMs } from './ui';

interface Props {
  scopeId: string;
  scopeLabel: string;
  onClose: () => void;
}

type Tab = 'endpoints' | 'scenarios' | 'load' | 'history';
const TABS: Array<{ id: Tab; label: string }> = [
  { id: 'endpoints', label: 'Endpoints' },
  { id: 'scenarios', label: 'Scenarios' },
  { id: 'load', label: 'Load' },
  { id: 'history', label: 'History' },
];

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

/** Full-screen API workbench: endpoints, scenarios, load simulation and history. */
export default function ApiWorkbench({ scopeId, scopeLabel, onClose }: Props) {
  const [tab, setTab] = useState<Tab>('endpoints');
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

  const baseKey = `fnscope.api.baseUrl.${scopeId}`;
  const varsKey = `fnscope.api.vars.${scopeId}`;
  const [baseUrl, setBaseUrl] = useState(() => window.localStorage.getItem(baseKey) || 'http://127.0.0.1:3000');
  const [variables, setVariables] = useState<Record<string, string>>(() => readJson(varsKey, {}));

  useEffect(() => {
    const storedBase = window.localStorage.getItem(baseKey) || 'http://127.0.0.1:3000';
    setBaseUrl(storedBase);
    setVariables(readJson(varsKey, {}));
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [scopeId]);

  useEffect(() => {
    window.localStorage.setItem(baseKey, baseUrl);
  }, [baseKey, baseUrl]);

  useEffect(() => {
    window.localStorage.setItem(varsKey, JSON.stringify(variables));
  }, [varsKey, variables]);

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

  const pushHistory = useCallback((entry: Omit<HistoryEntry, 'id' | 'at'>) => {
    setHistory((current) => [
      { ...entry, id: `h_${Date.now()}_${Math.random().toString(16).slice(2, 6)}`, at: stamp() },
      ...current,
    ].slice(0, 100));
  }, []);

  const saveEndpoint = useCallback(async (endpoint: ApiEndpoint) => {
    const saved = await client.saveEndpoint(scopeId, endpoint);
    setEndpoints((current) => {
      const exists = current.some((item) => item.id === saved.id);
      return exists ? current.map((item) => (item.id === saved.id ? saved : item)) : [saved, ...current];
    });
    return saved;
  }, [scopeId]);

  const deleteEndpoint = useCallback(async (id: string) => {
    await client.deleteEndpoint(scopeId, id);
    setEndpoints((current) => current.filter((item) => item.id !== id));
  }, [scopeId]);

  const saveScenario = useCallback(async (scenario: ApiScenario) => {
    const saved = await client.saveScenario(scopeId, scenario);
    setScenarios((current) => {
      const exists = current.some((item) => item.id === saved.id);
      return exists ? current.map((item) => (item.id === saved.id ? saved : item)) : [saved, ...current];
    });
    setActiveScenarioId(saved.id);
    return saved;
  }, [scopeId]);

  const deleteScenario = useCallback(async (scenario: ApiScenario) => {
    await client.deleteScenario(scopeId, scenario.id);
    setScenarios((current) => {
      const next = current.filter((item) => item.id !== scenario.id);
      setActiveScenarioId((active) => (active === scenario.id ? next[0]?.id ?? '' : active));
      return next;
    });
  }, [scopeId]);

  const createScenario = useCallback(async () => {
    try {
      const saved = await client.saveScenario(scopeId, {
        id: '',
        name: 'New scenario',
        description: '',
        steps: [],
      });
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
    try {
      const report = await client.runScenario(scopeId, scenario.id, baseUrl, variables);
      setReports((current) => ({ ...current, [scenario.id]: report }));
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
      {
        method: step.method,
        path: step.path,
        headers: step.headers,
        body: step.body,
        authProfileId: step.authProfileId ?? null,
      },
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

  return (
    <div className="fixed inset-0 z-[88] flex flex-col bg-bg text-ink" data-api-workbench>
      <header className="flex h-12 shrink-0 items-center gap-3 border-b border-line bg-surface px-3">
        <div className="flex items-center gap-2">
          <Waypoints className="h-5 w-5 text-accent" aria-hidden="true" />
          <span className="font-serif text-[17px] font-semibold tracking-[-0.01em] text-ink">fnscope</span>
          <span className="rounded-md border border-line bg-panel px-2 py-1 text-[11.5px] font-medium text-muted">
            {scopeLabel}
          </span>
        </div>
        <nav className="ml-2 flex items-center gap-1 rounded-lg border border-line bg-bg p-1" aria-label="API workbench tabs">
          {TABS.map((item) => (
            <button
              key={item.id}
              type="button"
              onClick={() => setTab(item.id)}
              data-api-tab={item.id}
              className={`rounded-md px-3 py-1.5 text-[12px] font-medium transition-colors ${
                tab === item.id ? 'bg-surface text-ink shadow-sm' : 'text-muted hover:text-ink'
              }`}
            >
              {item.label}
            </button>
          ))}
        </nav>
        <div className="ml-auto flex items-center gap-2">
          <label className="hidden items-center gap-1.5 rounded-md border border-line bg-bg px-2 py-1 text-[10.5px] text-faint lg:flex">
            Base
            <input
              className="w-[190px] bg-transparent font-mono text-[11px] text-ink outline-none"
              value={baseUrl}
              onChange={(event) => setBaseUrl(event.target.value)}
              placeholder="http://127.0.0.1:3000"
              aria-label="Base URL"
              data-base-url
            />
          </label>
          <button
            type="button"
            onClick={() => setAuthOpen(true)}
            className="inline-flex items-center gap-1.5 rounded-md border border-line bg-bg px-2 py-1.5 text-[11.5px] text-muted hover:text-ink"
            data-open-auth
          >
            <KeyRound className="h-3.5 w-3.5 text-accent" aria-hidden="true" />
            {authProfiles.length ? activeAuthNames || 'Auth' : 'Auth'}
            {authProfiles.length > 2 ? ` +${authProfiles.length - 2}` : ''}
          </button>
          <button
            type="button"
            onClick={onClose}
            aria-label="Close API workbench"
            className="rounded-md p-1.5 text-muted hover:bg-raised hover:text-ink"
            data-close-workbench
          >
            <X className="h-4 w-4" aria-hidden="true" />
          </button>
        </div>
      </header>
      {error ? (
        <div className="shrink-0 border-b border-err/40 bg-err/10 px-4 py-2 text-[12px] text-err" data-workbench-error>
          {error}
        </div>
      ) : null}
      {loading ? (
        <div className="flex flex-1 items-center justify-center text-[12.5px] text-muted">Loading the API workbench…</div>
      ) : (
        <>
          {tab === 'endpoints' ? (
            <EndpointsTab
              endpoints={endpoints}
              scenarios={scenarios}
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
              endpoints={endpoints}
              authProfiles={authProfiles}
              variables={variables}
              baseUrl={baseUrl}
              onRunLoad={runLoad}
            />
          ) : null}
          {tab === 'history' ? <HistoryTab entries={history} onClear={() => setHistory([])} /> : null}
        </>
      )}
      <footer className="flex h-7 shrink-0 items-center gap-3 border-t border-line bg-surface px-3 font-mono text-[10.5px] text-faint">
        <span>Local only</span>
        <span>·</span>
        <span className="truncate">
          {history[0]
            ? `${history[0].kind} ${history[0].label} ${history[0].status} · ${formatMs(history[0].durationMs)}`
            : 'no requests yet'}
        </span>
        <span className="ml-auto hidden sm:inline">virtual users = one HTTP request each · secrets stay server-side</span>
      </footer>
      <AuthDialog
        open={authOpen}
        scopeId={scopeId}
        profiles={authProfiles}
        onClose={() => setAuthOpen(false)}
        onSaved={(profile) => {
          setAuthProfiles((current) => {
            const exists = current.some((item) => item.id === profile.id);
            return exists ? current.map((item) => (item.id === profile.id ? profile : item)) : [profile, ...current];
          });
        }}
        onDeleted={(id) => setAuthProfiles((current) => current.filter((item) => item.id !== id))}
      />
    </div>
  );
}

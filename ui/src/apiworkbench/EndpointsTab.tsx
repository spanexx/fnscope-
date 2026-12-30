import React, { useEffect, useMemo, useState } from 'react';
import { Check, Play, Plus, Save, Search, Send, Trash2, X } from 'lucide-react';
import type { ApiEndpoint, ApiHeader, ApiRequestSpec, ApiScenario, AuthProfile, HttpOutcome, ScenarioReport } from './types';
import { HTTP_METHODS } from './types';
import ResponseView from './ResponseView';
import VariablesPanel from './VariablesPanel';
import { setWorkbenchSelection } from './contextBridge';
import { ResizeHandle, useResizableColumns } from './resizable';
import { AuthLock, EmptyHint, IconAction, MethodBadge, RailScroll, fieldClass } from './ui';

interface Props {
  tabs?: React.ReactNode;
  endpoints: ApiEndpoint[];
  scenarios: ApiScenario[];
  reports: Record<string, ScenarioReport>;
  activeScenarioId: string;
  authProfiles: AuthProfile[];
  variables: Record<string, string>;
  baseUrl: string;
  onVariablesChange: (next: Record<string, string>) => void;
  onSaveEndpoint: (endpoint: ApiEndpoint) => Promise<ApiEndpoint>;
  onDeleteEndpoint: (id: string) => Promise<void>;
  onSelectScenario: (id: string) => void;
  onNewScenario: () => void;
  onSend: (spec: ApiRequestSpec) => Promise<HttpOutcome>;
  onOpenAuth: () => void;
}

type Draft = ApiEndpoint;
const EMPTY: Draft = { id: '', name: '', description: '', method: 'GET', path: '/', headers: [], body: '', authProfileId: '' };
const TABS = ['Params', 'Auth', 'Headers', 'Body', 'Tests'] as const;
type BuilderTab = (typeof TABS)[number];

function toSpec(draft: Draft): ApiRequestSpec {
  return { method: draft.method, path: draft.path, headers: draft.headers, body: draft.body, authProfileId: draft.authProfileId || null };
}

/** Saved endpoints on the left, request builder in the middle, live response on the right. */
export default function EndpointsTab({
  tabs, endpoints, scenarios, reports, activeScenarioId, authProfiles, variables, baseUrl,
  onVariablesChange, onSaveEndpoint, onDeleteEndpoint, onSelectScenario, onNewScenario, onSend, onOpenAuth,
}: Props) {
  const [selectedId, setSelectedId] = useState('');
  const [draft, setDraft] = useState<Draft>(EMPTY);
  const [dirty, setDirty] = useState(false);
  const [creating, setCreating] = useState(false);
  const [filter, setFilter] = useState('');
  const [tab, setTab] = useState<BuilderTab>('Body');
  const [response, setResponse] = useState<HttpOutcome | null>(null);
  const [sending, setSending] = useState(false);
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [note, setNote] = useState<string | null>(null);
  const [confirmDelete, setConfirmDelete] = useState(false);
  const cols = useResizableColumns();

  useEffect(() => {
    setWorkbenchSelection({
      endpointId: creating ? '' : selectedId,
      endpointDirty: dirty,
      endpointCreating: creating,
      draftMethod: draft.method,
      draftPath: draft.path,
      draftBodyChars: draft.body.length,
    });
  }, [creating, selectedId, dirty, draft.method, draft.path, draft.body]);

  const applyEndpoint = (endpoint: ApiEndpoint) => {
    setSelectedId(endpoint.id);
    setCreating(false);
    setDraft({ ...endpoint, headers: endpoint.headers ?? [], authProfileId: endpoint.authProfileId ?? '' });
    setDirty(false);
    setConfirmDelete(false);
    setError(null);
    setNote(null);
    setResponse(null);
  };

  useEffect(() => {
    if (creating || dirty) return;
    if (selectedId && endpoints.some((endpoint) => endpoint.id === selectedId)) return;
    if (endpoints.length > 0) applyEndpoint(endpoints[0]);
    else if (!selectedId) setDraft(EMPTY);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [endpoints]);

  const update = (patch: Partial<Draft>) => {
    setDraft((current) => ({ ...current, ...patch }));
    setDirty(true);
    setNote(null);
  };

  const startNew = () => {
    setSelectedId('');
    setCreating(true);
    setDraft(EMPTY);
    setDirty(false);
    setResponse(null);
    setError(null);
    setNote(null);
    setConfirmDelete(false);
  };

  const save = async () => {
    if (!draft.path.trim()) return setError('A request path is required.');
    setSaving(true);
    setError(null);
    try {
      const saved = await onSaveEndpoint({ ...draft, name: draft.name.trim() || `${draft.method} ${draft.path}` });
      setDraft({ ...saved, headers: saved.headers ?? [], authProfileId: saved.authProfileId ?? '' });
      setSelectedId(saved.id);
      setCreating(false);
      setDirty(false);
      setNote('Saved');
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setSaving(false);
    }
  };

  const remove = async () => {
    if (!draft.id) return;
    if (!confirmDelete) return setConfirmDelete(true);
    try {
      const remaining = endpoints.filter((endpoint) => endpoint.id !== draft.id);
      await onDeleteEndpoint(draft.id);
      if (remaining.length > 0) applyEndpoint(remaining[0]);
      else startNew();
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    }
  };

  const send = async () => {
    if (!draft.path.trim()) return setError('A request path is required.');
    setSending(true);
    setError(null);
    try {
      setResponse(await onSend(toSpec(draft)));
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
      setResponse(null);
    } finally {
      setSending(false);
    }
  };

  const headers: ApiHeader[] = draft.headers;
  const setHeaders = (next: ApiHeader[]) => update({ headers: next });
  const filtered = useMemo(() => {
    const needle = filter.trim().toLowerCase();
    if (!needle) return endpoints;
    return endpoints.filter((endpoint) => `${endpoint.method} ${endpoint.path} ${endpoint.name}`.toLowerCase().includes(needle));
  }, [endpoints, filter]);
  const activeAuth = authProfiles.find((profile) => profile.id === draft.authProfileId);
  const curlSpec = toSpec(draft);
  const workflowScenario = scenarios.find((item) => item.id === activeScenarioId) ?? scenarios[0] ?? null;
  const workflowReport = workflowScenario ? reports[workflowScenario.id] ?? null : null;
  const workflowCapture = workflowReport
    ? Object.entries(workflowReport.steps.reduce<Record<string, string>>((all, step) => ({ ...all, ...step.captures }), {}))[0] ?? null
    : null;

  return (
    <div className="grid min-h-0 flex-1" style={{ gridTemplateColumns: `${cols.left}px minmax(0,1fr) ${cols.right}px` }} data-endpoints-tab>
      <aside className="api-rail relative flex min-h-0 flex-col gap-2.5 overflow-y-auto p-3 [scrollbar-width:none] [&::-webkit-scrollbar]:hidden">
        {tabs}
        <div className="relative shrink-0">
          <Search className="pointer-events-none absolute left-2.5 top-1/2 h-3.5 w-3.5 -translate-y-1/2 text-faint" aria-hidden="true" />
          <input className={`${fieldClass} !pl-8`} placeholder="Filter routes…" value={filter} onChange={(event) => setFilter(event.target.value)} aria-label="Filter endpoints" />
        </div>
        <section className="flex min-h-0 flex-col" data-api-endpoints-routes-section>
          <div className="flex shrink-0 items-center justify-between px-1">
            <p className="api-label">Routes</p>
            <IconAction label="New endpoint" size="sm" variant="ghost" onClick={startNew} data-new-endpoint>
              <Plus className="h-3.5 w-3.5" aria-hidden="true" />
            </IconAction>
          </div>
          <RailScroll maxHeightClass="max-h-[260px]" dataRailScroll="routes">
            <div className="flex flex-col gap-0.5" data-endpoint-list>
              {filtered.map((endpoint) => (
                <button
                  key={endpoint.id}
                  type="button"
                  onClick={() => applyEndpoint(endpoint)}
                  data-endpoint-row={endpoint.id}
                  className={`api-enter api-rail-row flex items-center gap-2 py-1.5 text-left transition-colors ${
                    endpoint.id === selectedId && !creating ? 'api-rail-row-active' : 'rounded-r-[8px] hover:bg-raised/50'
                  }`}
                >
                  <MethodBadge method={endpoint.method} />
                  <span className="min-w-0 flex-1 truncate font-mono text-[11.5px] text-ink">{endpoint.path}</span>
                  {endpoint.authProfileId ? <AuthLock title="Requires auth profile" /> : null}
                </button>
              ))}
              {filtered.length === 0 ? <EmptyHint>No endpoints yet. Use + to create one.</EmptyHint> : null}
            </div>
          </RailScroll>
        </section>
        <section className="api-divider mt-1 flex min-h-0 shrink-0 flex-col pt-3" data-api-endpoints-scenarios-section>
          <div className="flex shrink-0 items-center justify-between px-1">
            <p className="api-label">Scenarios</p>
            <IconAction label="New scenario" size="sm" variant="ghost" onClick={onNewScenario}>
              <Plus className="h-3.5 w-3.5" aria-hidden="true" />
            </IconAction>
          </div>
          <RailScroll maxHeightClass="max-h-[150px]" dataRailScroll="scenarios" className="mt-1">
            <div className="flex flex-col gap-0.5">
              {scenarios.map((scenario) => (
                <button
                  key={scenario.id}
                  type="button"
                  onClick={() => onSelectScenario(scenario.id)}
                  className="flex items-center justify-between gap-2 rounded-[7px] px-2 py-1.5 text-left text-[12px] text-ink transition-colors hover:bg-raised/50"
                >
                  <span className="truncate">{scenario.name}</span>
                  <span className="font-mono text-[10px] text-faint">{scenario.steps.length} steps</span>
                </button>
              ))}
            </div>
          </RailScroll>
        </section>
        <section className="api-divider mt-1 flex min-h-0 shrink-0 flex-col pt-3" data-api-endpoints-variables-section>
          <RailScroll maxHeightClass="max-h-[220px]" dataRailScroll="variables">
            <VariablesPanel baseUrl={baseUrl} variables={variables} onChange={onVariablesChange} />
          </RailScroll>
        </section>
        <ResizeHandle side="left" active={cols.dragging === 'left'} onPointerDown={cols.startLeft} onDoubleClick={cols.resetLeft} />
      </aside>

      <section className="api-pane flex min-h-0 flex-col">
        <div className="api-pane-head flex shrink-0 flex-wrap items-center gap-2 px-3 py-2.5">
          <select
            className={`${fieldClass} shrink-0 font-mono text-[11px] font-bold`}
            style={{ width: 96 }}
            value={draft.method}
            onChange={(event) => update({ method: event.target.value })}
            aria-label="HTTP method"
            data-method-select
          >
            {HTTP_METHODS.map((method) => <option key={method} value={method}>{method}</option>)}
          </select>
          <input
            className={`${fieldClass} min-w-[150px] flex-1 font-mono`}
            value={draft.path}
            onChange={(event) => update({ path: event.target.value })}
            placeholder="/rooms or {{baseUrl}}/bookStay"
            aria-label="Request path"
            data-path-input
          />
          <div className="api-group flex items-center gap-1">
            <IconAction label="Save endpoint" variant="ghost" onClick={() => void save()} loading={saving} data-save-endpoint>
              <Save className="h-4 w-4" aria-hidden="true" />
            </IconAction>
            {draft.id ? (
              <IconAction
                label={confirmDelete ? 'Confirm delete endpoint' : 'Delete endpoint'}
                variant={confirmDelete ? 'danger' : 'default'}
                onClick={() => void remove()}
              >
                <Trash2 className="h-4 w-4" aria-hidden="true" />
              </IconAction>
            ) : null}
            <IconAction label="Send request" variant="primary" onClick={() => void send()} loading={sending} data-send-request>
              <Send className="h-4 w-4" aria-hidden="true" />
            </IconAction>
          </div>
        </div>
        <div className="flex shrink-0 flex-wrap items-center gap-2 border-b border-line/45 px-3 py-1.5">
          <input className={`${fieldClass} max-w-[230px]`} value={draft.name} onChange={(event) => update({ name: event.target.value })} placeholder="Request name" aria-label="Endpoint name" />
          <input className={`${fieldClass} min-w-[140px] flex-1`} value={draft.description} onChange={(event) => update({ description: event.target.value })} placeholder="Short description" aria-label="Endpoint description" />
          {note ? <Check className="h-4 w-4 text-ok api-pop" aria-label="Saved" data-save-note><title>Saved</title></Check> : null}
          {dirty ? <span className="h-2 w-2 rounded-full bg-warn" title="Unsaved changes" aria-label="Unsaved changes" /> : null}
        </div>
        <div className="flex shrink-0 items-center gap-4 border-b border-line px-3">
          {TABS.map((item) => (
            <button
              key={item}
              type="button"
              onClick={() => setTab(item)}
              className="api-tab api-tab-text"
              data-active={tab === item ? 'true' : 'false'}
            >
              {item}
              {item === 'Body' && draft.body.trim() ? <span className="ml-1.5 inline-block h-1.5 w-1.5 rounded-full bg-accent align-middle" /> : null}
              {item === 'Auth' && activeAuth ? <span className="ml-1.5 inline-block h-1.5 w-1.5 rounded-full bg-accent align-middle" /> : null}
            </button>
          ))}
        </div>
        <div className="min-h-0 flex-1 overflow-auto p-3">
          {error ? <p className="api-enter api-banner-error mb-2 px-3 py-2 text-[12px]" data-endpoint-error>{error}</p> : null}
          {tab === 'Params' ? (
            <div className="api-card flex flex-col gap-3 p-4 text-[12px] text-muted">
              <p>Base URL comes from the top bar; <code className="font-mono text-accent">{'{{baseUrl}}'}</code> and captured variables resolve before sending.</p>
              <div className="api-code p-3 font-mono text-[11.5px] text-ink">
                {(draft.path.startsWith('http') ? draft.path : `${baseUrl.replace(/\/$/, '')}/${draft.path.replace(/^\//, '')}`) || '(no URL)'}
              </div>
              <p>Query parameters can be written directly in the path, for example <code className="font-mono">/rooms?status=available</code>.</p>
            </div>
          ) : null}
          {tab === 'Auth' ? (
            <div className="api-card flex max-w-[420px] flex-col gap-3 p-4">
              <label className="flex flex-col gap-1 text-[11px] text-muted">
                Auth profile
                <select className={fieldClass} value={draft.authProfileId ?? ''} onChange={(event) => update({ authProfileId: event.target.value })} data-auth-select>
                  <option value="">No auth</option>
                  {authProfiles.map((profile) => (
                    <option key={profile.id} value={profile.id}>{profile.name} ({profile.kind}{profile.secretSet ? '' : ', no secret'})</option>
                  ))}
                </select>
              </label>
              <p className="text-[11.5px] text-muted">Secrets stay server-side and are injected at send time.</p>
            </div>
          ) : null}
          {tab === 'Headers' ? (
            <div className="flex max-w-[640px] flex-col gap-2">
              {headers.map((header, index) => (
                <div key={index} className="grid grid-cols-[20px_1fr_1.4fr_28px] items-center gap-1.5">
                  <input type="checkbox" checked={header.enabled} aria-label={`Enable header ${index + 1}`} onChange={(event) => { const next = headers.slice(); next[index] = { ...header, enabled: event.target.checked }; setHeaders(next); }} />
                  <input className={`${fieldClass} font-mono`} placeholder="Header name" value={header.key} onChange={(event) => { const next = headers.slice(); next[index] = { ...header, key: event.target.value }; setHeaders(next); }} />
                  <input className={`${fieldClass} font-mono`} placeholder="Value (supports {{variables}})" value={header.value} onChange={(event) => { const next = headers.slice(); next[index] = { ...header, value: event.target.value }; setHeaders(next); }} />
                  <IconAction label={`Remove header ${index + 1}`} size="sm" variant="ghost" onClick={() => setHeaders(headers.filter((_, item) => item !== index))}>
                    <X className="h-3.5 w-3.5" aria-hidden="true" />
                  </IconAction>
                </div>
              ))}
              <IconAction label="Add header" onClick={() => setHeaders([...headers, { key: '', value: '', enabled: true }])}>
                <Plus className="h-4 w-4" aria-hidden="true" />
              </IconAction>
            </div>
          ) : null}
          {tab === 'Body' ? (
            <textarea
              className={`${fieldClass} api-code h-[min(340px,40vh)] resize-y font-mono leading-5`}
              value={draft.body}
              onChange={(event) => update({ body: event.target.value })}
              placeholder={'{\n  "key": "value"\n}'}
              spellCheck={false}
              aria-label="Request body"
              data-body-input
            />
          ) : null}
          {tab === 'Tests' ? (
            <p className="api-card max-w-[520px] p-4 text-[12px] leading-5 text-muted">
              Assertions live on scenario steps (status, body path, header; equals/contains/exists/gt/lt). Add this endpoint to a scenario to gate a workflow on its response.
            </p>
          ) : null}
        </div>
        {workflowScenario && workflowScenario.steps.length > 0 ? (
          <div className="api-workflow-strip flex shrink-0 flex-col gap-2 px-4 py-2.5" data-workflow-strip>
            <div className="flex items-center gap-2">
              <p className="api-label truncate">Scenario workflow · {workflowScenario.name}</p>
              <div className="ml-auto flex items-center gap-1">
                <IconAction label="Open scenario" size="sm" variant="ghost" onClick={() => onSelectScenario(workflowScenario.id)} data-open-workflow>
                  <Play className="h-3.5 w-3.5" aria-hidden="true" />
                </IconAction>
              </div>
            </div>
            <div className="flex items-center gap-1.5 overflow-x-auto pb-0.5" data-workflow-steps>
              {workflowScenario.steps.map((step, index) => {
                const state = workflowReport?.steps.find((item) => item.id === step.id)?.state;
                return (
                  <button
                    key={step.id || index}
                    type="button"
                    onClick={() => onSelectScenario(workflowScenario.id)}
                    className="api-chip"
                    data-state={state ?? 'idle'}
                    aria-label={`Step ${index + 1}: ${step.method} ${step.path}${state ? `, ${state}` : ''}`}
                  >
                    <span className="api-chip-num">{index + 1}</span>
                    {step.method} {step.path}
                    {state === 'done' ? <Check className="h-3 w-3" aria-hidden="true" /> : null}
                  </button>
                );
              })}
              {workflowCapture ? (
                <span className="api-var-pill" title="Captured on the last run">
                  captured: {workflowCapture[0]} = {workflowCapture[1]}
                </span>
              ) : null}
            </div>
          </div>
        ) : null}
      </section>

      <aside className="api-pane relative flex min-h-0 flex-col border-l border-line/60">
        <ResizeHandle side="right" active={cols.dragging === 'right'} onPointerDown={cols.startRight} onDoubleClick={cols.resetRight} />
        <ResponseView outcome={response} requestSpec={curlSpec} authName={activeAuth?.name ?? null} />
      </aside>
    </div>
  );
}

import React, { useEffect, useMemo, useState } from 'react';
import { Plus, Save, Send, Trash2, X } from 'lucide-react';
import type { ApiEndpoint, ApiHeader, ApiRequestSpec, ApiScenario, AuthProfile, HttpOutcome } from './types';
import { HTTP_METHODS } from './types';
import ResponseView from './ResponseView';
import VariablesPanel from './VariablesPanel';
import { AuthLock, EmptyHint, MethodBadge, accentButtonClass, buttonClass, inputClass } from './ui';

interface Props {
  endpoints: ApiEndpoint[];
  scenarios: ApiScenario[];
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
const EMPTY: Draft = {
  id: '',
  name: '',
  description: '',
  method: 'GET',
  path: '/',
  headers: [],
  body: '',
  authProfileId: '',
};

const TABS = ['Params', 'Auth', 'Headers', 'Body', 'Tests'] as const;
type BuilderTab = (typeof TABS)[number];

function toSpec(draft: Draft): ApiRequestSpec {
  return {
    method: draft.method,
    path: draft.path,
    headers: draft.headers,
    body: draft.body,
    authProfileId: draft.authProfileId || null,
  };
}

/** Saved endpoints on the left, request builder in the middle, live response on the right. */
export default function EndpointsTab({
  endpoints,
  scenarios,
  authProfiles,
  variables,
  baseUrl,
  onVariablesChange,
  onSaveEndpoint,
  onDeleteEndpoint,
  onSelectScenario,
  onNewScenario,
  onSend,
  onOpenAuth,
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
    if (endpoints.length > 0) {
      applyEndpoint(endpoints[0]);
    } else if (!selectedId) {
      setDraft(EMPTY);
    }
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
    if (!draft.path.trim()) {
      setError('A request path is required.');
      return;
    }
    setSaving(true);
    setError(null);
    try {
      const saved = await onSaveEndpoint({
        ...draft,
        name: draft.name.trim() || `${draft.method} ${draft.path}`,
      });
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
    if (!confirmDelete) {
      setConfirmDelete(true);
      return;
    }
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
    if (!draft.path.trim()) {
      setError('A request path is required.');
      return;
    }
    setSending(true);
    setError(null);
    try {
      const outcome = await onSend(toSpec(draft));
      setResponse(outcome);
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
    return endpoints.filter((endpoint) =>
      `${endpoint.method} ${endpoint.path} ${endpoint.name}`.toLowerCase().includes(needle),
    );
  }, [endpoints, filter]);
  const activeAuth = authProfiles.find((profile) => profile.id === draft.authProfileId);
  const curlSpec = toSpec(draft);

  return (
    <div className="grid min-h-0 flex-1 grid-cols-[268px_minmax(0,1fr)_392px]" data-endpoints-tab>
      <aside className="flex min-h-0 flex-col gap-3 overflow-y-auto border-r border-line bg-bg p-3">
        <input
          className={inputClass}
          placeholder="Filter routes…"
          value={filter}
          onChange={(event) => setFilter(event.target.value)}
          aria-label="Filter endpoints"
        />
        <div className="flex flex-col gap-0.5" data-endpoint-list>
          {filtered.map((endpoint) => (
            <button
              key={endpoint.id}
              type="button"
              onClick={() => applyEndpoint(endpoint)}
              data-endpoint-row={endpoint.id}
              className={`flex items-center gap-2 rounded-md border px-2 py-2 text-left transition-colors ${
                endpoint.id === selectedId && !creating
                  ? 'border-accent/40 bg-accent/10'
                  : 'border-transparent hover:bg-raised'
              }`}
            >
              <MethodBadge method={endpoint.method} />
              <span className="min-w-0 flex-1 truncate font-mono text-[12px] text-ink">{endpoint.path}</span>
              {endpoint.authProfileId ? <AuthLock title="Requires auth profile" /> : null}
            </button>
          ))}
          {filtered.length === 0 ? <EmptyHint>No endpoints yet. Create one below.</EmptyHint> : null}
        </div>
        <button type="button" className={`${buttonClass} justify-center border-dashed`} onClick={startNew} data-new-endpoint>
          <Plus className="h-3.5 w-3.5" aria-hidden="true" /> New endpoint
        </button>
        <div className="border-t border-line pt-3">
          <p className="mb-1.5 font-mono text-[10px] uppercase tracking-[0.08em] text-faint">Scenarios</p>
          <div className="flex flex-col gap-0.5">
            {scenarios.map((scenario) => (
              <button
                key={scenario.id}
                type="button"
                onClick={() => onSelectScenario(scenario.id)}
                className="flex items-center justify-between gap-2 rounded-md px-2 py-1.5 text-left text-[12px] text-ink hover:bg-raised"
              >
                <span className="truncate">{scenario.name}</span>
                <span className="font-mono text-[10px] text-faint">{scenario.steps.length} steps</span>
              </button>
            ))}
            <button type="button" onClick={onNewScenario} className="flex items-center gap-1.5 rounded-md px-2 py-1.5 text-left text-[12px] text-muted hover:bg-raised hover:text-ink">
              <Plus className="h-3.5 w-3.5" aria-hidden="true" /> New scenario
            </button>
          </div>
        </div>
        <div className="border-t border-line pt-3">
          <VariablesPanel baseUrl={baseUrl} variables={variables} onChange={onVariablesChange} />
        </div>
      </aside>

      <section className="flex min-h-0 flex-col bg-surface">
        <div className="flex shrink-0 flex-wrap items-center gap-2 border-b border-line p-3">
          <select
            className={`${inputClass} shrink-0 font-mono text-[11px] font-bold`}
            style={{ width: 96 }}
            value={draft.method}
            onChange={(event) => update({ method: event.target.value })}
            aria-label="HTTP method"
            data-method-select
          >
            {HTTP_METHODS.map((method) => (
              <option key={method} value={method}>
                {method}
              </option>
            ))}
          </select>
          <input
            className={`${inputClass} min-w-[180px] flex-1 font-mono`}
            value={draft.path}
            onChange={(event) => update({ path: event.target.value })}
            placeholder="/rooms or {{baseUrl}}/bookStay"
            aria-label="Request path"
            data-path-input
          />
          <button type="button" className={buttonClass} onClick={() => void save()} disabled={saving} data-save-endpoint>
            <Save className="h-3.5 w-3.5" aria-hidden="true" /> {saving ? 'Saving…' : 'Save'}
          </button>
          {draft.id ? (
            <button type="button" className={`${buttonClass} ${confirmDelete ? 'border-err/60 text-err' : ''}`} onClick={() => void remove()}>
              <Trash2 className="h-3.5 w-3.5" aria-hidden="true" /> {confirmDelete ? 'Confirm' : 'Delete'}
            </button>
          ) : null}
          <button type="button" className={accentButtonClass} onClick={() => void send()} disabled={sending} data-send-request>
            <Send className="h-3.5 w-3.5" aria-hidden="true" /> {sending ? 'Sending…' : 'Send'}
          </button>
        </div>
        <div className="flex shrink-0 flex-wrap items-center gap-2 border-b border-line px-3 py-2">
          <input
            className={`${inputClass} max-w-[260px]`}
            value={draft.name}
            onChange={(event) => update({ name: event.target.value })}
            placeholder="Request name"
            aria-label="Endpoint name"
          />
          <input
            className={`${inputClass} min-w-[160px] flex-1`}
            value={draft.description}
            onChange={(event) => update({ description: event.target.value })}
            placeholder="Short description"
            aria-label="Endpoint description"
          />
          {note ? <span className="text-[11px] text-ok" data-save-note>{note}</span> : null}
          {dirty ? <span className="text-[11px] text-warn">unsaved</span> : null}
        </div>
        <div className="flex shrink-0 items-center gap-4 border-b border-line px-3">
          {TABS.map((item) => (
            <button
              key={item}
              type="button"
              onClick={() => setTab(item)}
              className={`-mb-px flex items-center gap-1.5 border-b-2 py-2 text-[12px] transition-colors ${
                tab === item ? 'border-accent font-semibold text-ink' : 'border-transparent text-muted hover:text-ink'
              }`}
            >
              {item}
              {item === 'Body' && draft.body.trim() ? <span className="h-1.5 w-1.5 rounded-full bg-accent" /> : null}
              {item === 'Auth' && activeAuth ? <span className="h-1.5 w-1.5 rounded-full bg-accent" /> : null}
            </button>
          ))}
        </div>
        <div className="min-h-0 flex-1 overflow-auto p-3">
          {error ? (
            <p className="mb-2 rounded-md border border-err/40 bg-err/10 px-2.5 py-2 text-[12px] text-err" data-endpoint-error>
              {error}
            </p>
          ) : null}
          {tab === 'Params' ? (
            <div className="flex flex-col gap-3 text-[12px] text-muted">
              <p>
                Base URL comes from the top bar; path variables such as <code className="font-mono text-accent">{'{{baseUrl}}'}</code> and{' '}
                <code className="font-mono text-accent">{'{{reservationId}}'}</code> resolve before sending.
              </p>
              <div className="rounded-md border border-line bg-bg p-3 font-mono text-[11.5px] text-ink">
                {(draft.path.startsWith('http') ? draft.path : `${baseUrl.replace(/\/$/, '')}/${draft.path.replace(/^\//, '')}`) || '(no URL)'}
              </div>
              <p>Query parameters can be written directly in the path, for example <code className="font-mono">/rooms?status=available</code>.</p>
            </div>
          ) : null}
          {tab === 'Auth' ? (
            <div className="flex max-w-[420px] flex-col gap-3">
              <label className="flex flex-col gap-1 text-[11px] text-muted">
                Auth profile
                <select
                  className={inputClass}
                  value={draft.authProfileId ?? ''}
                  onChange={(event) => update({ authProfileId: event.target.value })}
                  data-auth-select
                >
                  <option value="">No auth</option>
                  {authProfiles.map((profile) => (
                    <option key={profile.id} value={profile.id}>
                      {profile.name} ({profile.kind}{profile.secretSet ? '' : ', no secret'})
                    </option>
                  ))}
                </select>
              </label>
              <div className="flex items-center justify-between rounded-md border border-line bg-bg px-3 py-2 text-[11.5px] text-muted">
                <span>Secrets are stored server-side and injected at send time.</span>
                <button type="button" className={buttonClass} onClick={onOpenAuth}>
                  Manage auth
                </button>
              </div>
            </div>
          ) : null}
          {tab === 'Headers' ? (
            <div className="flex max-w-[640px] flex-col gap-2">
              {headers.map((header, index) => (
                <div key={index} className="grid grid-cols-[20px_1fr_1.4fr_28px] items-center gap-1.5">
                  <input
                    type="checkbox"
                    checked={header.enabled}
                    aria-label={`Enable header ${index + 1}`}
                    onChange={(event) => {
                      const next = headers.slice();
                      next[index] = { ...header, enabled: event.target.checked };
                      setHeaders(next);
                    }}
                  />
                  <input
                    className={`${inputClass} font-mono`}
                    placeholder="Header name"
                    value={header.key}
                    onChange={(event) => {
                      const next = headers.slice();
                      next[index] = { ...header, key: event.target.value };
                      setHeaders(next);
                    }}
                  />
                  <input
                    className={`${inputClass} font-mono`}
                    placeholder="Value (supports {{variables}})"
                    value={header.value}
                    onChange={(event) => {
                      const next = headers.slice();
                      next[index] = { ...header, value: event.target.value };
                      setHeaders(next);
                    }}
                  />
                  <button
                    type="button"
                    aria-label={`Remove header ${index + 1}`}
                    className="rounded p-1 text-faint hover:text-err"
                    onClick={() => setHeaders(headers.filter((_, item) => item !== index))}
                  >
                    <X className="h-3.5 w-3.5" aria-hidden="true" />
                  </button>
                </div>
              ))}
              <button
                type="button"
                className={`${buttonClass} w-fit`}
                onClick={() => setHeaders([...headers, { key: '', value: '', enabled: true }])}
              >
                <Plus className="h-3.5 w-3.5" aria-hidden="true" /> Add header
              </button>
            </div>
          ) : null}
          {tab === 'Body' ? (
            <textarea
              className="h-[min(360px,42vh)] w-full resize-y rounded-md border border-line bg-bg p-3 font-mono text-[12px] leading-5 text-ink outline-none focus:border-accent/60"
              value={draft.body}
              onChange={(event) => update({ body: event.target.value })}
              placeholder={'{\n  "key": "value"\n}'}
              spellCheck={false}
              aria-label="Request body"
              data-body-input
            />
          ) : null}
          {tab === 'Tests' ? (
            <p className="max-w-[520px] text-[12px] leading-5 text-muted">
              Assertions are attached to scenario steps (status, body path, header; equals/contains/exists/gt/lt). Add this
              endpoint as a scenario step to gate a whole workflow on its response.
            </p>
          ) : null}
        </div>
      </section>

      <aside className="flex min-h-0 flex-col border-l border-line bg-surface">
        <ResponseView outcome={response} requestSpec={curlSpec} authName={activeAuth?.name ?? null} />
      </aside>
    </div>
  );
}

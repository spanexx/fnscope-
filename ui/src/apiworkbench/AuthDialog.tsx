import React, { useEffect, useState } from 'react';
import { KeyRound, Plus, Trash2, X } from 'lucide-react';
import { deleteAuthProfile, saveAuthProfile } from './client';
import type { AuthProfile } from './types';
import { accentButtonClass, buttonClass, inputClass } from './ui';

interface Props {
  open: boolean;
  scopeId: string;
  profiles: AuthProfile[];
  onClose: () => void;
  onSaved: (profile: AuthProfile) => void;
  onDeleted: (id: string) => void;
}

const KINDS = [
  { id: 'bearer', label: 'Bearer token' },
  { id: 'basic', label: 'Basic (user:password)' },
  { id: 'apiKey', label: 'API key' },
  { id: 'none', label: 'No auth' },
];

/** Write-only auth profile manager: secrets are sent once and never returned. */
export default function AuthDialog({ open, scopeId, profiles, onClose, onSaved, onDeleted }: Props) {
  const [selectedId, setSelectedId] = useState<string>('');
  const [name, setName] = useState('');
  const [kind, setKind] = useState('bearer');
  const [header, setHeader] = useState('X-API-Key');
  const [queryParam, setQueryParam] = useState('');
  const [secret, setSecret] = useState('');
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [confirmDelete, setConfirmDelete] = useState(false);

  const select = (profile: AuthProfile | null) => {
    setError(null);
    setConfirmDelete(false);
    setSecret('');
    if (!profile) {
      setSelectedId('');
      setName('');
      setKind('bearer');
      setHeader('X-API-Key');
      setQueryParam('');
      return;
    }
    setSelectedId(profile.id);
    setName(profile.name);
    setKind(profile.kind);
    setHeader(profile.header ?? 'X-API-Key');
    setQueryParam(profile.queryParam ?? '');
  };

  useEffect(() => {
    if (!open) return;
    if (selectedId && !profiles.some((profile) => profile.id === selectedId)) select(null);
  }, [open, profiles, selectedId]);

  if (!open) return null;

  const save = async () => {
    setBusy(true);
    setError(null);
    try {
      const saved = await saveAuthProfile(scopeId, {
        id: selectedId || undefined,
        name: name.trim() || 'Local auth',
        kind,
        header: kind === 'apiKey' ? header.trim() || 'X-API-Key' : undefined,
        queryParam: kind === 'apiKey' ? queryParam.trim() || undefined : undefined,
        secret: secret || undefined,
      });
      onSaved(saved);
      select(saved);
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setBusy(false);
    }
  };

  const remove = async () => {
    if (!selectedId) return;
    if (!confirmDelete) {
      setConfirmDelete(true);
      return;
    }
    setBusy(true);
    setError(null);
    try {
      await deleteAuthProfile(scopeId, selectedId);
      onDeleted(selectedId);
      select(null);
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setBusy(false);
    }
  };

  return (
    <div className="fixed inset-0 z-[100] grid place-items-center p-4" data-auth-dialog>
      <button
        type="button"
        aria-label="Close auth dialog"
        className="absolute inset-0 bg-black/50"
        onClick={onClose}
      />
      <section
        role="dialog"
        aria-modal="true"
        aria-label="Auth profiles"
        className="relative flex max-h-[80vh] w-full max-w-[720px] flex-col overflow-hidden rounded-xl border border-line-strong bg-surface shadow-2xl"
      >
        <header className="flex items-center justify-between border-b border-line bg-bg px-4 py-3">
          <div className="flex items-center gap-2">
            <KeyRound className="h-4 w-4 text-accent" aria-hidden="true" />
            <h2 className="text-[14px] font-semibold text-ink">Auth profiles</h2>
            <span className="text-[11px] text-faint">stored server-side · never returned to the browser</span>
          </div>
          <button type="button" onClick={onClose} className="rounded p-1 text-muted hover:bg-raised hover:text-ink" aria-label="Close auth dialog">
            <X className="h-4 w-4" />
          </button>
        </header>
        <div className="grid min-h-0 flex-1 grid-cols-[220px_1fr]">
          <aside className="flex flex-col gap-1 overflow-y-auto border-r border-line bg-bg p-2">
            {profiles.map((profile) => (
              <button
                key={profile.id}
                type="button"
                onClick={() => select(profile)}
                className={`flex items-center justify-between gap-2 rounded-md border px-2.5 py-2 text-left text-[12px] transition-colors ${
                  profile.id === selectedId
                    ? 'border-accent/50 bg-accent/10 text-ink'
                    : 'border-transparent text-muted hover:bg-raised hover:text-ink'
                }`}
              >
                <span className="min-w-0">
                  <span className="block truncate font-medium">{profile.name}</span>
                  <span className="block text-[10.5px] text-faint">
                    {profile.kind} · {profile.secretSet ? 'secret set' : 'no secret'}
                  </span>
                </span>
              </button>
            ))}
            <button
              type="button"
              onClick={() => select(null)}
              className="mt-1 inline-flex items-center gap-1.5 rounded-md border border-dashed border-line-strong px-2.5 py-2 text-[12px] text-muted hover:border-accent/40 hover:text-ink"
            >
              <Plus className="h-3.5 w-3.5" aria-hidden="true" /> New profile
            </button>
          </aside>
          <div className="flex flex-col gap-3 overflow-y-auto p-4">
            <div className="grid grid-cols-2 gap-3">
              <label className="flex flex-col gap-1 text-[11px] text-muted">
                Profile name
                <input className={inputClass} value={name} onChange={(event) => setName(event.target.value)} placeholder="Local bearer" data-auth-name />
              </label>
              <label className="flex flex-col gap-1 text-[11px] text-muted">
                Kind
                <select className={inputClass} value={kind} onChange={(event) => setKind(event.target.value)} data-auth-kind>
                  {KINDS.map((item) => (
                    <option key={item.id} value={item.id}>
                      {item.label}
                    </option>
                  ))}
                </select>
              </label>
            </div>
            {kind === 'apiKey' ? (
              <div className="grid grid-cols-2 gap-3">
                <label className="flex flex-col gap-1 text-[11px] text-muted">
                  Header name
                  <input className={inputClass} value={header} onChange={(event) => setHeader(event.target.value)} placeholder="X-API-Key" />
                </label>
                <label className="flex flex-col gap-1 text-[11px] text-muted">
                  Query param (optional, overrides header)
                  <input className={inputClass} value={queryParam} onChange={(event) => setQueryParam(event.target.value)} placeholder="api_key" />
                </label>
              </div>
            ) : null}
            {kind !== 'none' ? (
              <label className="flex flex-col gap-1 text-[11px] text-muted">
                Secret {selectedId ? '(leave blank to keep the stored value)' : ''}
                <input
                  type="password"
                  className={inputClass}
                  value={secret}
                  onChange={(event) => setSecret(event.target.value)}
                  placeholder={kind === 'basic' ? 'user:password' : 'paste token'}
                  autoComplete="off"
                  data-auth-secret
                />
              </label>
            ) : null}
            {error ? <p className="rounded-md border border-err/40 bg-err/10 px-2.5 py-2 text-[11.5px] text-err">{error}</p> : null}
            <div className="flex items-center justify-between pt-1">
              <button
                type="button"
                className={`${buttonClass} ${confirmDelete ? 'border-err/60 text-err' : ''}`}
                onClick={remove}
                disabled={!selectedId || busy}
              >
                <Trash2 className="h-3.5 w-3.5" aria-hidden="true" />
                {confirmDelete ? 'Confirm delete' : 'Delete'}
              </button>
              <button type="button" className={accentButtonClass} onClick={save} disabled={busy} data-auth-save>
                {busy ? 'Saving…' : selectedId ? 'Save changes' : 'Create profile'}
              </button>
            </div>
          </div>
        </div>
      </section>
    </div>
  );
}

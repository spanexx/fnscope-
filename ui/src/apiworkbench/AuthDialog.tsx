import React, { useEffect, useState } from 'react';
import { KeyRound, Plus, Save, Trash2, X } from 'lucide-react';
import { deleteAuthProfile, saveAuthProfile } from './client';
import type { AuthProfile } from './types';
import { IconAction, fieldClass } from './ui';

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
  const [selectedId, setSelectedId] = useState('');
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
    // eslint-disable-next-line react-hooks/exhaustive-deps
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
    if (!confirmDelete) return setConfirmDelete(true);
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
      <button type="button" aria-label="Close auth dialog" className="absolute inset-0 bg-black/45 backdrop-blur-sm" onClick={onClose} />
      <section role="dialog" aria-modal="true" aria-label="Auth profiles" className="api-card api-enter relative flex max-h-[80vh] w-full max-w-[700px] flex-col overflow-hidden shadow-2xl">
        <header className="api-pane-head flex items-center justify-between px-4 py-3">
          <div className="flex items-center gap-2.5">
            <span className="grid h-8 w-8 place-items-center rounded-[9px] border border-accent/30 bg-accent/10 text-accent">
              <KeyRound className="h-4 w-4" aria-hidden="true" />
            </span>
            <div>
              <h2 className="text-[14px] font-semibold text-ink">Auth profiles</h2>
              <p className="text-[10.5px] text-faint">stored server-side · never returned to the browser</p>
            </div>
          </div>
          <IconAction label="Close auth dialog" variant="ghost" size="sm" onClick={onClose}>
            <X className="h-4 w-4" aria-hidden="true" />
          </IconAction>
        </header>
        <div className="grid min-h-0 flex-1 grid-cols-[210px_1fr]">
          <aside className="flex flex-col gap-1.5 overflow-y-auto border-r border-line/50 bg-bg/40 p-3">
            {profiles.map((profile) => (
              <button
                key={profile.id}
                type="button"
                onClick={() => select(profile)}
                className={`rounded-[8px] border px-2.5 py-2 text-left text-[12px] transition-all ${
                  profile.id === selectedId
                    ? 'border-accent/50 bg-accent/10 text-ink'
                    : 'border-transparent text-muted hover:bg-raised/70 hover:text-ink'
                }`}
              >
                <span className="block truncate font-medium">{profile.name}</span>
                <span className="block text-[10.5px] text-faint">{profile.kind} · {profile.secretSet ? 'secret set' : 'no secret'}</span>
              </button>
            ))}
            <IconAction label="New profile" onClick={() => select(null)} className="!w-full" variant="ghost">
              <Plus className="h-4 w-4" aria-hidden="true" />
            </IconAction>
          </aside>
          <div className="flex flex-col gap-3 overflow-y-auto p-4">
            <div className="grid grid-cols-2 gap-3">
              <label className="flex flex-col gap-1 text-[11px] text-muted">
                Profile name
                <input className={fieldClass} value={name} onChange={(event) => setName(event.target.value)} placeholder="Local bearer" data-auth-name />
              </label>
              <label className="flex flex-col gap-1 text-[11px] text-muted">
                Kind
                <select className={fieldClass} value={kind} onChange={(event) => setKind(event.target.value)} data-auth-kind>
                  {KINDS.map((item) => <option key={item.id} value={item.id}>{item.label}</option>)}
                </select>
              </label>
            </div>
            {kind === 'apiKey' ? (
              <div className="grid grid-cols-2 gap-3">
                <label className="flex flex-col gap-1 text-[11px] text-muted">
                  Header name
                  <input className={fieldClass} value={header} onChange={(event) => setHeader(event.target.value)} placeholder="X-API-Key" />
                </label>
                <label className="flex flex-col gap-1 text-[11px] text-muted">
                  Query param (optional)
                  <input className={fieldClass} value={queryParam} onChange={(event) => setQueryParam(event.target.value)} placeholder="api_key" />
                </label>
              </div>
            ) : null}
            {kind !== 'none' ? (
              <label className="flex flex-col gap-1 text-[11px] text-muted">
                Secret {selectedId ? '(leave blank to keep the stored value)' : ''}
                <input type="password" className={fieldClass} value={secret} onChange={(event) => setSecret(event.target.value)} placeholder={kind === 'basic' ? 'user:password' : 'paste token'} autoComplete="off" data-auth-secret />
              </label>
            ) : null}
            {error ? <p className="api-banner-error px-3 py-2 text-[11.5px]">{error}</p> : null}
            <div className="flex items-center justify-between pt-1">
              <IconAction
                label={confirmDelete ? 'Confirm delete profile' : 'Delete profile'}
                variant={confirmDelete ? 'danger' : 'default'}
                onClick={() => void remove()}
                disabled={!selectedId || busy}
                data-auth-delete
              >
                <Trash2 className="h-4 w-4" aria-hidden="true" />
              </IconAction>
              <IconAction label={selectedId ? 'Save auth profile' : 'Create auth profile'} variant="primary" onClick={() => void save()} disabled={busy} data-auth-save>
                <Save className="h-4 w-4" aria-hidden="true" />
              </IconAction>
            </div>
          </div>
        </div>
      </section>
    </div>
  );
}

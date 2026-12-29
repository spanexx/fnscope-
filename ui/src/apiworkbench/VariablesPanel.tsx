import React, { useState } from 'react';
import { Eye, Plus, Lock, Trash2 } from 'lucide-react';
import { inputClass, buttonClass } from './ui';

interface Props {
  baseUrl: string;
  variables: Record<string, string>;
  onChange: (next: Record<string, string>) => void;
}

/** Editable scenario variables; `baseUrl` stays derived from the top bar. */
export default function VariablesPanel({ baseUrl, variables, onChange }: Props) {
  const [name, setName] = useState('');
  const [value, setValue] = useState('');
  const entries = Object.entries(variables).filter(([key]) => key !== 'baseUrl');

  const add = () => {
    const key = name.trim();
    if (!key || key === 'baseUrl') return;
    onChange({ ...variables, [key]: value });
    setName('');
    setValue('');
  };

  return (
    <div className="flex flex-col gap-2" data-variables-panel>
      <p className="font-mono text-[10px] uppercase tracking-[0.08em] text-faint">Variables</p>
      <div className="flex items-center justify-between gap-2 rounded-md px-1 py-0.5">
        <div className="min-w-0">
          <p className="text-[12px] font-medium text-ink">baseUrl</p>
          <p className="truncate font-mono text-[10.5px] text-faint">{baseUrl || 'not set'}</p>
        </div>
        <Eye className="h-3.5 w-3.5 shrink-0 text-faint" aria-hidden="true" />
      </div>
      {entries.map(([key, current]) => (
        <div key={key} className="flex items-center gap-1.5 rounded-md px-1 py-0.5">
          <div className="min-w-0 flex-1">
            <p className="truncate text-[12px] font-medium text-ink">{key}</p>
            <input
              className="mt-0.5 w-full rounded border border-transparent bg-transparent px-0 py-0 font-mono text-[10.5px] text-muted outline-none hover:border-line focus:border-accent/50 focus:bg-panel focus:px-1"
              value={current}
              onChange={(event) => onChange({ ...variables, [key]: event.target.value })}
              aria-label={`Value of ${key}`}
              data-variable-value={key}
            />
          </div>
          <Lock className="h-3 w-3 shrink-0 text-faint" aria-hidden="true" />
          <button
            type="button"
            aria-label={`Remove variable ${key}`}
            className="rounded p-0.5 text-faint hover:text-err"
            onClick={() => {
              const next = { ...variables };
              delete next[key];
              onChange(next);
            }}
          >
            <Trash2 className="h-3 w-3" aria-hidden="true" />
          </button>
        </div>
      ))}
      <div className="mt-1 grid grid-cols-[1fr_1fr_auto] gap-1">
        <input
          className={`${inputClass} !text-[11px]`}
          placeholder="name"
          value={name}
          onChange={(event) => setName(event.target.value)}
          aria-label="New variable name"
        />
        <input
          className={`${inputClass} !text-[11px]`}
          placeholder="value"
          value={value}
          onChange={(event) => setValue(event.target.value)}
          aria-label="New variable value"
          onKeyDown={(event) => {
            if (event.key === 'Enter') add();
          }}
        />
        <button type="button" className={`${buttonClass} !px-2`} onClick={add} aria-label="Add variable">
          <Plus className="h-3.5 w-3.5" aria-hidden="true" />
        </button>
      </div>
    </div>
  );
}

import React, { useState } from 'react';
import { Eye, Lock, Plus, Trash2 } from 'lucide-react';
import { IconAction, fieldClass } from './ui';

interface Props {
  baseUrl: string;
  variables: Record<string, string>;
  onChange: (next: Record<string, string>) => void;
}

/** Editable scenario variables laid out as the plan's flat rail rows; `baseUrl` stays derived. */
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
    <div className="flex flex-col gap-0.5" data-variables-panel>
      <p className="api-label px-2 pb-1">Variables</p>
      <div className="flex items-center justify-between gap-2 rounded-[7px] px-2 py-1.5">
        <div className="min-w-0">
          <p className="text-[12.5px] font-medium text-ink">baseUrl</p>
          <p className="truncate font-mono text-[11px] text-muted">{baseUrl || 'not set'}</p>
        </div>
        <Eye className="h-3.5 w-3.5 shrink-0 text-faint" aria-hidden="true" />
      </div>
      {entries.map(([key, current]) => (
        <div key={key} className="group flex items-start justify-between gap-2 rounded-[7px] px-2 py-1.5 transition-colors hover:bg-raised/50">
          <div className="min-w-0 flex-1">
            <p className="truncate text-[12.5px] font-medium text-ink">{key}</p>
            <input
              className="w-full bg-transparent font-mono text-[11px] text-muted outline-none focus:text-ink"
              value={current}
              onChange={(event) => onChange({ ...variables, [key]: event.target.value })}
              aria-label={`Value of ${key}`}
              data-variable-value={key}
            />
          </div>
          <div className="flex shrink-0 items-center gap-1 pt-0.5">
            <Lock className="h-3 w-3 text-faint" aria-hidden="true" />
            <Eye className="h-3.5 w-3.5 text-faint" aria-hidden="true" />
            <IconAction
              label={`Remove variable ${key}`}
              size="sm"
              variant="ghost"
              className="!h-5 !w-5 opacity-0 group-hover:opacity-100 focus-visible:opacity-100"
              onClick={() => {
                const next = { ...variables };
                delete next[key];
                onChange(next);
              }}
            >
              <Trash2 className="h-3 w-3" aria-hidden="true" />
            </IconAction>
          </div>
        </div>
      ))}
      <div className="mt-1 grid grid-cols-[1fr_1fr_auto] gap-1 px-1">
        <input className={`${fieldClass} !min-h-[28px] !py-1 !text-[11px]`} placeholder="name" value={name} onChange={(event) => setName(event.target.value)} aria-label="New variable name" />
        <input
          className={`${fieldClass} !min-h-[28px] !py-1 !text-[11px]`}
          placeholder="value"
          value={value}
          onChange={(event) => setValue(event.target.value)}
          aria-label="New variable value"
          onKeyDown={(event) => { if (event.key === 'Enter') add(); }}
        />
        <IconAction label="Add variable" onClick={add} className="!h-7 !w-7">
          <Plus className="h-3.5 w-3.5" aria-hidden="true" />
        </IconAction>
      </div>
    </div>
  );
}

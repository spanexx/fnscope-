import React from 'react';
import { Check, CircleAlert, Play, Plus, Trash2, X } from 'lucide-react';
import type { ApiAssertion, AuthProfile, ScenarioStep, StepReport } from './types';
import { HTTP_METHODS } from './types';
import { AuthLock, MethodBadge, buttonClass, inputClass } from './ui';

interface Props {
  step: ScenarioStep;
  index: number;
  selected: boolean;
  authProfiles: AuthProfile[];
  reportStep: StepReport | null;
  variables: Record<string, string>;
  onSelect: () => void;
  onChange: (next: ScenarioStep) => void;
  onRemove: () => void;
  onRunStep: () => void;
  running: boolean;
}

function parseExpected(raw: string, kind: string): unknown {
  const trimmed = raw.trim();
  if (kind === 'status') {
    const parsed = Number(trimmed);
    return Number.isFinite(parsed) && trimmed !== '' ? parsed : trimmed;
  }
  try {
    return JSON.parse(trimmed);
  } catch {
    return raw;
  }
}

function expectedText(value: unknown): string {
  if (typeof value === 'string') {
    const looksJson =
      value === '' ||
      value === 'true' ||
      value === 'false' ||
      value === 'null' ||
      !Number.isNaN(Number(value)) ||
      value.startsWith('"') ||
      value.startsWith('{') ||
      value.startsWith('[');
    return looksJson ? value : value;
  }
  return JSON.stringify(value ?? '');
}

function displayVar(value: string, variables: Record<string, string>): string {
  return variables[value] ?? value;
}

/** One ordered scenario step with inline request, capture and assertion editing. */
export default function ScenarioStepCard({
  step,
  index,
  selected,
  authProfiles,
  reportStep,
  variables,
  onSelect,
  onChange,
  onRemove,
  onRunStep,
  running,
}: Props) {
  const state = reportStep?.state;
  const failed = state === 'failed';
  const skipped = state === 'skipped';
  const done = state === 'done';
  const update = (patch: Partial<ScenarioStep>) => onChange({ ...step, ...patch });
  const setCaptures = (captures: ScenarioStep['captures']) => update({ captures });
  const setAssertions = (assertions: ApiAssertion[]) => update({ assertions });

  const cardTone = failed
    ? 'border-err/55 bg-err/[0.04]'
    : selected
      ? 'border-accent/60 bg-accent/[0.04] shadow-[0_0_0_1px_rgb(var(--accent)/0.12)]'
      : 'border-line bg-surface';

  return (
    <div className="relative flex gap-2.5" data-scenario-step={step.id || index}>
      <div className="relative flex w-7 shrink-0 flex-col items-center">
        <span
          className={`grid h-6 w-6 place-items-center rounded-full border text-[11px] font-semibold ${
            failed
              ? 'border-err bg-err text-white'
              : selected
                ? 'border-accent bg-accent text-accent-ink'
                : done
                  ? 'border-ok/50 bg-ok/15 text-ok'
                  : 'border-line bg-panel text-muted'
          }`}
        >
          {index + 1}
        </span>
      </div>
      <div className={`min-w-0 flex-1 rounded-lg border transition-colors ${cardTone} ${skipped ? 'opacity-60' : ''}`}>
        <button
          type="button"
          onClick={onSelect}
          className="flex w-full items-center gap-2 px-3 py-2.5 text-left"
          aria-expanded={selected}
          data-step-toggle
        >
          <MethodBadge method={step.method} tone={failed ? 'failed' : skipped ? 'skipped' : 'normal'} />
          <span className="min-w-0 flex-1">
            <span className="block truncate font-mono text-[12.5px] font-medium text-ink">{step.path}</span>
            {step.name ? <span className="block truncate text-[10.5px] text-faint">{step.name}</span> : null}
          </span>
          {step.authProfileId ? <AuthLock title="Auth profile applied" /> : null}
          {reportStep ? (
            <span className={`flex shrink-0 items-center gap-1 font-mono text-[10.5px] ${failed ? 'text-err' : skipped ? 'text-faint' : 'text-muted'}`}>
              {failed ? <CircleAlert className="h-3 w-3" aria-hidden="true" /> : done ? <Check className="h-3 w-3 text-ok" aria-hidden="true" /> : null}
              {skipped ? 'skipped' : `${failed ? 'failed' : 'done'} · ${Math.round(reportStep.durationMs)} ms`}
            </span>
          ) : null}
        </button>

        {selected ? (
          <div className="flex flex-col gap-2.5 border-t border-line px-3 py-3">
            <div className="grid grid-cols-[92px_minmax(0,1fr)] gap-2">
              <select
                className={`${inputClass} font-mono text-[11px] font-bold`}
                value={step.method}
                onChange={(event) => update({ method: event.target.value })}
                aria-label={`Step ${index + 1} method`}
              >
                {HTTP_METHODS.map((method) => (
                  <option key={method} value={method}>
                    {method}
                  </option>
                ))}
              </select>
              <input
                className={`${inputClass} font-mono`}
                value={step.path}
                onChange={(event) => update({ path: event.target.value })}
                aria-label={`Step ${index + 1} path`}
                data-step-path
              />
            </div>
            <div className="grid grid-cols-[minmax(0,1fr)_minmax(0,1fr)] gap-2">
              <input
                className={inputClass}
                value={step.name}
                onChange={(event) => update({ name: event.target.value })}
                placeholder="Step name"
                aria-label={`Step ${index + 1} name`}
              />
              <select
                className={inputClass}
                value={step.authProfileId ?? ''}
                onChange={(event) => update({ authProfileId: event.target.value || null })}
                aria-label={`Step ${index + 1} auth`}
              >
                <option value="">No auth</option>
                {authProfiles.map((profile) => (
                  <option key={profile.id} value={profile.id}>
                    {profile.name} ({profile.kind})
                  </option>
                ))}
              </select>
            </div>
            <textarea
              className="h-[92px] w-full resize-y rounded-md border border-line bg-bg p-2.5 font-mono text-[11.5px] leading-5 text-ink outline-none focus:border-accent/60"
              value={step.body}
              onChange={(event) => update({ body: event.target.value })}
              placeholder='{ "roomId": "rm_101" }'
              spellCheck={false}
              aria-label={`Step ${index + 1} body`}
              data-step-body
            />

            <div className="flex flex-col gap-1.5">
              <p className="font-mono text-[10px] uppercase tracking-[0.08em] text-faint">Headers</p>
              {step.headers.map((header, headerIndex) => (
                <div key={headerIndex} className="grid grid-cols-[1fr_1.3fr_24px] gap-1.5">
                  <input
                    className={`${inputClass} !text-[11px]`}
                    value={header.key}
                    placeholder="Header name"
                    onChange={(event) => {
                      const next = step.headers.slice();
                      next[headerIndex] = { ...header, key: event.target.value };
                      update({ headers: next });
                    }}
                  />
                  <input
                    className={`${inputClass} !text-[11px]`}
                    value={header.value}
                    placeholder="Value (supports {{variables}})"
                    onChange={(event) => {
                      const next = step.headers.slice();
                      next[headerIndex] = { ...header, value: event.target.value };
                      update({ headers: next });
                    }}
                  />
                  <button
                    type="button"
                    aria-label="Remove header"
                    className="rounded p-1 text-faint hover:text-err"
                    onClick={() => update({ headers: step.headers.filter((_, i) => i !== headerIndex) })}
                  >
                    <X className="h-3 w-3" aria-hidden="true" />
                  </button>
                </div>
              ))}
              <button
                type="button"
                className="inline-flex w-fit items-center gap-1 rounded px-1 py-0.5 text-[11px] text-muted hover:text-ink"
                onClick={() => update({ headers: [...step.headers, { key: '', value: '', enabled: true }] })}
              >
                <Plus className="h-3 w-3" aria-hidden="true" /> Header
              </button>
            </div>

            <div className="flex flex-col gap-1.5">
              <p className="font-mono text-[10px] uppercase tracking-[0.08em] text-faint">Captures</p>
              {step.captures.map((capture, captureIndex) => (
                <div key={captureIndex} className="grid grid-cols-[1fr_1.3fr_24px] gap-1.5">
                  <input
                    className={`${inputClass} !text-[11px]`}
                    value={capture.name}
                    placeholder="variable name"
                    onChange={(event) => {
                      const next = step.captures.slice();
                      next[captureIndex] = { ...capture, name: event.target.value };
                      setCaptures(next);
                    }}
                  />
                  <input
                    className={`${inputClass} !text-[11px]`}
                    value={capture.from}
                    placeholder="body.reservationId"
                    onChange={(event) => {
                      const next = step.captures.slice();
                      next[captureIndex] = { ...capture, from: event.target.value };
                      setCaptures(next);
                    }}
                  />
                  <button
                    type="button"
                    aria-label="Remove capture"
                    className="rounded p-1 text-faint hover:text-err"
                    onClick={() => setCaptures(step.captures.filter((_, i) => i !== captureIndex))}
                  >
                    <X className="h-3 w-3" aria-hidden="true" />
                  </button>
                </div>
              ))}
              <button
                type="button"
                className="inline-flex w-fit items-center gap-1 rounded px-1 py-0.5 text-[11px] text-muted hover:text-ink"
                onClick={() => setCaptures([...step.captures, { name: '', from: 'body.' }])}
              >
                <Plus className="h-3 w-3" aria-hidden="true" /> Capture
              </button>
            </div>

            <div className="flex flex-col gap-1.5">
              <p className="font-mono text-[10px] uppercase tracking-[0.08em] text-faint">Assertions</p>
              {step.assertions.map((assertion, assertionIndex) => (
                <div key={assertion.id || assertionIndex} className="grid grid-cols-[82px_90px_minmax(0,1fr)_84px_24px] gap-1.5">
                  <select
                    className={`${inputClass} !px-1 !text-[10.5px]`}
                    value={assertion.kind}
                    onChange={(event) => {
                      const next = step.assertions.slice();
                      next[assertionIndex] = { ...assertion, kind: event.target.value, path: '' };
                      setAssertions(next);
                    }}
                    aria-label="Assertion kind"
                  >
                    <option value="status">status</option>
                    <option value="body">body</option>
                    <option value="header">header</option>
                  </select>
                  <input
                    className={`${inputClass} !text-[11px]`}
                    value={assertion.path}
                    disabled={assertion.kind === 'status'}
                    placeholder={assertion.kind === 'header' ? 'x-trace' : 'field.path'}
                    onChange={(event) => {
                      const next = step.assertions.slice();
                      next[assertionIndex] = { ...assertion, path: event.target.value };
                      setAssertions(next);
                    }}
                    aria-label="Assertion path"
                  />
                  <input
                    className={`${inputClass} !text-[11px]`}
                    value={expectedText(assertion.expected)}
                    placeholder={assertion.kind === 'status' ? '200' : 'value'}
                    onChange={(event) => {
                      const next = step.assertions.slice();
                      next[assertionIndex] = {
                        ...assertion,
                        expected: parseExpected(event.target.value, assertion.kind),
                      };
                      setAssertions(next);
                    }}
                    aria-label="Assertion expected"
                  />
                  <select
                    className={`${inputClass} !px-1 !text-[10.5px]`}
                    value={assertion.op}
                    onChange={(event) => {
                      const next = step.assertions.slice();
                      next[assertionIndex] = { ...assertion, op: event.target.value };
                      setAssertions(next);
                    }}
                    aria-label="Assertion operator"
                  >
                    {['eq', 'ne', 'contains', 'exists', 'gt', 'lt', 'lte'].map((op) => (
                      <option key={op} value={op}>
                        {op}
                      </option>
                    ))}
                  </select>
                  <button
                    type="button"
                    aria-label="Remove assertion"
                    className="rounded p-1 text-faint hover:text-err"
                    onClick={() => setAssertions(step.assertions.filter((_, i) => i !== assertionIndex))}
                  >
                    <X className="h-3 w-3" aria-hidden="true" />
                  </button>
                </div>
              ))}
              <button
                type="button"
                className="inline-flex w-fit items-center gap-1 rounded px-1 py-0.5 text-[11px] text-muted hover:text-ink"
                onClick={() =>
                  setAssertions([
                    ...step.assertions,
                    { id: `as_${Date.now()}_${step.assertions.length}`, kind: 'status', path: '', op: 'eq', expected: 200, label: '' },
                  ])
                }
              >
                <Plus className="h-3 w-3" aria-hidden="true" /> Assertion
              </button>
            </div>

            {reportStep && reportStep.captures && Object.keys(reportStep.captures).length > 0 ? (
              <div className="flex flex-wrap gap-1.5">
                {Object.entries(reportStep.captures).map(([key, value]) => (
                  <span key={key} className="rounded border border-warn/35 bg-warn/10 px-2 py-0.5 font-mono text-[10.5px] text-warn">
                    captured: {key} ← {displayVar(value, variables)}
                  </span>
                ))}
              </div>
            ) : null}
            {reportStep && reportStep.assertions.length > 0 ? (
              <div className="flex flex-wrap gap-1.5" data-step-assertions>
                {reportStep.assertions.map((result) => (
                  <span
                    key={result.id || result.label}
                    className={`inline-flex items-center gap-1 rounded border px-2 py-0.5 font-mono text-[10.5px] ${
                      result.ok ? 'border-ok/35 bg-ok/10 text-ok' : 'border-err/40 bg-err/10 text-err'
                    }`}
                  >
                    {result.label} {result.ok ? '✓' : '✕'}
                  </span>
                ))}
              </div>
            ) : null}
            {reportStep?.error ? (
              <p className="rounded-md border border-err/40 bg-err/10 px-2.5 py-2 text-[11.5px] text-err" data-step-error>
                {reportStep.error}
              </p>
            ) : null}

            <div className="flex flex-wrap items-center gap-2 pt-1">
              <button type="button" className={buttonClass} onClick={onRunStep} disabled={running} data-run-step>
                <Play className="h-3.5 w-3.5" aria-hidden="true" /> Run step
              </button>
              <button type="button" className={`${buttonClass} ml-auto text-faint hover:text-err`} onClick={onRemove} data-remove-step>
                <Trash2 className="h-3.5 w-3.5" aria-hidden="true" /> Remove
              </button>
            </div>
          </div>
        ) : null}
      </div>
    </div>
  );
}

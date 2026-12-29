import React from 'react';
import { Check, ChevronDown, ChevronUp, CircleAlert, Eye, GripVertical, Minus, Pencil, Play, Plus, Trash2, X } from 'lucide-react';
import type { ApiAssertion, AuthProfile, ScenarioStep, StepReport } from './types';
import { HTTP_METHODS } from './types';
import { AuthLock, IconAction, MethodBadge, fieldClass } from './ui';

interface Props {
  step: ScenarioStep;
  index: number;
  total: number;
  selected: boolean;
  expanded: boolean;
  editing: boolean;
  authProfiles: AuthProfile[];
  reportStep: StepReport | null;
  variables: Record<string, string>;
  running: boolean;
  dragging: boolean;
  dropTarget: boolean;
  onToggle: () => void;
  onToggleEdit: () => void;
  onCollapse: () => void;
  onChange: (next: ScenarioStep) => void;
  onRemove: () => void;
  onMoveUp: () => void;
  onMoveDown: () => void;
  onRunStep: () => void;
  onDragHandleDown: (event: React.PointerEvent<HTMLElement>) => void;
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
  return typeof value === 'string' ? value : JSON.stringify(value ?? '');
}

function displayVar(value: string, variables: Record<string, string>): string {
  return variables[value] ?? value;
}

/** Variable tokens ({{name}}) referenced by a step, excluding baseUrl; shown as linked pills. */
function stepVariables(step: ScenarioStep): string[] {
  const tokens = `${step.path} ${step.body} ${step.headers.map((header) => header.value).join(' ')}`.match(/\{\{\s*([a-zA-Z0-9_]+)\s*\}\}/g) ?? [];
  const names = tokens.map((token) => token.replace(/[{}\s]/g, '')).filter((name) => name !== 'baseUrl');
  return [...new Set(names)].slice(0, 3);
}

/** Human-readable assertion summary shown before a run, when only the config is known. */
function assertionSummary(assertion: ApiAssertion): string {
  if (assertion.label) return assertion.label;
  const target = assertion.kind === 'status' ? 'status' : `${assertion.kind}.${assertion.path}`;
  return `${target} ${assertion.op} ${expectedText(assertion.expected)}`;
}

/** One ordered scenario step: compact plan card, preview when expanded, editor behind the edit toggle. */
export default function ScenarioStepCard({
  step, index, total, selected, expanded, editing, authProfiles, reportStep, variables, running,
  dragging, dropTarget, onToggle, onToggleEdit, onCollapse, onChange, onRemove, onMoveUp, onMoveDown, onRunStep,
  onDragHandleDown,
}: Props) {
  const state = reportStep?.state;
  const failed = state === 'failed';
  const skipped = state === 'skipped';
  const done = state === 'done';
  const update = (patch: Partial<ScenarioStep>) => onChange({ ...step, ...patch });
  const setCaptures = (captures: ScenarioStep['captures']) => update({ captures });
  const setAssertions = (assertions: ApiAssertion[]) => update({ assertions });

  const cardTone = failed ? 'api-step-failed' : selected ? 'api-step-selected' : '';
  const animation = dragging ? 'api-dragging' : running ? 'api-step-running' : reportStep ? 'api-result-in' : 'api-step-enter';

  return (
    <div
      className={`relative flex gap-3 rounded-[9px] transition-opacity ${dropTarget ? 'api-drop-target' : ''}`}
      data-scenario-step={step.id || index}
      data-expanded={expanded ? 'true' : 'false'}
    >
      <div className="relative flex w-6 shrink-0 flex-col items-center pt-2.5">
        <span className={`grid h-[22px] w-[22px] place-items-center rounded-full border text-[10px] font-semibold transition-transform ${failed ? 'border-err bg-err text-white' : selected ? 'scale-110 border-accent bg-accent text-accent-ink' : done ? 'border-ok/50 bg-ok/15 text-ok' : 'border-line-strong bg-surface text-muted'}`}>
          {index + 1}
        </span>
        {index < total - 1 ? <span className="mt-1 w-px flex-1 bg-line" aria-hidden="true" /> : null}
      </div>
      <div className={`api-step-card min-w-0 flex-1 overflow-hidden ${cardTone} ${animation} ${skipped ? 'opacity-55' : ''}`} style={{ animationDelay: running ? `${index * 70}ms` : undefined }}>
        <div className="flex items-center gap-1.5 px-2.5 py-2">
          <span
            className={`api-drag-handle api-icon-btn sm !border-transparent !bg-transparent !px-0 text-faint ${running ? 'pointer-events-none opacity-40' : ''}`}
            role="button"
            aria-label={`Drag step ${index + 1} to reorder`}
            title="Drag to reorder"
            data-drag-handle
            onPointerDown={onDragHandleDown}
          >
            <GripVertical className="h-3.5 w-3.5" aria-hidden="true" />
          </span>
          <button type="button" onClick={onToggle} className="flex min-w-0 flex-1 items-center gap-2 text-left" aria-expanded={expanded} data-step-toggle>
            <MethodBadge method={step.method} tone={failed ? 'failed' : skipped ? 'skipped' : 'normal'} />
            <span className="min-w-0 flex-1">
              <span className="block truncate font-mono text-[12.5px] font-medium text-ink">{step.path}</span>
              {step.name ? <span className="block truncate text-[10.5px] text-faint">{step.name}</span> : null}
            </span>
            {step.authProfileId ? <AuthLock title="Auth profile applied" /> : null}
            {!expanded && stepVariables(step).length > 0 ? (
              <span className="flex shrink-0 items-center gap-1">
                {stepVariables(step).map((name) => (
                  <span key={name} className="api-var-pill">{`{{${name}}}`}</span>
                ))}
              </span>
            ) : null}
            {reportStep ? (
              <span className={`flex shrink-0 items-center gap-1 font-mono text-[10.5px] ${failed ? 'text-err' : skipped ? 'text-faint' : 'text-muted'}`}>
                {failed ? <CircleAlert className="h-3 w-3" aria-hidden="true" /> : done ? <Check className="h-3 w-3 text-ok api-pop" aria-hidden="true" /> : null}
                {skipped ? 'skipped' : `${failed ? 'failed' : 'done'} · ${Math.round(reportStep.durationMs)} ms`}
              </span>
            ) : null}
          </button>
          <div className="flex shrink-0 items-center gap-0.5">
            <IconAction label={`Move step ${index + 1} up`} size="sm" variant="ghost" onClick={onMoveUp} disabled={index === 0 || running}>
              <ChevronUp className="h-3.5 w-3.5" aria-hidden="true" />
            </IconAction>
            <IconAction label={`Move step ${index + 1} down`} size="sm" variant="ghost" onClick={onMoveDown} disabled={index === total - 1 || running}>
              <ChevronDown className="h-3.5 w-3.5" aria-hidden="true" />
            </IconAction>
            {expanded ? (
              <>
                <IconAction
                  label={editing ? `Preview step ${index + 1}` : `Edit step ${index + 1}`}
                  size="sm"
                  variant="ghost"
                  onClick={onToggleEdit}
                  className={editing ? '!text-accent' : ''}
                  data-edit-step
                >
                  {editing ? <Eye className="h-3.5 w-3.5" aria-hidden="true" /> : <Pencil className="h-3.5 w-3.5" aria-hidden="true" />}
                </IconAction>
                <IconAction label={`Minimize step ${index + 1}`} size="sm" variant="ghost" onClick={onCollapse} data-minimize-step>
                  <Minus className="h-3.5 w-3.5" aria-hidden="true" />
                </IconAction>
              </>
            ) : null}
          </div>
        </div>

        {expanded ? (
          <div className="api-enter flex flex-col gap-2 border-t border-line/80 px-3 pb-3 pt-2.5">
            {editing ? (
              <div className="flex flex-col gap-2" data-step-editor>
                <div className="grid grid-cols-[86px_minmax(0,1fr)] gap-1.5">
                  <select className={`${fieldClass} font-mono text-[11px] font-bold`} value={step.method} onChange={(event) => update({ method: event.target.value })} aria-label={`Step ${index + 1} method`}>
                    {HTTP_METHODS.map((method) => <option key={method} value={method}>{method}</option>)}
                  </select>
                  <input className={`${fieldClass} font-mono`} value={step.path} onChange={(event) => update({ path: event.target.value })} aria-label={`Step ${index + 1} path`} data-step-path />
                </div>
                <div className="grid grid-cols-2 gap-1.5">
                  <input className={fieldClass} value={step.name} onChange={(event) => update({ name: event.target.value })} placeholder="Step name" aria-label={`Step ${index + 1} name`} />
                  <select className={fieldClass} value={step.authProfileId ?? ''} onChange={(event) => update({ authProfileId: event.target.value || null })} aria-label={`Step ${index + 1} auth`}>
                    <option value="">No auth</option>
                    {authProfiles.map((profile) => <option key={profile.id} value={profile.id}>{profile.name} ({profile.kind})</option>)}
                  </select>
                </div>
                <textarea
                  className={`${fieldClass} h-[72px] resize-y font-mono text-[11.5px] leading-5`}
                  value={step.body}
                  onChange={(event) => update({ body: event.target.value })}
                  placeholder='{ "roomId": "rm_101" }'
                  spellCheck={false}
                  aria-label={`Step ${index + 1} body`}
                  data-step-body
                />
                <div className="flex flex-col gap-1">
                  <div className="flex items-center justify-between">
                    <p className="api-label">Headers</p>
                    <IconAction label="Add step header" size="sm" variant="ghost" onClick={() => update({ headers: [...step.headers, { key: '', value: '', enabled: true }] })}>
                      <Plus className="h-3.5 w-3.5" aria-hidden="true" />
                    </IconAction>
                  </div>
                  {step.headers.map((header, headerIndex) => (
                    <div key={headerIndex} className="grid grid-cols-[1fr_1.3fr_28px] gap-1.5">
                      <input className={fieldClass} value={header.key} placeholder="Header name" onChange={(event) => { const next = step.headers.slice(); next[headerIndex] = { ...header, key: event.target.value }; update({ headers: next }); }} />
                      <input className={fieldClass} value={header.value} placeholder="Value ({{variables}})" onChange={(event) => { const next = step.headers.slice(); next[headerIndex] = { ...header, value: event.target.value }; update({ headers: next }); }} />
                      <IconAction label="Remove header" size="sm" variant="ghost" onClick={() => update({ headers: step.headers.filter((_, i) => i !== headerIndex) })}>
                        <X className="h-3 w-3" aria-hidden="true" />
                      </IconAction>
                    </div>
                  ))}
                </div>
                <div className="flex flex-col gap-1">
                  <div className="flex items-center justify-between">
                    <p className="api-label">Captures</p>
                    <IconAction label="Add capture" size="sm" variant="ghost" onClick={() => setCaptures([...step.captures, { name: '', from: 'body.' }])}>
                      <Plus className="h-3.5 w-3.5" aria-hidden="true" />
                    </IconAction>
                  </div>
                  {step.captures.map((capture, captureIndex) => (
                    <div key={captureIndex} className="grid grid-cols-[1fr_1.3fr_28px] gap-1.5">
                      <input className={fieldClass} value={capture.name} placeholder="variable name" onChange={(event) => { const next = step.captures.slice(); next[captureIndex] = { ...capture, name: event.target.value }; setCaptures(next); }} />
                      <input className={fieldClass} value={capture.from} placeholder="body.reservationId" onChange={(event) => { const next = step.captures.slice(); next[captureIndex] = { ...capture, from: event.target.value }; setCaptures(next); }} />
                      <IconAction label="Remove capture" size="sm" variant="ghost" onClick={() => setCaptures(step.captures.filter((_, i) => i !== captureIndex))}>
                        <X className="h-3 w-3" aria-hidden="true" />
                      </IconAction>
                    </div>
                  ))}
                </div>
                <div className="flex flex-col gap-1">
                  <div className="flex items-center justify-between">
                    <p className="api-label">Assertions</p>
                    <IconAction
                      label="Add assertion"
                      size="sm"
                      variant="ghost"
                      onClick={() => setAssertions([...step.assertions, { id: `as_${Date.now()}_${step.assertions.length}`, kind: 'status', path: '', op: 'eq', expected: 200, label: '' }])}
                    >
                      <Plus className="h-3.5 w-3.5" aria-hidden="true" />
                    </IconAction>
                  </div>
                  {step.assertions.map((assertion, assertionIndex) => (
                    <div key={assertion.id || assertionIndex} className="grid grid-cols-[78px_84px_minmax(0,1fr)_76px_28px] gap-1.5">
                      <select className={`${fieldClass} !px-2 !text-[10.5px]`} value={assertion.kind} onChange={(event) => { const next = step.assertions.slice(); next[assertionIndex] = { ...assertion, kind: event.target.value, path: '' }; setAssertions(next); }} aria-label="Assertion kind">
                        <option value="status">status</option><option value="body">body</option><option value="header">header</option>
                      </select>
                      <input className={`${fieldClass} !text-[11px]`} value={assertion.path} disabled={assertion.kind === 'status'} placeholder={assertion.kind === 'header' ? 'x-trace' : 'field.path'} onChange={(event) => { const next = step.assertions.slice(); next[assertionIndex] = { ...assertion, path: event.target.value }; setAssertions(next); }} aria-label="Assertion path" />
                      <input className={`${fieldClass} !text-[11px]`} value={expectedText(assertion.expected)} placeholder={assertion.kind === 'status' ? '200' : 'value'} onChange={(event) => { const next = step.assertions.slice(); next[assertionIndex] = { ...assertion, expected: parseExpected(event.target.value, assertion.kind) }; setAssertions(next); }} aria-label="Assertion expected" />
                      <select className={`${fieldClass} !px-2 !text-[10.5px]`} value={assertion.op} onChange={(event) => { const next = step.assertions.slice(); next[assertionIndex] = { ...assertion, op: event.target.value }; setAssertions(next); }} aria-label="Assertion operator">
                        {['eq', 'ne', 'contains', 'exists', 'gt', 'lt', 'lte'].map((op) => <option key={op} value={op}>{op}</option>)}
                      </select>
                      <IconAction label="Remove assertion" size="sm" variant="ghost" onClick={() => setAssertions(step.assertions.filter((_, i) => i !== assertionIndex))}>
                        <X className="h-3 w-3" aria-hidden="true" />
                      </IconAction>
                    </div>
                  ))}
                </div>
              </div>
            ) : (
              <div className="flex flex-col gap-2" data-step-preview>
                {step.body.trim() ? (
                  <pre className="api-preview max-h-[190px] overflow-auto whitespace-pre-wrap break-words p-3 font-mono text-[11.5px] leading-5 text-ink" data-step-body-preview>{step.body}</pre>
                ) : (
                  <p className="text-[11.5px] text-faint">No request body. Use the edit action for headers, captures or assertions.</p>
                )}
                {reportStep && Object.keys(reportStep.captures).length > 0 ? (
                  <div className="flex flex-wrap gap-1.5">
                    {Object.entries(reportStep.captures).map(([key, value]) => (
                      <span key={key} className="api-pop rounded-full border border-warn/35 bg-warn/10 px-2.5 py-0.5 font-mono text-[10.5px] text-warn">captured: {key} ← {displayVar(value, variables)}</span>
                    ))}
                  </div>
                ) : null}
                {reportStep && reportStep.assertions.length > 0 ? (
                  <div className="flex flex-wrap gap-1.5" data-step-assertions>
                    {reportStep.assertions.map((result, resultIndex) => (
                      <span key={result.id || result.label} className={`api-pop inline-flex items-center gap-1 rounded-full border px-2.5 py-0.5 font-mono text-[10.5px] ${result.ok ? 'border-ok/35 bg-ok/10 text-ok' : 'border-err/40 bg-err/10 text-err'}`} style={{ animationDelay: `${resultIndex * 45}ms` }}>
                        {result.label} {result.ok ? '✓' : '✕'}
                      </span>
                    ))}
                  </div>
                ) : step.assertions.length > 0 ? (
                  <div className="flex flex-wrap gap-1.5" data-step-assertions>
                    {step.assertions.map((assertion, assertionIndex) => (
                      <span key={assertion.id || assertionIndex} className="inline-flex items-center rounded-full border border-line bg-raised/50 px-2.5 py-0.5 font-mono text-[10.5px] text-muted">
                        {assertionSummary(assertion)}
                      </span>
                    ))}
                  </div>
                ) : null}
                {reportStep?.error ? <p className="api-result-in api-banner-error px-3 py-2 text-[11.5px]" data-step-error>{reportStep.error}</p> : null}
                {!reportStep && !step.body.trim() && step.assertions.length === 0 ? (
                  <p className="text-[11.5px] text-faint">Run the scenario to see status, captures and assertion results here.</p>
                ) : null}
              </div>
            )}
            <div className="flex items-center gap-2 pt-0.5">
              <IconAction label="Run this step" onClick={onRunStep} disabled={running} data-run-step>
                <Play className="h-4 w-4" aria-hidden="true" />
              </IconAction>
              <IconAction label="Remove step" variant="danger" className="ml-auto" onClick={onRemove} disabled={running} data-remove-step>
                <Trash2 className="h-4 w-4" aria-hidden="true" />
              </IconAction>
            </div>
          </div>
        ) : null}
      </div>
    </div>
  );
}

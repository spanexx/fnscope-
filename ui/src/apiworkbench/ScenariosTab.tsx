import React, { useEffect, useMemo, useState } from 'react';
import { Check, CircleAlert, Play, Plus, RotateCcw, Save, Trash2 } from 'lucide-react';
import type {
  ApiScenario,
  AuthProfile,
  HttpOutcome,
  ScenarioReport,
  ScenarioStep,
} from './types';
import ResponseView from './ResponseView';
import ScenarioReportPanel from './ScenarioReportPanel';
import ScenarioStepCard from './ScenarioStepCard';
import VariablesPanel from './VariablesPanel';
import { EmptyHint, accentButtonClass, buttonClass, inputClass } from './ui';

interface Props {
  scenarios: ApiScenario[];
  active: ApiScenario | null;
  reports: Record<string, ScenarioReport>;
  authProfiles: AuthProfile[];
  variables: Record<string, string>;
  baseUrl: string;
  running: boolean;
  onVariablesChange: (next: Record<string, string>) => void;
  onSelect: (id: string) => void;
  onNew: () => void;
  onPatch: (scenario: ApiScenario) => void;
  onSave: (scenario: ApiScenario) => Promise<ApiScenario>;
  onDelete: (scenario: ApiScenario) => Promise<void>;
  onRun: (scenario: ApiScenario) => Promise<void>;
  onRunStep: (step: ScenarioStep) => Promise<HttpOutcome>;
  onReset: () => void;
}

function newStep(): ScenarioStep {
  const stamp = Date.now();
  return {
    id: `stp_${stamp}_${Math.random().toString(16).slice(2, 6)}`,
    name: 'New step',
    method: 'POST',
    path: '/',
    headers: [],
    body: '',
    authProfileId: null,
    captures: [],
    assertions: [
      { id: `as_${stamp}`, kind: 'status', path: '', op: 'eq', expected: 200, label: '' },
    ],
  };
}

/** Workflow editor: scenario rail, ordered step cards and the live run report. */
export default function ScenariosTab({
  scenarios,
  active,
  reports,
  authProfiles,
  variables,
  baseUrl,
  running,
  onVariablesChange,
  onSelect,
  onNew,
  onPatch,
  onSave,
  onDelete,
  onRun,
  onRunStep,
  onReset,
}: Props) {
  const [selectedStepId, setSelectedStepId] = useState('');
  const [dirty, setDirty] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [note, setNote] = useState<string | null>(null);
  const [confirmDelete, setConfirmDelete] = useState(false);
  const [filter, setFilter] = useState('');
  const [stepResult, setStepResult] = useState<{ stepId: string; outcome: HttpOutcome } | null>(null);

  useEffect(() => {
    setSelectedStepId(active?.steps[0]?.id ?? '');
    setDirty(false);
    setError(null);
    setNote(null);
    setConfirmDelete(false);
    setStepResult(null);
  }, [active?.id]);

  const report = active ? reports[active.id] ?? null : null;
  const filtered = useMemo(() => {
    const needle = filter.trim().toLowerCase();
    if (!needle) return scenarios;
    return scenarios.filter((scenario) => `${scenario.name} ${scenario.description}`.toLowerCase().includes(needle));
  }, [scenarios, filter]);

  if (!active) {
    return (
      <div className="flex flex-1 flex-col items-center justify-center gap-3 text-center" data-scenarios-empty>
        <p className="text-[13px] text-muted">No scenario selected. Create one to chain requests with captures and assertions.</p>
        <button type="button" className={accentButtonClass} onClick={onNew}>
          <Plus className="h-3.5 w-3.5" aria-hidden="true" /> New scenario
        </button>
      </div>
    );
  }

  const patch = (next: ApiScenario) => {
    onPatch(next);
    setDirty(true);
    setNote(null);
  };
  const patchStep = (index: number, next: ScenarioStep) => {
    const steps = active.steps.slice();
    steps[index] = next;
    patch({ ...active, steps });
  };
  const addStep = () => {
    const step = newStep();
    patch({ ...active, steps: [...active.steps, step] });
    setSelectedStepId(step.id);
  };
  const removeStep = (index: number) => {
    const steps = active.steps.filter((_, item) => item !== index);
    patch({ ...active, steps });
    setSelectedStepId(steps[Math.min(index, steps.length - 1)]?.id ?? '');
  };
  const save = async (): Promise<ApiScenario> => {
    setBusy(true);
    setError(null);
    try {
      const saved = await onSave(active);
      setDirty(false);
      setNote('Saved');
      return saved;
    } catch (err) {
      const message = err instanceof Error ? err.message : String(err);
      setError(message);
      throw err;
    } finally {
      setBusy(false);
    }
  };
  const runAll = async () => {
    setError(null);
    setStepResult(null);
    try {
      const saved = dirty || !active.id ? await save() : active;
      await onRun(saved);
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    }
  };
  const runStep = async () => {
    const index = active.steps.findIndex((step) => step.id === selectedStepId);
    if (index < 0) return;
    setError(null);
    setBusy(true);
    try {
      const saved = dirty ? await save() : active;
      const step = saved.steps[index];
      const outcome = await onRunStep(step);
      setStepResult({ stepId: step.id, outcome });
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setBusy(false);
    }
  };
  const removeScenario = async () => {
    if (!confirmDelete) {
      setConfirmDelete(true);
      return;
    }
    try {
      await onDelete(active);
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    }
  };

  const selectedStep = active.steps.find((step) => step.id === selectedStepId) ?? null;

  return (
    <div className="grid min-h-0 flex-1 grid-cols-[268px_minmax(0,1fr)_392px]" data-scenarios-tab>
      <aside className="flex min-h-0 flex-col gap-3 overflow-y-auto border-r border-line bg-bg p-3">
        <input
          className={inputClass}
          placeholder="Filter scenarios…"
          value={filter}
          onChange={(event) => setFilter(event.target.value)}
          aria-label="Filter scenarios"
        />
        <div className="flex flex-col gap-1" data-scenario-list>
          {filtered.map((scenario) => {
            const scenarioReport = reports[scenario.id];
            const scoring = scenarioReport
              ? scenarioReport.ok
                ? 'text-ok'
                : 'text-err'
              : 'text-faint';
            return (
              <button
                key={scenario.id}
                type="button"
                onClick={() => onSelect(scenario.id)}
                data-scenario-row={scenario.id}
                className={`flex items-start justify-between gap-2 rounded-md border px-2.5 py-2 text-left transition-colors ${
                  scenario.id === active.id
                    ? 'border-accent/40 bg-accent/10'
                    : 'border-transparent hover:bg-raised'
                }`}
              >
                <span className="min-w-0">
                  <span className="block truncate text-[12.5px] font-medium text-ink">{scenario.name}</span>
                  <span className="block text-[10.5px] text-faint">
                    {scenario.steps.length} steps
                    {scenarioReport
                      ? ` · ${Math.round(scenarioReport.durationMs)} ms · ${scenarioReport.ok ? 'passed' : 'failed'}`
                      : ' · not run'}
                  </span>
                </span>
                {scenarioReport ? (
                  scenarioReport.ok ? (
                    <Check className={`mt-0.5 h-3.5 w-3.5 shrink-0 ${scoring}`} aria-label="Passed" />
                  ) : (
                    <CircleAlert className={`mt-0.5 h-3.5 w-3.5 shrink-0 ${scoring}`} aria-label="Failed" />
                  )
                ) : (
                  <span className="mt-1 h-2.5 w-2.5 shrink-0 rounded-full border border-line-strong" aria-label="Not run" />
                )}
              </button>
            );
          })}
        </div>
        <button type="button" className={`${buttonClass} justify-center border-dashed`} onClick={onNew} data-new-scenario>
          <Plus className="h-3.5 w-3.5" aria-hidden="true" /> New scenario
        </button>
        <div className="border-t border-line pt-3">
          <VariablesPanel baseUrl={baseUrl} variables={variables} onChange={onVariablesChange} />
        </div>
      </aside>

      <section className="flex min-h-0 flex-col bg-surface">
        <div className="flex shrink-0 flex-wrap items-start gap-2 border-b border-line p-3">
          <div className="min-w-[200px] flex-1">
            <input
              className="w-full border-none bg-transparent font-serif text-[20px] font-semibold text-ink outline-none placeholder:text-faint"
              value={active.name}
              onChange={(event) => patch({ ...active, name: event.target.value })}
              placeholder="Scenario name"
              aria-label="Scenario name"
              data-scenario-name
            />
            <input
              className="w-full border-none bg-transparent text-[12px] text-muted outline-none placeholder:text-faint"
              value={active.description}
              onChange={(event) => patch({ ...active, description: event.target.value })}
              placeholder="Describe what this workflow proves"
              aria-label="Scenario description"
            />
          </div>
          <div className="flex flex-wrap items-center gap-2">
            <button type="button" className={buttonClass} onClick={() => void save().catch(() => undefined)} disabled={busy} data-save-scenario>
              <Save className="h-3.5 w-3.5" aria-hidden="true" /> Save
            </button>
            <button type="button" className={accentButtonClass} onClick={() => void runAll()} disabled={running || busy} data-run-all>
              <Play className="h-3.5 w-3.5" aria-hidden="true" /> {running ? 'Running…' : 'Run all'}
            </button>
            <button type="button" className={buttonClass} onClick={() => void runStep()} disabled={!selectedStep || running || busy} data-run-all-step>
              <Play className="h-3.5 w-3.5" aria-hidden="true" /> Run step
            </button>
            <button
              type="button"
              className={buttonClass}
              onClick={() => {
                onReset();
                setStepResult(null);
              }}
            >
              <RotateCcw className="h-3.5 w-3.5" aria-hidden="true" /> Reset
            </button>
            <button type="button" className={`${buttonClass} ${confirmDelete ? 'border-err/60 text-err' : 'text-faint hover:text-err'}`} onClick={() => void removeScenario()}>
              <Trash2 className="h-3.5 w-3.5" aria-hidden="true" /> {confirmDelete ? 'Confirm' : 'Delete'}
            </button>
          </div>
        </div>
        <div className="flex shrink-0 items-center gap-2 px-3 py-1.5 text-[11px]">
          {note ? <span className="text-ok" data-scenario-note>{note}</span> : null}
          {dirty ? <span className="text-warn">unsaved changes</span> : null}
          {error ? (
            <span className="rounded border border-err/40 bg-err/10 px-2 py-1 text-err" data-scenario-error>
              {error}
            </span>
          ) : null}
        </div>
        <div className="min-h-0 flex-1 overflow-y-auto p-3">
          <div className="flex flex-col gap-2.5">
            {active.steps.map((step, index) => (
              <ScenarioStepCard
                key={step.id || index}
                step={step}
                index={index}
                selected={step.id === selectedStepId}
                authProfiles={authProfiles}
                reportStep={report?.steps.find((item) => item.id === step.id) ?? null}
                variables={variables}
                onSelect={() => setSelectedStepId(step.id)}
                onChange={(next) => patchStep(index, next)}
                onRemove={() => removeStep(index)}
                onRunStep={() => void runStep()}
                running={running || busy}
              />
            ))}
            <button
              type="button"
              onClick={addStep}
              className="flex w-full items-center gap-2 rounded-lg border border-dashed border-line-strong px-3 py-3 text-left text-[12.5px] text-muted transition-colors hover:border-accent/50 hover:text-ink"
              data-add-step
            >
              <Plus className="h-4 w-4" aria-hidden="true" />
              <span>
                <span className="block font-medium">Add step</span>
                <span className="block text-[10.5px] text-faint">From endpoint… Duplicate · Raw request</span>
              </span>
            </button>
          </div>
          {stepResult ? (
            <div className="mt-3 overflow-hidden rounded-lg border border-line bg-bg" data-step-result>
              <div className="flex items-center justify-between border-b border-line px-3 py-2 text-[11.5px] font-medium text-muted">
                <span>Step preview · {stepResult.outcome.method}</span>
                <button type="button" className="text-faint hover:text-ink" onClick={() => setStepResult(null)}>
                  Close
                </button>
              </div>
              <ResponseView outcome={stepResult.outcome} requestSpec={selectedStep} compact />
            </div>
          ) : null}
        </div>
      </section>

      <ScenarioReportPanel
        report={report}
        scenario={active}
        baseUrl={baseUrl}
        running={running}
        selectedStepId={selectedStepId}
        variables={variables}
        onVariablesChange={onVariablesChange}
        onSelectStep={setSelectedStepId}
      />
    </div>
  );
}

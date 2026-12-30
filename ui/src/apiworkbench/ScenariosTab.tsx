import React, { useEffect, useMemo, useState } from 'react';
import { Check, CircleAlert, Play, Plus, RotateCcw, Save, Search, Trash2 } from 'lucide-react';
import type { ApiScenario, AuthProfile, HttpOutcome, ScenarioReport, ScenarioStep } from './types';
import ScenarioReportPanel from './ScenarioReportPanel';
import ScenarioStepCard from './ScenarioStepCard';
import VariablesPanel from './VariablesPanel';
import { setWorkbenchSelection } from './contextBridge';
import { ResizeHandle, useResizableColumns } from './resizable';
import { EmptyHint, IconAction, RailScroll, fieldClass } from './ui';

interface Props {
  tabs?: React.ReactNode;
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
    assertions: [{ id: `as_${stamp}`, kind: 'status', path: '', op: 'eq', expected: 200, label: '' }],
  };
}

function reorder<T>(items: T[], from: number, to: number): T[] {
  const next = items.slice();
  const [moved] = next.splice(from, 1);
  next.splice(to, 0, moved);
  return next;
}

/** Workflow editor: scenario rail, draggable/minimizable step cards and the live run report. */
export default function ScenariosTab({
  tabs, scenarios, active, reports, authProfiles, variables, baseUrl, running,
  onVariablesChange, onSelect, onNew, onPatch, onSave, onDelete, onRun, onRunStep, onReset,
}: Props) {
  const [selectedStepId, setSelectedStepId] = useState('');
  const [expandedStepId, setExpandedStepId] = useState('');
  const [editingStepId, setEditingStepId] = useState('');
  const [dirty, setDirty] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [note, setNote] = useState<string | null>(null);
  const [confirmDelete, setConfirmDelete] = useState(false);
  const [filter, setFilter] = useState('');
  const [stepResult, setStepResult] = useState<{ stepId: string; outcome: HttpOutcome } | null>(null);
  const [dragState, setDragState] = useState<{ index: number; dropIndex: number | null } | null>(null);
  const cols = useResizableColumns();
  const dragIndex = dragState?.index ?? null;
  const dropIndex = dragState?.dropIndex ?? null;

  useEffect(() => {
    const first = active?.steps[0]?.id ?? '';
    setSelectedStepId(first);
    setExpandedStepId(first);
    setEditingStepId('');
    setDirty(false);
    setError(null);
    setNote(null);
    setConfirmDelete(false);
    setStepResult(null);
    setDragState(null);
  }, [active?.id]);

  const report = active ? reports[active.id] ?? null : null;

  useEffect(() => {
    setWorkbenchSelection({ scenarioId: active?.id ?? '', stepId: selectedStepId, scenarioDirty: dirty });
  }, [active?.id, selectedStepId, dirty]);
  const filtered = useMemo(() => {
    const needle = filter.trim().toLowerCase();
    if (!needle) return scenarios;
    return scenarios.filter((scenario) => `${scenario.name} ${scenario.description}`.toLowerCase().includes(needle));
  }, [scenarios, filter]);

  if (!active) {
    return (
      <div className="flex flex-1 flex-col items-center justify-center gap-4 text-center" data-scenarios-empty>
        <p className="max-w-[320px] text-[13px] leading-6 text-muted">No scenario selected. Create one to chain requests with captures and assertions.</p>
        <IconAction label="New scenario" variant="primary" onClick={onNew}>
          <Plus className="h-4 w-4" aria-hidden="true" />
        </IconAction>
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
    setExpandedStepId(step.id);
    setEditingStepId(step.id);
  };
  const removeStep = (index: number) => {
    const steps = active.steps.filter((_, item) => item !== index);
    const nextSelected = steps[Math.min(index, steps.length - 1)]?.id ?? '';
    patch({ ...active, steps });
    setSelectedStepId(nextSelected);
    setExpandedStepId(nextSelected);
    setEditingStepId('');
  };
  const moveStep = (index: number, delta: number) => {
    const target = index + delta;
    if (target < 0 || target >= active.steps.length) return;
    patch({ ...active, steps: reorder(active.steps, index, target) });
  };
  const beginDrag = (index: number, event: React.PointerEvent<HTMLElement>) => {
    if (event.pointerType === 'mouse' && event.button !== 0) return;
    if (running || busy) return;
    event.preventDefault();
    event.stopPropagation();
    const cards = () => Array.from(document.querySelectorAll<HTMLElement>('[data-step-list] [data-scenario-step]'));
    if (cards().length === 0) return;
    let target: number | null = null;
    setDragState({ index, dropIndex: null });
    const previousCursor = document.body.style.cursor;
    const previousSelect = document.body.style.userSelect;
    document.body.style.cursor = 'grabbing';
    document.body.style.userSelect = 'none';
    const targetAt = (clientY: number): number | null => {
      const list = document.querySelector<HTMLElement>('[data-step-list]');
      if (!list) return null;
      const bounds = list.getBoundingClientRect();
      if (clientY < bounds.top - 16 || clientY > bounds.bottom + 16) return null;
      let nearest = index;
      let best = Number.POSITIVE_INFINITY;
      cards().forEach((card, cardIndex) => {
        const rect = card.getBoundingClientRect();
        const distance = Math.abs(clientY - (rect.top + rect.height / 2));
        if (distance < best) {
          best = distance;
          nearest = cardIndex;
        }
      });
      return nearest;
    };
    const onMove = (move: PointerEvent) => {
      const next = targetAt(move.clientY);
      if (next !== target) {
        target = next;
        setDragState({ index, dropIndex: next });
      }
    };
    const cleanup = () => {
      document.body.style.cursor = previousCursor;
      document.body.style.userSelect = previousSelect;
      window.removeEventListener('pointermove', onMove);
      window.removeEventListener('pointerup', onUp);
      window.removeEventListener('pointercancel', onCancel);
      window.removeEventListener('keydown', onKey);
      window.removeEventListener('blur', onCancel);
    };
    const finish = () => {
      cleanup();
      setDragState(null);
    };
    const onUp = (up: PointerEvent) => {
      const targetIndex = targetAt(up.clientY);
      finish();
      if (targetIndex === null || targetIndex === index) return;
      const steps = reorder(active.steps, index, targetIndex);
      patch({ ...active, steps });
      setSelectedStepId(steps[targetIndex].id);
      setExpandedStepId(steps[targetIndex].id);
    };
    const onCancel = () => finish();
    const onKey = (keyEvent: KeyboardEvent) => {
      if (keyEvent.key === 'Escape') finish();
    };
    window.addEventListener('pointermove', onMove);
    window.addEventListener('pointerup', onUp);
    window.addEventListener('pointercancel', onCancel);
    window.addEventListener('keydown', onKey);
    window.addEventListener('blur', onCancel);
  };
  const toggleStep = (id: string) => {
    if (selectedStepId === id && expandedStepId === id) {
      setExpandedStepId('');
      return;
    }
    setSelectedStepId(id);
    setExpandedStepId(id);
  };
  const collapseStep = (id: string) => {
    if (expandedStepId === id) setExpandedStepId('');
    if (editingStepId === id) setEditingStepId('');
  };
  const openStep = (id: string) => {
    setSelectedStepId(id);
    setExpandedStepId(id);
    setEditingStepId('');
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
      const startedAt = Date.now();
      const saved = dirty ? await save() : active;
      const step = saved.steps[index];
      const outcome = await onRunStep(step);
      const remaining = 450 - (Date.now() - startedAt);
      if (remaining > 0) await new Promise((resolve) => window.setTimeout(resolve, remaining));
      setStepResult({ stepId: step.id, outcome });
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setBusy(false);
    }
  };
  const removeScenario = async () => {
    if (!confirmDelete) return setConfirmDelete(true);
    try {
      await onDelete(active);
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    }
  };

  const selectedStep = active.steps.find((step) => step.id === selectedStepId) ?? null;
  const visualRunning = running || busy;

  return (
    <div className="grid min-h-0 flex-1" style={{ gridTemplateColumns: `${cols.left}px minmax(0,1fr) ${cols.right}px` }} data-scenarios-tab data-scenario-running={visualRunning ? 'true' : 'false'}>
      <aside className="api-rail relative flex min-h-0 flex-col gap-2.5 overflow-y-auto p-3 [scrollbar-width:none] [&::-webkit-scrollbar]:hidden">
        {tabs}
        <div className="relative shrink-0">
          <Search className="pointer-events-none absolute left-2.5 top-1/2 h-3.5 w-3.5 -translate-y-1/2 text-faint" aria-hidden="true" />
          <input className={`${fieldClass} !pl-8`} placeholder="Filter scenarios…" value={filter} onChange={(event) => setFilter(event.target.value)} aria-label="Filter scenarios" />
        </div>
        <RailScroll maxHeightClass="max-h-[260px]" dataRailScroll="scenarios">
          <div className="flex flex-col gap-0.5" data-scenario-list>
            {filtered.map((scenario) => {
              const scenarioReport = reports[scenario.id];
              return (
                <button
                  key={scenario.id}
                  type="button"
                  onClick={() => onSelect(scenario.id)}
                  data-scenario-row={scenario.id}
                  className={`api-enter group api-rail-row flex w-full items-start justify-between gap-2 py-2 text-left transition-colors ${
                    scenario.id === active.id ? 'api-rail-row-active' : 'rounded-r-[8px] hover:bg-raised/50'
                  }`}
                >
                  <span className="min-w-0">
                    <span className="block truncate text-[12.5px] font-medium text-ink">{scenario.name}</span>
                    <span className="block text-[10.5px] text-faint">
                      {scenario.steps.length} steps{scenarioReport ? ` · ${Math.round(scenarioReport.durationMs)} ms · ${scenarioReport.ok ? 'passed' : 'failed'}` : ' · not run'}
                    </span>
                  </span>
                  {scenarioReport ? (
                    scenarioReport.ok ? <Check className="mt-0.5 h-3.5 w-3.5 shrink-0 text-ok api-pop" aria-label="Passed" /> : <CircleAlert className="mt-0.5 h-3.5 w-3.5 shrink-0 text-err api-pop" aria-label="Failed" />
                  ) : <span className="mt-1 h-3 w-3 shrink-0 rounded-full border border-line-strong" aria-label="Not run" />}
                </button>
              );
            })}
          </div>
        </RailScroll>
        <button type="button" onClick={onNew} className="api-dashed-btn shrink-0" data-new-scenario>
          <Plus className="h-3.5 w-3.5" aria-hidden="true" />
          New scenario
        </button>
        <section className="api-divider mt-1 flex min-h-0 shrink-0 flex-col pt-3" data-api-scenarios-variables-section>
          <RailScroll maxHeightClass="max-h-[220px]" dataRailScroll="variables">
            <VariablesPanel baseUrl={baseUrl} variables={variables} onChange={onVariablesChange} />
          </RailScroll>
        </section>
        <ResizeHandle side="left" active={cols.dragging === 'left'} onPointerDown={cols.startLeft} onDoubleClick={cols.resetLeft} />
      </aside>

      <section className="api-pane flex min-h-0 flex-col">
        <div className="api-pane-head flex shrink-0 flex-wrap items-center gap-3 px-4 py-3">
          <div className="min-w-[160px] flex-1">
            <input
              className="api-heading w-full border-none bg-transparent text-[21px] font-semibold text-ink outline-none placeholder:text-faint"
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
          <div className="api-group flex items-center gap-1">
            <IconAction label="Save scenario" variant="ghost" onClick={() => void save().catch(() => undefined)} disabled={busy} data-save-scenario>
              <Save className="h-4 w-4" aria-hidden="true" />
            </IconAction>
            <IconAction label={running ? 'Running all steps' : 'Run all steps'} variant="primary" onClick={() => void runAll()} loading={running} disabled={running || busy} data-run-all>
              {!running ? <Play className="h-4 w-4" aria-hidden="true" /> : null}
            </IconAction>
            <IconAction label="Run selected step" onClick={() => void runStep()} disabled={!selectedStep || running || busy} data-run-all-step>
              <Play className="h-4 w-4" aria-hidden="true" />
            </IconAction>
            <IconAction label="Reset run report" onClick={() => { onReset(); setStepResult(null); }}>
              <RotateCcw className="h-4 w-4" aria-hidden="true" />
            </IconAction>
            <IconAction label={confirmDelete ? 'Confirm delete scenario' : 'Delete scenario'} variant={confirmDelete ? 'danger' : 'default'} onClick={() => void removeScenario()}>
              <Trash2 className="h-4 w-4" aria-hidden="true" />
            </IconAction>
          </div>
        </div>
        <div className="flex h-7 shrink-0 items-center gap-2 px-4 text-[11px]">
          {note ? <Check className="h-3.5 w-3.5 text-ok api-pop" aria-label="Saved" data-scenario-note><title>Saved</title></Check> : null}
          {dirty ? <span className="h-2 w-2 rounded-full bg-warn" title="Unsaved changes" aria-label="Unsaved changes" /> : null}
          {running ? <span className="font-mono text-[10.5px] text-accent api-shimmer rounded-full px-2 py-0.5">running steps…</span> : null}
          {error ? <span className="api-enter api-banner-error px-2.5 py-1" data-scenario-error>{error}</span> : null}
        </div>
        <div className="shrink-0 px-4">
          <div className="api-run-track" data-run-track={visualRunning ? 'running' : 'idle'} aria-hidden="true">
            {visualRunning ? <div className="api-run-sweep" /> : null}
          </div>
        </div>
        <div className="min-h-0 flex-1 overflow-y-auto px-4 py-3">
          <div className="flex flex-col gap-2" data-step-list>
            {active.steps.map((step, index) => (
              <ScenarioStepCard
                key={`${step.id || index}:${report?.steps.find((item) => item.id === step.id)?.state ?? 'idle'}:${running ? 'run' : 'rest'}`}
                step={step}
                index={index}
                total={active.steps.length}
                selected={step.id === selectedStepId}
                expanded={step.id === expandedStepId}
                editing={step.id === editingStepId}
                authProfiles={authProfiles}
                reportStep={report?.steps.find((item) => item.id === step.id) ?? null}
                variables={variables}
                running={visualRunning}
                dragging={dragIndex === index}
                dropTarget={dragIndex !== null && dropIndex === index && dragIndex !== index}
                onToggle={() => toggleStep(step.id)}
                onToggleEdit={() => setEditingStepId((current) => (current === step.id ? '' : step.id))}
                onCollapse={() => collapseStep(step.id)}
                onChange={(next) => patchStep(index, next)}
                onRemove={() => removeStep(index)}
                onMoveUp={() => moveStep(index, -1)}
                onMoveDown={() => moveStep(index, 1)}
                onRunStep={() => void runStep()}
                onDragHandleDown={(event) => beginDrag(index, event)}
              />
            ))}
            <button type="button" onClick={addStep} className="api-dashed-btn !h-auto !flex-col gap-0.5 py-2.5" data-add-step>
              <span className="inline-flex items-center gap-1.5 text-[12.5px]">
                <Plus className="h-4 w-4" aria-hidden="true" />
                Add step
              </span>
              <span className="text-[10.5px] text-faint">From endpoint · Duplicate · Raw request</span>
            </button>
          </div>
        </div>
      </section>

      <ScenarioReportPanel
        report={report}
        scenario={active}
        baseUrl={baseUrl}
        running={visualRunning}
        selectedStepId={selectedStepId}
        stepOutcome={stepResult && stepResult.stepId === selectedStepId ? stepResult.outcome : null}
        variables={variables}
        onVariablesChange={onVariablesChange}
        onSelectStep={openStep}
        resizeHandle={<ResizeHandle side="right" active={cols.dragging === 'right'} onPointerDown={cols.startRight} onDoubleClick={cols.resetRight} />}
      />
    </div>
  );
}

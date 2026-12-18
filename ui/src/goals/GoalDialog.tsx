import React, { useCallback, useEffect, useRef, useState } from 'react';
import {
  AlertCircle,
  BookOpen,
  Check,
  Layers,
  Loader2,
  Plus,
  Sparkles,
  Target,
  Trash2,
  X,
} from 'lucide-react';
import Badge from '../components/Badge';
import Button from '../components/Button';
import IconButton from '../components/IconButton';
import { INPUT, LABEL, TEXTAREA } from '../components/formStyles';
import {
  approveGoalRevision,
  createConcept,
  createGoal,
  deleteConcept,
  deleteGoal,
  fetchConcepts,
  fetchGoalDetail,
  fetchGoals,
  fetchPlans,
  rejectGoalRevision,
  updateGoal,
  updateGoalState,
} from '../api';
import {
  conceptName,
  normalizeGoalState,
  parseGoalText,
  patchStatusLabel,
  planProgress,
  type ConceptRecord,
  type GoalDetailResult,
  type GoalRecord,
  type GoalState,
  type PlanRecord,
} from '../lib/goals';
import type { ScopeDescriptor } from '../lib/types';
import { useFocusTrap } from '../state/useFocusTrap';

interface GoalDialogProps {
  open: boolean;
  scope: ScopeDescriptor | null;
  onClose: () => void;
  onOpenSchema: (schemaId: string) => void;
  onOpenDraft: (draftId: string) => void;
  onAskAssistant?: () => void;
}

type Tab = 'goal' | 'concept' | 'plan';

function errorMessage(error: unknown): string {
  return error instanceof Error ? error.message : String(error);
}

function patchTone(status: string): 'ok' | 'warn' | 'neutral' {
  if (status === 'done') return 'ok';
  if (status === 'in_progress') return 'warn';
  return 'neutral';
}

/**
 * Goal workspace modal: import/edit the user-owned goal, approve agent
 * proposals, swap planning concepts and read plans patch by patch.
 */
export default function GoalDialog({
  open,
  scope,
  onClose,
  onOpenSchema,
  onOpenDraft,
  onAskAssistant,
}: GoalDialogProps) {
  const dialogRef = useRef<HTMLElement>(null);
  const [tab, setTab] = useState<Tab>('goal');
  const [loading, setLoading] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const [goals, setGoals] = useState<GoalRecord[]>([]);
  const [goalState, setGoalState] = useState<GoalState>({
    activeGoalId: null,
    activeConceptId: 'builtin-default',
  });
  const [concepts, setConcepts] = useState<ConceptRecord[]>([]);
  const [activeConceptId, setActiveConceptId] = useState('builtin-default');
  const [plans, setPlans] = useState<PlanRecord[]>([]);
  const [selectedGoalId, setSelectedGoalId] = useState<string | null>(null);
  const [detail, setDetail] = useState<GoalDetailResult | null>(null);
  const [goalText, setGoalText] = useState('');
  const [editTitle, setEditTitle] = useState('');
  const [editIntent, setEditIntent] = useState('');
  const [editConstraints, setEditConstraints] = useState('');
  const [conceptNameInput, setConceptNameInput] = useState('');
  const [conceptDescription, setConceptDescription] = useState('');
  const [conceptInstructions, setConceptInstructions] = useState('');

  const requestClose = useCallback(() => {
    if (!busy) onClose();
  }, [busy, onClose]);

  useFocusTrap(dialogRef, open, requestClose, { initialFocus: true, restoreFocus: true });

  const load = useCallback(
    async (preferGoalId?: string | null) => {
      if (!scope || scope.compatibility) return;
      setLoading(true);
      setError(null);
      try {
        const [goalResult, conceptResult, planResult] = await Promise.all([
          fetchGoals(scope),
          fetchConcepts(scope),
          fetchPlans(scope),
        ]);
        const loadedState = normalizeGoalState(goalResult.state);
        setGoals(goalResult.goals);
        setGoalState(loadedState);
        setConcepts(conceptResult.concepts);
        setActiveConceptId(conceptResult.activeConceptId);
        setPlans(planResult);
        const goalId =
          preferGoalId ||
          loadedState.activeGoalId ||
          goalResult.goals[0]?.id ||
          null;
        setSelectedGoalId(goalId);
        if (goalId) {
          setDetail(await fetchGoalDetail(scope, goalId));
        } else {
          setDetail(null);
        }
      } catch (caught) {
        setError(errorMessage(caught));
      } finally {
        setLoading(false);
      }
    },
    [scope]
  );

  useEffect(() => {
    if (!open || !scope) return;
    setError(null);
    setNotice(null);
    void load();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [open, scope?.id]);

  const activeGoal = detail?.goal ?? null;

  useEffect(() => {
    if (!activeGoal) {
      setEditTitle('');
      setEditIntent('');
      setEditConstraints('');
      return;
    }
    setEditTitle(activeGoal.title);
    setEditIntent(activeGoal.intent);
    setEditConstraints(activeGoal.constraints.join('\n'));
  }, [activeGoal?.id, activeGoal?.revision]);

  if (!open) return null;

  async function perform(
    action: (validScope: ScopeDescriptor) => Promise<void>,
    success?: string
  ) {
    if (!scope || scope.compatibility) return;
    setBusy(true);
    setError(null);
    setNotice(null);
    try {
      await action(scope);
      if (success) setNotice(success);
    } catch (caught) {
      setError(errorMessage(caught));
    } finally {
      setBusy(false);
    }
  }

  async function importGoal() {
    if (!goalText.trim()) {
      setError('Paste a goal as JSON or as plain text (first line title, rest intent).');
      return;
    }
    const fields = parseGoalText(goalText);
    if (!fields.title || !fields.intent) {
      setError('The goal needs a title and an intent.');
      return;
    }
    await perform(async (valid) => {
      const created = await createGoal(valid, fields);
      setGoalText('');
      await load(created.id);
      setTab('goal');
    }, 'Goal imported and activated.');
  }

  async function saveGoalEdit() {
    if (!selectedGoalId || !activeGoal) return;
    if (!editTitle.trim() || !editIntent.trim()) {
      setError('Goal title and intent are required.');
      return;
    }
    await perform(async (valid) => {
      await updateGoal(valid, selectedGoalId, {
        title: editTitle,
        intent: editIntent,
        constraints: editConstraints
          .split(/\r?\n/)
          .map((line) => line.trim())
          .filter(Boolean),
        note: 'edited by user',
      });
      await load(selectedGoalId);
    }, 'Saved a new approved goal revision.');
  }

  async function activateGoal(goalId: string) {
    await perform(async (valid) => {
      await updateGoalState(valid, { activeGoalId: goalId });
      await load(goalId);
    }, 'Active goal changed.');
  }

  async function removeGoal(goalId: string) {
    await perform(async (valid) => {
      await deleteGoal(valid, goalId);
      await load();
    }, 'Goal deleted.');
  }

  async function approveRevision(revision: number) {
    if (!selectedGoalId) return;
    await perform(async (valid) => {
      await approveGoalRevision(valid, selectedGoalId, revision);
      await load(selectedGoalId);
    }, `Approved revision ${revision}.`);
  }

  async function rejectRevision(revision: number) {
    if (!selectedGoalId) return;
    await perform(async (valid) => {
      await rejectGoalRevision(valid, selectedGoalId, revision);
      await load(selectedGoalId);
    }, `Rejected revision ${revision}.`);
  }

  async function chooseConcept(conceptId: string) {
    await perform(async (valid) => {
      const state = await updateGoalState(valid, { activeConceptId: conceptId });
      setGoalState(state);
      setActiveConceptId(state.activeConceptId);
      await load(selectedGoalId);
    }, 'Active concept changed.');
  }

  async function importConcept() {
    if (!conceptNameInput.trim() || !conceptInstructions.trim()) {
      setError('Concept name and instructions are required.');
      return;
    }
    await perform(async (valid) => {
      const concept = await createConcept(valid, {
        name: conceptNameInput.trim(),
        description: conceptDescription.trim(),
        instructions: conceptInstructions.trim(),
      });
      const state = await updateGoalState(valid, { activeConceptId: concept.id });
      setActiveConceptId(state.activeConceptId);
      setConceptNameInput('');
      setConceptDescription('');
      setConceptInstructions('');
      await load(selectedGoalId);
    }, 'Custom concept imported and selected.');
  }

  async function removeConcept(conceptId: string) {
    await perform(async (valid) => {
      await deleteConcept(valid, conceptId);
      await load(selectedGoalId);
    }, 'Custom concept deleted.');
  }

  function openSchema(schemaId: string) {
    onClose();
    onOpenSchema(schemaId);
  }

  function openDraft(draftId: string) {
    onClose();
    onOpenDraft(draftId);
  }

  function askAssistant() {
    onClose();
    onAskAssistant?.();
  }

  const selectedPlans = selectedGoalId
    ? plans.filter((plan) => plan.goalId === selectedGoalId)
    : plans;
  const shownPlans = selectedPlans.length ? selectedPlans : plans;
  const conceptId = activeConceptId || goalState.activeConceptId;
  const activeConcept = concepts.find((concept) => concept.id === conceptId) ?? null;

  return (
    <div className="fixed inset-0 z-[75] grid place-items-center p-3 sm:p-6">
      <button
        type="button"
        className="absolute inset-0 bg-black/45"
        aria-label="Close goal workspace"
        onClick={requestClose}
      />
      <section
        id="fnscope-goal-dialog"
        ref={dialogRef}
        role="dialog"
        aria-modal="true"
        aria-labelledby="fnscope-goal-title"
        className="relative flex max-h-[calc(100dvh-1.5rem)] w-full max-w-[860px] flex-col overflow-hidden rounded-lg border border-line-strong bg-surface shadow-2xl"
      >
        <header className="flex shrink-0 items-start justify-between gap-2 border-b border-line px-4 py-3">
          <div className="flex min-w-0 items-start gap-2">
            <span className="mt-0.5 grid h-7 w-7 shrink-0 place-items-center rounded-full bg-accent/15 text-accent">
              <Target className="h-4 w-4" aria-hidden="true" />
            </span>
            <div className="min-w-0">
              <h2 id="fnscope-goal-title" className="text-[15px] font-medium text-ink">
                Goal workspace
              </h2>
              <p className="mt-0.5 text-[12px] leading-4 text-muted">
                The goal is yours. The assistant plans from it and may only propose goal edits for
                your approval; the planning concept is swappable.
              </p>
            </div>
          </div>
          <IconButton label="Close goal workspace" size="sm" onClick={requestClose} disabled={busy}>
            <X className="h-3.5 w-3.5" aria-hidden="true" />
          </IconButton>
        </header>

        <div
          role="tablist"
          aria-label="Goal workspace sections"
          className="flex shrink-0 gap-1 border-b border-line px-4 py-2"
        >
          {(
            [
              ['goal', 'Goal', Target],
              ['concept', 'Concept', BookOpen],
              ['plan', 'Plan by patch', Layers],
            ] as const
          ).map(([id, label, Icon]) => (
            <button
              key={id}
              type="button"
              role="tab"
              id={`fnscope-goal-tab-${id}`}
              aria-selected={tab === id}
              aria-controls={`fnscope-goal-panel-${id}`}
              onClick={() => setTab(id)}
              className={`inline-flex items-center gap-1.5 rounded-md border px-2.5 py-1.5 text-[12.5px] font-medium transition-colors focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50 ${
                tab === id
                  ? 'border-accent/40 bg-accent/10 text-accent'
                  : 'border-transparent text-muted hover:border-line hover:bg-raised hover:text-ink'
              }`}
            >
              <Icon className="h-3.5 w-3.5" aria-hidden="true" />
              {label}
            </button>
          ))}
          {loading ? (
            <span className="ml-auto flex items-center gap-1.5 text-[11.5px] text-muted">
              <Loader2 className="h-3.5 w-3.5 animate-spin" aria-hidden="true" />
              Loading
            </span>
          ) : null}
        </div>

        <div className="min-h-0 flex-1 overflow-y-auto px-4 py-3">
          {error ? (
            <div
              role="alert"
              className="mb-3 flex items-start gap-2 rounded-md border border-err/35 bg-err/10 px-2.5 py-2 text-[12px] leading-5 text-ink"
            >
              <AlertCircle className="mt-0.5 h-3.5 w-3.5 shrink-0 text-err" aria-hidden="true" />
              <span className="whitespace-pre-wrap">{error}</span>
            </div>
          ) : null}
          {notice ? (
            <div
              role="status"
              className="mb-3 flex items-start gap-2 rounded-md border border-ok/35 bg-ok/10 px-2.5 py-2 text-[12px] leading-5 text-ink"
            >
              <Check className="mt-0.5 h-3.5 w-3.5 shrink-0 text-ok" aria-hidden="true" />
              <span>{notice}</span>
            </div>
          ) : null}

          {tab === 'goal' ? (
            <div
              role="tabpanel"
              id="fnscope-goal-panel-goal"
              aria-labelledby="fnscope-goal-tab-goal"
              className="space-y-4"
            >
              <section className="rounded-lg border border-line bg-bg p-3">
                <h3 className="text-[13px] font-medium text-ink">Import a goal</h3>
                <p className="mt-0.5 text-[11.5px] leading-4 text-muted">
                  Paste JSON <span className="font-mono">{'{title, intent, constraints}'}</span> or
                  plain text: the first line is the title and the rest is the intent. Importing
                  activates the goal.
                </p>
                <textarea
                  aria-label="Goal text"
                  rows={4}
                  value={goalText}
                  onChange={(event) => setGoalText(event.target.value)}
                  placeholder={'Book rooms for guests\nLet guests reserve a room, see availability and avoid double bookings.'}
                  className={`${TEXTAREA} mt-2`}
                />
                <div className="mt-2 flex flex-wrap items-center gap-2">
                  <Button
                    variant="primary"
                    disabled={busy || loading}
                    onClick={() => void importGoal()}
                  >
                    <Plus className="h-3.5 w-3.5" aria-hidden="true" />
                    Import goal
                  </Button>
                  {busy ? (
                    <span className="text-[11.5px] text-muted">Working…</span>
                  ) : null}
                </div>
              </section>

              {goals.length > 0 ? (
                <section className="rounded-lg border border-line bg-bg p-3">
                  <div className="mb-2 flex flex-wrap items-center gap-2">
                    <h3 className="text-[13px] font-medium text-ink">Project goals</h3>
                    <span className="text-[11.5px] text-muted">{goals.length}</span>
                  </div>
                  <div className="space-y-1.5">
                    {goals.map((goal) => {
                      const isActive = goalState.activeGoalId === goal.id;
                      const isSelected = selectedGoalId === goal.id;
                      return (
                        <div
                          key={goal.id}
                          className={`flex flex-wrap items-center justify-between gap-2 rounded-md border px-2.5 py-2 ${
                            isSelected
                              ? 'border-accent/45 bg-accent/10'
                              : 'border-line bg-surface'
                          }`}
                        >
                          <button
                            type="button"
                            onClick={() => {
                              setSelectedGoalId(goal.id);
                              if (scope) {
                                void fetchGoalDetail(scope, goal.id)
                                  .then(setDetail)
                                  .catch((caught) => setError(errorMessage(caught)));
                              }
                            }}
                            className="min-w-0 flex-1 text-left focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50"
                          >
                            <span className="block truncate text-[12.5px] font-medium text-ink">
                              {goal.title}
                            </span>
                            <span className="block truncate text-[11.5px] text-muted">
                              revision {goal.revision} · {goal.intent}
                            </span>
                          </button>
                          <div className="flex shrink-0 items-center gap-1.5">
                            {isActive ? <Badge tone="accent">active</Badge> : null}
                            {!isActive ? (
                              <Button
                                size="sm"
                                disabled={busy}
                                onClick={() => void activateGoal(goal.id)}
                              >
                                Activate
                              </Button>
                            ) : null}
                            <IconButton
                              label={`Delete goal ${goal.title}`}
                              size="sm"
                              disabled={busy}
                              onClick={() => void removeGoal(goal.id)}
                            >
                              <Trash2 className="h-3.5 w-3.5" aria-hidden="true" />
                            </IconButton>
                          </div>
                        </div>
                      );
                    })}
                  </div>
                </section>
              ) : null}

              {activeGoal ? (
                <section className="rounded-lg border border-line bg-bg p-3">
                  <div className="mb-2 flex flex-wrap items-center gap-2">
                    <h3 className="text-[13px] font-medium text-ink">Active goal</h3>
                    <Badge tone="accent">revision {activeGoal.revision}</Badge>
                    <span className="font-mono text-[10.5px] text-faint">{activeGoal.id}</span>
                  </div>
                  <p className="whitespace-pre-wrap text-[12.5px] leading-5 text-muted">
                    {activeGoal.intent}
                  </p>
                  {activeGoal.constraints.length ? (
                    <ul className="mt-2 list-disc space-y-0.5 pl-4 text-[12px] leading-4 text-muted">
                      {activeGoal.constraints.map((constraint) => (
                        <li key={constraint}>{constraint}</li>
                      ))}
                    </ul>
                  ) : null}

                  <div className="mt-3 space-y-2 border-t border-line/70 pt-3">
                    <div>
                      <label htmlFor="fnscope-goal-edit-title" className={LABEL}>
                        Edit title
                      </label>
                      <input
                        id="fnscope-goal-edit-title"
                        type="text"
                        value={editTitle}
                        onChange={(event) => setEditTitle(event.target.value)}
                        className={INPUT}
                      />
                    </div>
                    <div>
                      <label htmlFor="fnscope-goal-edit-intent" className={LABEL}>
                        Edit intent
                      </label>
                      <textarea
                        id="fnscope-goal-edit-intent"
                        rows={3}
                        value={editIntent}
                        onChange={(event) => setEditIntent(event.target.value)}
                        className={TEXTAREA}
                      />
                    </div>
                    <div>
                      <label htmlFor="fnscope-goal-edit-constraints" className={LABEL}>
                        Constraints (one per line)
                      </label>
                      <textarea
                        id="fnscope-goal-edit-constraints"
                        rows={2}
                        value={editConstraints}
                        onChange={(event) => setEditConstraints(event.target.value)}
                        className={TEXTAREA}
                      />
                    </div>
                    <Button
                      variant="primary"
                      disabled={busy || loading}
                      onClick={() => void saveGoalEdit()}
                    >
                      Save new revision
                    </Button>
                  </div>
                </section>
              ) : !loading ? (
                <p className="rounded-md border border-dashed border-line-strong px-3 py-3 text-[12px] leading-5 text-muted">
                  No goal yet. Import one above, then ask the assistant to plan from it in the
                  active concept.
                </p>
              ) : null}

              {detail && detail.revisions.length ? (
                <section className="rounded-lg border border-line bg-bg p-3">
                  <h3 className="mb-2 text-[13px] font-medium text-ink">Goal history</h3>
                  <div className="space-y-1.5">
                    {detail.revisions.map((revision) => (
                      <div
                        key={revision.id}
                        className="rounded-md border border-line bg-surface px-2.5 py-2"
                      >
                        <div className="flex flex-wrap items-center gap-1.5">
                          <Badge tone="neutral">r{revision.revision}</Badge>
                          <Badge
                            tone={
                              revision.status === 'approved'
                                ? 'ok'
                                : revision.status === 'proposed'
                                  ? 'warn'
                                  : 'err'
                            }
                          >
                            {revision.status}
                          </Badge>
                          <Badge tone="neutral">by {revision.author}</Badge>
                          <span className="truncate text-[12.5px] font-medium text-ink">
                            {revision.title}
                          </span>
                        </div>
                        <p className="mt-1 whitespace-pre-wrap text-[11.5px] leading-4 text-muted">
                          {revision.intent}
                        </p>
                        {revision.note ? (
                          <p className="mt-0.5 text-[11px] text-faint">Note: {revision.note}</p>
                        ) : null}
                        {revision.status === 'proposed' ? (
                          <div className="mt-2 flex flex-wrap gap-1.5">
                            <Button
                              size="sm"
                              variant="primary"
                              disabled={busy}
                              onClick={() => void approveRevision(revision.revision)}
                            >
                              <Check className="h-3.5 w-3.5" aria-hidden="true" />
                              Approve
                            </Button>
                            <Button
                              size="sm"
                              variant="danger"
                              disabled={busy}
                              onClick={() => void rejectRevision(revision.revision)}
                            >
                              Reject
                            </Button>
                          </div>
                        ) : null}
                      </div>
                    ))}
                  </div>
                </section>
              ) : null}
            </div>
          ) : null}

          {tab === 'concept' ? (
            <div
              role="tabpanel"
              id="fnscope-goal-panel-concept"
              aria-labelledby="fnscope-goal-tab-concept"
              className="space-y-4"
            >
              <div className="flex flex-wrap items-center gap-2">
                <h3 className="text-[13px] font-medium text-ink">Planning concepts</h3>
                <span className="text-[11.5px] text-muted">
                  The active concept's instructions are injected into every assistant turn.
                </span>
              </div>
              <div className="space-y-2">
                {concepts.map((concept) => {
                  const isActive = concept.id === conceptId;
                  return (
                    <section
                      key={concept.id}
                      className={`rounded-lg border p-3 ${
                        isActive ? 'border-accent/45 bg-accent/10' : 'border-line bg-bg'
                      }`}
                    >
                      <div className="flex flex-wrap items-start justify-between gap-2">
                        <div className="min-w-0">
                          <div className="flex flex-wrap items-center gap-1.5">
                            <span className="text-[13px] font-medium text-ink">{concept.name}</span>
                            <Badge tone={concept.builtin ? 'info' : 'accent'}>
                              {concept.builtin ? 'built-in' : 'custom'}
                            </Badge>
                            {isActive ? <Badge tone="ok">active</Badge> : null}
                          </div>
                          {concept.description ? (
                            <p className="mt-1 text-[12px] leading-4 text-muted">
                              {concept.description}
                            </p>
                          ) : null}
                        </div>
                        <div className="flex shrink-0 items-center gap-1.5">
                          {!isActive ? (
                            <Button
                              size="sm"
                              variant="primary"
                              disabled={busy}
                              onClick={() => void chooseConcept(concept.id)}
                            >
                              Use concept
                            </Button>
                          ) : null}
                          {!concept.builtin ? (
                            <IconButton
                              label={`Delete concept ${concept.name}`}
                              size="sm"
                              disabled={busy}
                              onClick={() => void removeConcept(concept.id)}
                            >
                              <Trash2 className="h-3.5 w-3.5" aria-hidden="true" />
                            </IconButton>
                          ) : null}
                        </div>
                      </div>
                      <pre className="mt-2 max-h-44 overflow-auto whitespace-pre-wrap rounded-md border border-line bg-surface p-2 font-mono text-[11px] leading-4 text-muted">
                        {concept.instructions}
                      </pre>
                    </section>
                  );
                })}
              </div>

              <section className="rounded-lg border border-line bg-bg p-3">
                <h3 className="text-[13px] font-medium text-ink">Import your own concept</h3>
                <p className="mt-0.5 text-[11.5px] leading-4 text-muted">
                  Detach the shipped concept and swap in your own planning method. It becomes the
                  active concept for this project.
                </p>
                <div className="mt-2 space-y-2">
                  <div>
                    <label htmlFor="fnscope-concept-name" className={LABEL}>
                      Name
                    </label>
                    <input
                      id="fnscope-concept-name"
                      type="text"
                      value={conceptNameInput}
                      onChange={(event) => setConceptNameInput(event.target.value)}
                      placeholder="Domain-first planning"
                      className={INPUT}
                    />
                  </div>
                  <div>
                    <label htmlFor="fnscope-concept-description" className={LABEL}>
                      Description (optional)
                    </label>
                    <input
                      id="fnscope-concept-description"
                      type="text"
                      value={conceptDescription}
                      onChange={(event) => setConceptDescription(event.target.value)}
                      className={INPUT}
                    />
                  </div>
                  <div>
                    <label htmlFor="fnscope-concept-instructions" className={LABEL}>
                      Instructions
                    </label>
                    <textarea
                      id="fnscope-concept-instructions"
                      rows={4}
                      value={conceptInstructions}
                      onChange={(event) => setConceptInstructions(event.target.value)}
                      placeholder="How the assistant should plan from the goal, step by step..."
                      className={TEXTAREA}
                    />
                  </div>
                  <Button
                    variant="primary"
                    disabled={busy || loading}
                    onClick={() => void importConcept()}
                  >
                    <Plus className="h-3.5 w-3.5" aria-hidden="true" />
                    Import concept
                  </Button>
                </div>
              </section>
            </div>
          ) : null}

          {tab === 'plan' ? (
            <div
              role="tabpanel"
              id="fnscope-goal-panel-plan"
              aria-labelledby="fnscope-goal-tab-plan"
              className="space-y-3"
            >
              <div className="flex flex-wrap items-center justify-between gap-2">
                <div>
                  <h3 className="text-[13px] font-medium text-ink">
                    Plans for {activeGoal ? activeGoal.title : 'this project'}
                  </h3>
                  <p className="mt-0.5 text-[11.5px] leading-4 text-muted">
                    Active concept: {activeConcept ? activeConcept.name : conceptId}. Each plan is
                    an ordered list of patches referencing real schemas and drafts.
                  </p>
                </div>
                {onAskAssistant ? (
                  <Button
                    variant="primary"
                    size="sm"
                    disabled={busy || !activeGoal}
                    onClick={askAssistant}
                    title="Open the assistant to plan from the active goal and concept"
                  >
                    <Sparkles className="h-3.5 w-3.5" aria-hidden="true" />
                    Ask assistant to plan
                  </Button>
                ) : null}
              </div>

              {shownPlans.length === 0 ? (
                <div className="rounded-md border border-dashed border-line-strong px-3 py-4 text-[12px] leading-5 text-muted">
                  No plan saved yet. Open the assistant and ask it to plan from the goal following
                  the active concept, one patch at a time. It reads the goal and concept from this
                  workspace automatically and saves the plan with <span className="font-mono">plan.upsert</span>.
                </div>
              ) : (
                shownPlans.map((plan) => {
                  const progress = planProgress(plan);
                  return (
                    <section key={plan.id} className="rounded-lg border border-line bg-bg p-3">
                      <div className="flex flex-wrap items-start justify-between gap-2">
                        <div className="min-w-0">
                          <div className="flex flex-wrap items-center gap-1.5">
                            <span className="text-[13px] font-medium text-ink">{plan.title}</span>
                            <Badge tone="neutral">
                              {progress.done}/{progress.total} patches done
                            </Badge>
                            <Badge tone="info">
                              concept {conceptName(concepts, plan.conceptId)}
                            </Badge>
                            <Badge tone="neutral">goal r{plan.goalRevision}</Badge>
                          </div>
                          {plan.summary ? (
                            <p className="mt-1 text-[12px] leading-4 text-muted">{plan.summary}</p>
                          ) : null}
                        </div>
                        <span className="font-mono text-[10.5px] text-faint">{plan.id}</span>
                      </div>
                      <ol className="mt-2 space-y-2">
                        {plan.patches.map((patch, index) => (
                          <li
                            key={patch.id || `${plan.id}-${index}`}
                            className="rounded-md border border-line bg-surface px-2.5 py-2"
                          >
                            <div className="flex flex-wrap items-center gap-1.5">
                              <span className="font-mono text-[11px] text-faint">
                                {index + 1}.
                              </span>
                              <Badge tone={patchTone(patch.status)}>
                                {patchStatusLabel(patch.status)}
                              </Badge>
                              <span className="text-[12.5px] font-medium text-ink">
                                {patch.title}
                              </span>
                            </div>
                            {patch.summary ? (
                              <p className="mt-1 whitespace-pre-wrap text-[12px] leading-4 text-muted">
                                {patch.summary}
                              </p>
                            ) : null}
                            {patch.dependsOn.length ? (
                              <p className="mt-1 font-mono text-[10.5px] text-faint">
                                depends on {patch.dependsOn.join(', ')}
                              </p>
                            ) : null}
                            {patch.schemaIds.length || patch.draftIds.length ? (
                              <div className="mt-1.5 flex flex-wrap items-center gap-1.5">
                                {patch.schemaIds.map((schemaId) => (
                                  <button
                                    key={schemaId}
                                    type="button"
                                    onClick={() => openSchema(schemaId)}
                                    title={`Open schema ${schemaId}`}
                                    className="inline-flex items-center gap-1 rounded border border-info/30 bg-info/10 px-1.5 py-0.5 font-mono text-[10.5px] text-info hover:bg-info/20 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50"
                                  >
                                    schema {schemaId}
                                  </button>
                                ))}
                                {patch.draftIds.map((draftId) => (
                                  <button
                                    key={draftId}
                                    type="button"
                                    onClick={() => openDraft(draftId)}
                                    title={`Open draft ${draftId}`}
                                    className="inline-flex items-center gap-1 rounded border border-accent/30 bg-accent/10 px-1.5 py-0.5 font-mono text-[10.5px] text-accent hover:bg-accent/20 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50"
                                  >
                                    draft {draftId}
                                  </button>
                                ))}
                              </div>
                            ) : null}
                          </li>
                        ))}
                      </ol>
                    </section>
                  );
                })
              )}
            </div>
          ) : null}
        </div>
      </section>
    </div>
  );
}

import React, { useCallback, useEffect, useRef, useState } from 'react';
import ReactMarkdown from 'react-markdown';
import remarkGfm from 'remark-gfm';
import {
  AlertCircle,
  BookOpen,
  Check,
  Folder,
  Layers,
  Loader2,
  Pencil,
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
import MarkdownEditor from './MarkdownEditor';
import {
  approveGoalRevision,
  createSkill,
  createGoal,
  deleteSkill,
  deleteGoal,
  fetchSkills,
  fetchGoalDetail,
  fetchGoals,
  fetchPlans,
  rejectGoalRevision,
  updateGoal,
  updateGoalState,
} from '../api';
import {
  skillName,
  normalizeGoalState,
  parseGoalText,
  patchStatusLabel,
  goalMarkdownBody,
  planProgress,
  type SkillRecord,
  type GoalDetailResult,
  type GoalRecord,
  type GoalState,
  type PlanRecord,
} from '../lib/goals';
import type { ScopeDescriptor } from '../lib/types';
import { useFocusTrap } from '../state/useFocusTrap';

interface GoalDialogProps {
  open: boolean;
  /** The active project; goals, skills and plans are always scoped to it. */
  scope: ScopeDescriptor | null;
  onClose: () => void;
  onOpenSchema: (schemaId: string) => void;
  onOpenDraft: (draftId: string) => void;
  onAskAssistant?: () => void;
}

type Tab = 'goal' | 'skill' | 'plan';
type GoalFormMode = 'view' | 'edit' | 'create';

const EMPTY_STATE: GoalState = { activeGoalId: null, activeSkillId: 'builtin-default' };

function errorMessage(error: unknown): string {
  return error instanceof Error ? error.message : String(error);
}

function patchTone(status: string): 'ok' | 'warn' | 'neutral' {
  if (status === 'done') return 'ok';
  if (status === 'in_progress') return 'warn';
  return 'neutral';
}

function parseConstraints(text: string): string[] {
  return text
    .split(/\r?\n/)
    .map((line) => line.trim())
    .filter(Boolean);
}

/**
 * Goal workspace for one project: write and review the user-owned goal in
 * Markdown, swap the planning skill and read plans patch by patch.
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
  const [goalState, setGoalState] = useState<GoalState>(EMPTY_STATE);
  const [skills, setSkills] = useState<SkillRecord[]>([]);
  const [activeSkillId, setActiveSkillId] = useState('builtin-default');
  const [plans, setPlans] = useState<PlanRecord[]>([]);
  const [selectedGoalId, setSelectedGoalId] = useState<string | null>(null);
  const [detail, setDetail] = useState<GoalDetailResult | null>(null);
  const [formMode, setFormMode] = useState<GoalFormMode>('view');
  const [editTitle, setEditTitle] = useState('');
  const [editIntent, setEditIntent] = useState('');
  const [editConstraints, setEditConstraints] = useState('');
  const [importText, setImportText] = useState('');
  const [skillNameInput, setSkillNameInput] = useState('');
  const [skillDescription, setSkillDescription] = useState('');
  const [skillInstructions, setSkillInstructions] = useState('');

  const openDialog = open && Boolean(scope) && !scope?.compatibility;

  const requestClose = useCallback(() => {
    if (!busy) onClose();
  }, [busy, onClose]);

  useFocusTrap(dialogRef, openDialog, requestClose, { initialFocus: true, restoreFocus: true });

  const load = useCallback(
    async (preferGoalId?: string | null) => {
      if (!scope || scope.compatibility) return;
      setLoading(true);
      setError(null);
      try {
        const [goalResult, skillResult, planResult] = await Promise.all([
          fetchGoals(scope),
          fetchSkills(scope),
          fetchPlans(scope),
        ]);
        const loadedState = normalizeGoalState(goalResult.state);
        setGoals(goalResult.goals);
        setGoalState(loadedState);
        setSkills(skillResult.skills);
        setActiveSkillId(skillResult.activeSkillId);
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
    if (!openDialog || !scope) return;
    setTab('goal');
    setFormMode('view');
    setError(null);
    setNotice(null);
    void load();
    // The scope id is the project boundary; reload when it changes.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [openDialog, scope?.id]);

  const activeGoal = detail?.goal ?? null;
  const projectLabel = scope ? scope.label || scope.id : '';

  useEffect(() => {
    if (!activeGoal || formMode === 'create') return;
    setEditTitle(activeGoal.title);
    setEditIntent(activeGoal.intent);
    setEditConstraints(activeGoal.constraints.join('\n'));
  }, [activeGoal?.id, activeGoal?.revision, formMode]);

  if (!openDialog || !scope) return null;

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

  function selectGoal(goalId: string) {
    if (!scope || scope.compatibility) return;
    setSelectedGoalId(goalId);
    setFormMode('view');
    setError(null);
    setNotice(null);
    void fetchGoalDetail(scope, goalId)
      .then((loaded) => setDetail(loaded))
      .catch((caught) => setError(errorMessage(caught)));
  }

  function startCreateGoal() {
    setFormMode('create');
    setEditTitle('');
    setEditIntent('');
    setEditConstraints('');
    setError(null);
    setNotice(null);
  }

  function startEditGoal() {
    if (!activeGoal) return;
    setEditTitle(activeGoal.title);
    setEditIntent(activeGoal.intent);
    setEditConstraints(activeGoal.constraints.join('\n'));
    setFormMode('edit');
    setError(null);
    setNotice(null);
  }

  async function saveGoal() {
    if (!editTitle.trim() || !editIntent.trim()) {
      setError('Give the goal a title and write what it should achieve.');
      return;
    }
    const payload = {
      title: editTitle.trim(),
      intent: editIntent.trim(),
      constraints: parseConstraints(editConstraints),
    };
    if (formMode === 'create') {
      await perform(async (valid) => {
        const created = await createGoal(valid, payload);
        setFormMode('view');
        await load(created.id);
      }, 'Goal added and activated for this project.');
    } else if (selectedGoalId) {
      await perform(async (valid) => {
        await updateGoal(valid, selectedGoalId, {
          ...payload,
          note: 'edited by user',
        });
        setFormMode('view');
        await load(selectedGoalId);
      }, 'Saved a new approved goal revision.');
    }
  }

  async function importGoal() {
    if (!importText.trim()) {
      setError('Paste a goal as JSON or plain text (first line title, rest intent).');
      return;
    }
    const fields = parseGoalText(importText);
    if (!fields.title || !fields.intent) {
      setError('The goal needs a title and an intent.');
      return;
    }
    await perform(async (valid) => {
      const created = await createGoal(valid, fields);
      setImportText('');
      setFormMode('view');
      await load(created.id);
    }, 'Goal imported and activated for this project.');
  }

  async function activateGoal(goalId: string) {
    await perform(async (valid) => {
      const state = await updateGoalState(valid, { activeGoalId: goalId });
      setGoalState(state);
      setFormMode('view');
      await load(goalId);
    }, 'Active goal changed.');
  }

  async function removeGoal(goalId: string) {
    await perform(async (valid) => {
      await deleteGoal(valid, goalId);
      setFormMode('view');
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

  async function chooseSkill(skillId: string) {
    await perform(async (valid) => {
      const state = await updateGoalState(valid, { activeSkillId: skillId });
      setGoalState(state);
      setActiveSkillId(state.activeSkillId);
      await load(selectedGoalId);
    }, 'Active skill changed.');
  }

  async function importSkill() {
    if (!skillNameInput.trim() || !skillInstructions.trim()) {
      setError('Skill name and instructions are required.');
      return;
    }
    await perform(async (valid) => {
      const skill = await createSkill(valid, {
        name: skillNameInput.trim(),
        description: skillDescription.trim(),
        instructions: skillInstructions.trim(),
      });
      const state = await updateGoalState(valid, { activeSkillId: skill.id });
      setActiveSkillId(state.activeSkillId);
      setSkillNameInput('');
      setSkillDescription('');
      setSkillInstructions('');
      await load(selectedGoalId);
    }, 'Custom skill imported and selected.');
  }

  async function removeSkill(skillId: string) {
    await perform(async (valid) => {
      await deleteSkill(valid, skillId);
      await load(selectedGoalId);
    }, 'Custom skill deleted.');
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

  const activeSkillIdNow = activeSkillId || goalState.activeSkillId;
  const activeSkill = skills.find((skill) => skill.id === activeSkillIdNow) ?? null;
  const activeGoalBody = activeGoal
    ? goalMarkdownBody(activeGoal.intent, activeGoal.title)
    : '';
  const shownPlans = selectedGoalId
    ? plans.filter((plan) => plan.goalId === selectedGoalId)
    : plans;
  const planList = shownPlans.length ? shownPlans : plans;
  const isActiveGoal = Boolean(activeGoal && goalState.activeGoalId === activeGoal.id);
  // The current approved goal is rendered once in the viewer above; history lists only
  // previous revisions and pending proposals so the same content is never repeated.
  const historyRevisions = detail
    ? detail.revisions.filter(
        (revision) =>
          !(revision.status === 'approved' && activeGoal?.revision === revision.revision)
      )
    : [];

  return (
    <div className="fixed inset-0 z-[75] grid place-items-center p-4 sm:p-7">
      <button
        type="button"
        className="absolute inset-0 bg-black/50 backdrop-blur-[1px]"
        aria-label="Close goal workspace"
        onClick={requestClose}
      />
      <section
        id="fnscope-goal-dialog"
        ref={dialogRef}
        role="dialog"
        aria-modal="true"
        aria-labelledby="fnscope-goal-title"
        className="relative flex h-[min(88dvh,920px)] w-full max-w-[1040px] flex-col overflow-hidden rounded-xl border border-line-strong bg-surface shadow-2xl"
      >
        <header className="flex shrink-0 items-start justify-between gap-4 border-b border-line bg-bg px-6 py-4">
          <div className="flex min-w-0 items-start gap-3">
            <span className="mt-0.5 grid h-9 w-9 shrink-0 place-items-center rounded-lg border border-accent/30 bg-accent/10 text-accent">
              <Target className="h-5 w-5" aria-hidden="true" />
            </span>
            <div className="min-w-0">
              <div className="flex flex-wrap items-center gap-2">
                <h2 id="fnscope-goal-title" className="text-[17px] font-semibold text-ink">
                  Goal workspace
                </h2>
                <span className="inline-flex items-center gap-1.5 rounded-full border border-accent/30 bg-accent/10 px-2.5 py-1 text-[12px] font-medium text-accent">
                  <Folder className="h-3.5 w-3.5" aria-hidden="true" />
                  {projectLabel}
                </span>
              </div>
              <p className="mt-1 max-w-[720px] text-[12.5px] leading-5 text-muted">
                This goal workspace lives inside{' '}
                <span className="font-medium text-ink">{projectLabel}</span>. Each project keeps its
                own goal, skills and plans; the assistant and operator stay global.
              </p>
            </div>
          </div>
          <IconButton label="Close goal workspace" size="sm" onClick={requestClose} disabled={busy}>
            <X className="h-4 w-4" aria-hidden="true" />
          </IconButton>
        </header>

        <div
          role="tablist"
          aria-label="Goal workspace sections"
          className="flex shrink-0 flex-wrap items-center gap-2 border-b border-line px-6 py-3"
        >
          {(
            [
              ['goal', 'Goal', Target],
              ['skill', 'Skills', BookOpen],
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
              className={`inline-flex items-center gap-2 rounded-lg border px-3.5 py-2 text-[13px] font-medium transition-colors focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50 ${
                tab === id
                  ? 'border-accent/40 bg-accent/10 text-accent'
                  : 'border-transparent text-muted hover:border-line hover:bg-raised hover:text-ink'
              }`}
            >
              <Icon className="h-4 w-4" aria-hidden="true" />
              {label}
            </button>
          ))}
          {loading ? (
            <span className="ml-auto flex items-center gap-1.5 text-[12px] text-muted">
              <Loader2 className="h-3.5 w-3.5 animate-spin" aria-hidden="true" />
              Loading this project
            </span>
          ) : null}
        </div>

        <div className="min-h-0 flex-1 overflow-y-auto px-6 py-5">
          {error ? (
            <div
              role="alert"
              className="mb-4 flex items-start gap-2.5 rounded-lg border border-err/35 bg-err/10 px-3.5 py-2.5 text-[13px] leading-5 text-ink"
            >
              <AlertCircle className="mt-0.5 h-4 w-4 shrink-0 text-err" aria-hidden="true" />
              <span className="whitespace-pre-wrap">{error}</span>
            </div>
          ) : null}
          {notice ? (
            <div
              role="status"
              className="mb-4 flex items-start gap-2.5 rounded-lg border border-ok/35 bg-ok/10 px-3.5 py-2.5 text-[13px] leading-5 text-ink"
            >
              <Check className="mt-0.5 h-4 w-4 shrink-0 text-ok" aria-hidden="true" />
              <span>{notice}</span>
            </div>
          ) : null}

          {tab === 'goal' ? (
            <div
              role="tabpanel"
              id="fnscope-goal-panel-goal"
              aria-labelledby="fnscope-goal-tab-goal"
              className="space-y-5"
            >
              {formMode !== 'view' ? (
                <section className="rounded-xl border border-line bg-bg p-5">
                  <div className="flex flex-wrap items-start justify-between gap-2">
                    <div>
                      <h3 className="text-[15px] font-semibold text-ink">
                        {formMode === 'create'
                          ? 'Write a goal for this project'
                          : 'Edit this project goal'}
                      </h3>
                      <p className="mt-1 text-[12.5px] leading-5 text-muted">
                        Write freely in Markdown. Switch to Preview to read it the way the assistant
                        will. Saving an edit records a new approved revision.
                      </p>
                    </div>
                  </div>
                  <div className="mt-4 space-y-4">
                    <div>
                      <label htmlFor="fnscope-goal-edit-title" className={LABEL}>
                        Title
                      </label>
                      <input
                        id="fnscope-goal-edit-title"
                        type="text"
                        value={editTitle}
                        onChange={(event) => setEditTitle(event.target.value)}
                        placeholder="Book rooms for guests"
                        className={`${INPUT} h-11 text-[14px] font-medium`}
                      />
                    </div>
                    <MarkdownEditor
                      label="Goal (Markdown)"
                      value={editIntent}
                      onChange={setEditIntent}
                      placeholder={'# Book rooms for guests\n\nLet guests reserve a room, see availability and avoid double bookings.\n\n- Guests can cancel a reservation\n- Staff can mark a room ready'}
                      minHeightClass="min-h-[280px]"
                    />
                    <div>
                      <label htmlFor="fnscope-goal-edit-constraints" className={LABEL}>
                        Constraints and non-goals (one per line, optional)
                      </label>
                      <textarea
                        id="fnscope-goal-edit-constraints"
                        rows={3}
                        value={editConstraints}
                        onChange={(event) => setEditConstraints(event.target.value)}
                        placeholder={'No overbooking\nKeep the first release local-only'}
                        className={`${TEXTAREA} font-sans text-[13px] leading-5`}
                      />
                    </div>
                    <div className="flex flex-wrap items-center gap-2 border-t border-line/70 pt-4">
                      <Button
                        variant="primary"
                        size="md"
                        disabled={busy || loading}
                        onClick={() => void saveGoal()}
                      >
                        {formMode === 'create' ? 'Set project goal' : 'Save new revision'}
                      </Button>
                      <Button
                        size="md"
                        disabled={busy}
                        onClick={() => setFormMode('view')}
                      >
                        Cancel
                      </Button>
                      {busy ? (
                        <span className="flex items-center gap-1.5 text-[12px] text-muted">
                          <Loader2 className="h-3.5 w-3.5 animate-spin" aria-hidden="true" />
                          Saving
                        </span>
                      ) : null}
                    </div>
                  </div>
                </section>
              ) : activeGoal ? (
                <section className="overflow-hidden rounded-xl border border-line bg-bg">
                  <div className="flex flex-wrap items-start justify-between gap-3 border-b border-line bg-surface px-5 py-4">
                    <div className="min-w-0">
                      <div className="flex flex-wrap items-center gap-1.5">
                        <h3 className="text-[16px] font-semibold text-ink">{activeGoal.title}</h3>
                        <Badge tone="accent">revision {activeGoal.revision}</Badge>
                        {isActiveGoal ? (
                          <Badge tone="ok">active</Badge>
                        ) : (
                          <Badge tone="neutral">not active</Badge>
                        )}
                      </div>
                      <p className="mt-1 font-mono text-[10.5px] text-faint">
                        {activeGoal.id} · {projectLabel}
                      </p>
                    </div>
                    <div className="flex shrink-0 flex-wrap items-center gap-1.5">
                      {!isActiveGoal ? (
                        <Button
                          size="sm"
                          variant="primary"
                          disabled={busy}
                          onClick={() => void activateGoal(activeGoal.id)}
                        >
                          Make active
                        </Button>
                      ) : null}
                      <Button
                        size="sm"
                        variant="secondary"
                        disabled={busy || loading}
                        onClick={startCreateGoal}
                        title="Add another goal to this project"
                      >
                        <Plus className="h-3.5 w-3.5" aria-hidden="true" />
                        New goal
                      </Button>
                      <Button
                        size="sm"
                        disabled={busy}
                        onClick={startEditGoal}
                      >
                        <Pencil className="h-3.5 w-3.5" aria-hidden="true" />
                        Edit
                      </Button>
                      <IconButton
                        label={`Delete goal ${activeGoal.title}`}
                        size="sm"
                        disabled={busy}
                        onClick={() => void removeGoal(activeGoal.id)}
                      >
                        <Trash2 className="h-3.5 w-3.5" aria-hidden="true" />
                      </IconButton>
                    </div>
                  </div>
                  <div className="px-5 py-4">
                    <div className="assistant-markdown text-[14px]">
                      {activeGoalBody ? (
                        <ReactMarkdown remarkPlugins={[remarkGfm]}>
                          {activeGoalBody}
                        </ReactMarkdown>
                      ) : (
                        <p className="text-[13px] leading-5 text-muted">
                          No further detail beyond the title yet. Use Edit to expand this goal.
                        </p>
                      )}
                    </div>
                    {activeGoal.constraints.length ? (
                      <div className="mt-4 border-t border-line/70 pt-3">
                        <span className={LABEL}>Constraints and non-goals</span>
                        <ul className="mt-1 grid gap-1.5 sm:grid-cols-2">
                          {activeGoal.constraints.map((constraint) => (
                            <li
                              key={constraint}
                              className="flex items-start gap-2 rounded-md border border-line bg-surface px-2.5 py-1.5 text-[12.5px] leading-5 text-muted"
                            >
                              <Check className="mt-0.5 h-3.5 w-3.5 shrink-0 text-ok" aria-hidden="true" />
                              <span>{constraint}</span>
                            </li>
                          ))}
                        </ul>
                      </div>
                    ) : null}
                  </div>
                </section>
              ) : !loading ? (
                <section className="rounded-xl border border-dashed border-line-strong bg-bg px-6 py-8 text-center">
                  <span className="mx-auto grid h-11 w-11 place-items-center rounded-full border border-accent/25 bg-accent/10 text-accent">
                    <Target className="h-5 w-5" aria-hidden="true" />
                  </span>
                  <h3 className="mt-3 text-[15px] font-semibold text-ink">
                    No goal yet for {projectLabel}
                  </h3>
                  <p className="mx-auto mt-1.5 max-w-[520px] text-[13px] leading-5 text-muted">
                    Describe what this project should achieve in Markdown. Every project, including
                    projects you already scanned, can have its own persistent goal. The assistant
                    plans from it and may only propose edits for you to approve.
                  </p>
                  <div className="mt-4 flex flex-wrap justify-center gap-2">
                    <Button
                      variant="primary"
                      size="md"
                      disabled={busy || loading}
                      onClick={startCreateGoal}
                    >
                      <Plus className="h-4 w-4" aria-hidden="true" />
                      Write a project goal
                    </Button>
                  </div>
                </section>
              ) : null}

              {goals.length > 1 && formMode === 'view' ? (
                <section className="rounded-xl border border-line bg-bg p-5">
                  <div className="mb-3">
                    <h3 className="text-[14px] font-semibold text-ink">Project goals</h3>
                    <p className="mt-0.5 text-[12px] text-muted">
                      {goals.length} goals are stored for this project. Select another goal to view
                      it or make it active; the active goal guides planning.
                    </p>
                  </div>
                  <div className="space-y-2">
                    {goals.map((goal) => {
                      const active = goalState.activeGoalId === goal.id;
                      const selected = selectedGoalId === goal.id;
                      return (
                        <div
                          key={goal.id}
                          className={`flex flex-wrap items-center justify-between gap-3 rounded-lg border px-3.5 py-2.5 ${
                            selected
                              ? 'border-accent/45 bg-accent/10'
                              : 'border-line bg-surface'
                          }`}
                        >
                          <button
                            type="button"
                            onClick={() => selectGoal(goal.id)}
                            className="min-w-0 flex-1 text-left focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50"
                          >
                            <span className="block truncate text-[13px] font-medium text-ink">
                              {goal.title}
                            </span>
                            <span className="mt-0.5 block text-[11.5px] text-muted">
                              revision {goal.revision}
                              {selected ? ' · selected' : ''}
                            </span>
                          </button>
                          <div className="flex shrink-0 items-center gap-2">
                            {active ? (
                              <Badge tone="ok">active</Badge>
                            ) : (
                              <Button
                                size="sm"
                                disabled={busy}
                                onClick={() => void activateGoal(goal.id)}
                              >
                                Make active
                              </Button>
                            )}
                          </div>
                        </div>
                      );
                    })}
                  </div>
                </section>
              ) : null}

              {historyRevisions.length > 0 ? (
                <section className="rounded-xl border border-line bg-bg p-5">
                  <div className="mb-3">
                    <h3 className="text-[14px] font-semibold text-ink">Goal history</h3>
                    <p className="mt-0.5 text-[12px] text-muted">
                      Previous revisions and pending proposals. The current approved goal is shown
                      above. Agent proposals wait here until you approve or reject them.
                    </p>
                  </div>
                  <div className="space-y-2.5">
                    {historyRevisions.map((revision) => {
                      const revisionBody = goalMarkdownBody(revision.intent, revision.title);
                      return (
                        <article
                          key={revision.id}
                          className={`rounded-lg border px-4 py-3 ${
                            revision.status === 'proposed'
                              ? 'border-warn/40 bg-warn/[0.06]'
                              : 'border-line bg-surface'
                          }`}
                        >
                          <div className="flex flex-wrap items-center gap-1.5">
                            <Badge tone="neutral">revision {revision.revision}</Badge>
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
                            <span className="ml-1 truncate text-[13px] font-medium text-ink">
                              {revision.title}
                            </span>
                          </div>
                          {revisionBody ? (
                            <div className="assistant-markdown mt-1.5 text-[13px]">
                              <ReactMarkdown remarkPlugins={[remarkGfm]}>
                                {revisionBody}
                              </ReactMarkdown>
                            </div>
                          ) : (
                            <p className="mt-1.5 text-[12px] text-muted">
                              No detail beyond the title in this revision.
                            </p>
                          )}
                          {revision.note ? (
                            <p className="mt-1.5 text-[11.5px] text-faint">
                              Note: {revision.note}
                            </p>
                          ) : null}
                          {revision.status === 'proposed' ? (
                            <div className="mt-3 flex flex-wrap gap-2 border-t border-warn/20 pt-2.5">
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
                        </article>
                      );
                    })}
                  </div>
                </section>
              ) : null}

              <details className="group rounded-xl border border-line bg-bg">
                <summary className="flex cursor-pointer list-none items-center justify-between gap-2 px-5 py-3 text-[13px] font-medium text-muted hover:text-ink focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50">
                  Paste a goal instead (JSON or plain text)
                  <span className="font-mono text-[10.5px] text-faint group-open:hidden">Open</span>
                  <span className="hidden font-mono text-[10.5px] text-faint group-open:inline">
                    Close
                  </span>
                </summary>
                <div className="border-t border-line px-5 py-4">
                  <p className="text-[12px] leading-5 text-muted">
                    Paste JSON <span className="font-mono">{'{title, intent, constraints}'}</span> or
                    plain text: the first line is the title and the rest is the intent. Importing
                    adds the goal to this project and activates it.
                  </p>
                  <textarea
                    aria-label="Goal text"
                    rows={4}
                    value={importText}
                    onChange={(event) => setImportText(event.target.value)}
                    placeholder={'Book rooms for guests\nLet guests reserve a room, see availability and avoid double bookings.'}
                    className={`${TEXTAREA} mt-2 font-sans text-[13px] leading-5`}
                  />
                  <div className="mt-3 flex flex-wrap items-center gap-2">
                    <Button
                      variant="secondary"
                      disabled={busy || loading}
                      onClick={() => void importGoal()}
                    >
                      <Plus className="h-3.5 w-3.5" aria-hidden="true" />
                      Import goal
                    </Button>
                    {busy ? (
                      <span className="flex items-center gap-1.5 text-[12px] text-muted">
                        <Loader2 className="h-3.5 w-3.5 animate-spin" aria-hidden="true" />
                        Working
                      </span>
                    ) : null}
                  </div>
                </div>
              </details>
            </div>
          ) : null}

          {tab === 'skill' ? (
            <div
              role="tabpanel"
              id="fnscope-goal-panel-skill"
              aria-labelledby="fnscope-goal-tab-skill"
              className="space-y-5"
            >
              <div>
                <h3 className="text-[15px] font-semibold text-ink">Planning skills</h3>
                <p className="mt-1 text-[12.5px] leading-5 text-muted">
                  The active skill guides how the assistant plans from {projectLabel}&apos;s goal.
                  Every skill in this project is written to{' '}
                  <span className="font-mono text-ink">.agents/skills/&lt;name&gt;/SKILL.md</span> so
                  OpenCode and other coding agents discover it automatically. Swap in your own
                  without touching code; the shipped default stays available.
                </p>
              </div>

              <div className="space-y-3">
                {skills.map((skill) => {
                  const isActive = skill.id === activeSkillIdNow;
                  return (
                    <section
                      key={skill.id}
                      className={`rounded-xl border p-5 ${
                        isActive ? 'border-accent/45 bg-accent/[0.06]' : 'border-line bg-bg'
                      }`}
                    >
                      <div className="flex flex-wrap items-start justify-between gap-3">
                        <div className="min-w-0">
                          <div className="flex flex-wrap items-center gap-1.5">
                            <span className="text-[14px] font-semibold text-ink">
                              {skill.name}
                            </span>
                            <Badge tone={skill.builtin ? 'info' : 'accent'}>
                              {skill.builtin ? 'built-in' : 'custom'}
                            </Badge>
                            {isActive ? <Badge tone="ok">active</Badge> : null}
                          </div>
                          {skill.description ? (
                            <p className="mt-1.5 text-[13px] leading-5 text-muted">
                              {skill.description}
                            </p>
                          ) : null}
                        </div>
                        <div className="flex shrink-0 items-center gap-1.5">
                          {!isActive ? (
                            <Button
                              size="sm"
                              variant="primary"
                              disabled={busy}
                              onClick={() => void chooseSkill(skill.id)}
                            >
                              Use this skill
                            </Button>
                          ) : null}
                          {!skill.builtin ? (
                            <IconButton
                              label={`Delete skill ${skill.name}`}
                              size="sm"
                              disabled={busy}
                              onClick={() => void removeSkill(skill.id)}
                            >
                              <Trash2 className="h-3.5 w-3.5" aria-hidden="true" />
                            </IconButton>
                          ) : null}
                        </div>
                      </div>
                      <div className="mt-3 max-h-56 overflow-y-auto whitespace-pre-wrap rounded-lg border border-line bg-surface px-4 py-3 text-[13px] leading-6 text-muted">
                        {skill.instructions}
                      </div>
                    </section>
                  );
                })}
              </div>

              <section className="rounded-xl border border-line bg-bg p-5">
                <h3 className="text-[14px] font-semibold text-ink">Import your own skill</h3>
                <p className="mt-1 text-[12.5px] leading-5 text-muted">
                  Detach the shipped skill and swap in your own planning method. It is saved under{' '}
                  <span className="font-mono text-ink">.agents/skills</span> in this project and
                  becomes the active skill for this project only.
                </p>
                <div className="mt-4 grid gap-3 md:grid-cols-2">
                  <div>
                    <label htmlFor="fnscope-skill-name" className={LABEL}>
                      Name
                    </label>
                    <input
                      id="fnscope-skill-name"
                      type="text"
                      value={skillNameInput}
                      onChange={(event) => setSkillNameInput(event.target.value)}
                      placeholder="Domain-first planning"
                      className={INPUT}
                    />
                  </div>
                  <div>
                    <label htmlFor="fnscope-skill-description" className={LABEL}>
                      Description (optional)
                    </label>
                    <input
                      id="fnscope-skill-description"
                      type="text"
                      value={skillDescription}
                      onChange={(event) => setSkillDescription(event.target.value)}
                      className={INPUT}
                    />
                  </div>
                </div>
                <div className="mt-3">
                  <label htmlFor="fnscope-skill-instructions" className={LABEL}>
                    Instructions
                  </label>
                  <textarea
                    id="fnscope-skill-instructions"
                    rows={5}
                    value={skillInstructions}
                    onChange={(event) => setSkillInstructions(event.target.value)}
                    placeholder="How the assistant should plan from the goal, step by step..."
                    className={`${TEXTAREA} font-sans text-[13px] leading-5`}
                  />
                </div>
                <div className="mt-4">
                  <Button
                    variant="primary"
                    size="md"
                    disabled={busy || loading}
                    onClick={() => void importSkill()}
                  >
                    <Plus className="h-4 w-4" aria-hidden="true" />
                    Import skill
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
              className="space-y-5"
            >
              <div className="flex flex-wrap items-start justify-between gap-3">
                <div>
                  <h3 className="text-[15px] font-semibold text-ink">
                    Plans for {activeGoal ? activeGoal.title : projectLabel}
                  </h3>
                  <p className="mt-1 max-w-[640px] text-[12.5px] leading-5 text-muted">
                    Active skill: <span className="text-ink">{activeSkill ? activeSkill.name : activeSkillIdNow}</span>.
                    Each plan is an ordered list of patches; patch rows link to the real schemas and
                    drafts in this project.
                  </p>
                </div>
                {onAskAssistant ? (
                  <Button
                    variant="primary"
                    size="md"
                    disabled={busy || !activeGoal}
                    onClick={askAssistant}
                    title="Open the assistant to plan from the active goal and skill"
                  >
                    <Sparkles className="h-4 w-4" aria-hidden="true" />
                    Ask assistant to plan
                  </Button>
                ) : null}
              </div>

              {planList.length === 0 ? (
                <section className="rounded-xl border border-dashed border-line-strong bg-bg px-6 py-8 text-center">
                  <span className="mx-auto grid h-11 w-11 place-items-center rounded-full border border-accent/25 bg-accent/10 text-accent">
                    <Layers className="h-5 w-5" aria-hidden="true" />
                  </span>
                  <h4 className="mt-3 text-[15px] font-semibold text-ink">
                    No plan saved for this project yet
                  </h4>
                  <p className="mx-auto mt-1.5 max-w-[560px] text-[13px] leading-5 text-muted">
                    Ask the assistant to plan from the goal. It reads the active skill, breaks the
                    goal into ordered patches and saves them here with the schemas and drafts each
                    patch touches.
                  </p>
                  {onAskAssistant ? (
                    <div className="mt-4 flex justify-center">
                      <Button
                        variant="primary"
                        size="md"
                        disabled={busy || !activeGoal}
                        onClick={askAssistant}
                      >
                        <Sparkles className="h-4 w-4" aria-hidden="true" />
                        Ask assistant to plan
                      </Button>
                    </div>
                  ) : null}
                </section>
              ) : (
                <div className="space-y-4">
                  {planList.map((plan) => {
                    const progress = planProgress(plan);
                    return (
                      <section key={plan.id} className="rounded-xl border border-line bg-bg p-5">
                        <div className="flex flex-wrap items-start justify-between gap-3">
                          <div className="min-w-0">
                            <div className="flex flex-wrap items-center gap-1.5">
                              <h4 className="text-[15px] font-semibold text-ink">{plan.title}</h4>
                              <Badge tone="neutral">
                                {progress.done}/{progress.total} patches done
                              </Badge>
                              <Badge tone="info">
                                skill {skillName(skills, plan.skillId)}
                              </Badge>
                              <Badge tone="neutral">goal revision {plan.goalRevision}</Badge>
                            </div>
                            {plan.summary ? (
                              <p className="mt-1.5 text-[13px] leading-5 text-muted">
                                {plan.summary}
                              </p>
                            ) : null}
                          </div>
                          <span className="font-mono text-[10.5px] text-faint">{plan.id}</span>
                        </div>
                        <ol className="mt-4 space-y-3">
                          {plan.patches.map((patch, index) => (
                            <li
                              key={patch.id || `${plan.id}-${index}`}
                              className="rounded-lg border border-line bg-surface px-4 py-3"
                            >
                              <div className="flex flex-wrap items-center gap-2">
                                <span className="grid h-6 w-6 shrink-0 place-items-center rounded-full border border-line-strong bg-bg font-mono text-[11px] text-muted">
                                  {index + 1}
                                </span>
                                <Badge tone={patchTone(patch.status)}>
                                  {patchStatusLabel(patch.status)}
                                </Badge>
                                <span className="text-[13.5px] font-medium text-ink">
                                  {patch.title}
                                </span>
                              </div>
                              {patch.summary ? (
                                <p className="mt-2 whitespace-pre-wrap pl-8 text-[13px] leading-5 text-muted">
                                  {patch.summary}
                                </p>
                              ) : null}
                              {patch.dependsOn.length ? (
                                <p className="mt-1.5 pl-8 font-mono text-[10.5px] text-faint">
                                  depends on {patch.dependsOn.join(', ')}
                                </p>
                              ) : null}
                              {patch.schemaIds.length || patch.draftIds.length ? (
                                <div className="mt-2.5 flex flex-wrap items-center gap-2 pl-8">
                                  {patch.schemaIds.map((schemaId) => (
                                    <button
                                      key={schemaId}
                                      type="button"
                                      onClick={() => openSchema(schemaId)}
                                      title={`Open schema ${schemaId}`}
                                      className="inline-flex items-center gap-1 rounded-md border border-info/30 bg-info/10 px-2 py-1 font-mono text-[11px] text-info hover:bg-info/20 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50"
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
                                      className="inline-flex items-center gap-1 rounded-md border border-accent/30 bg-accent/10 px-2 py-1 font-mono text-[11px] text-accent hover:bg-accent/20 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50"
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
                  })}
                </div>
              )}
            </div>
          ) : null}
        </div>
      </section>
    </div>
  );
}

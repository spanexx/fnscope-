import React, { useCallback, useEffect, useRef, useState } from 'react';
import ReactMarkdown from 'react-markdown';
import remarkGfm from 'remark-gfm';
import {
  AlertCircle,
  BookOpen,
  Boxes,
  Check,
  Folder,
  Layers,
  Loader2,
  MessageSquare,
  Pencil,
  Plus,
  Sparkles,
  Target,
  Trash2,
  X,
} from 'lucide-react';
import AppModal from '../components/AppModal';
import Badge from '../components/Badge';
import Button from '../components/Button';
import IconButton from '../components/IconButton';
import MarkdownPreviewModal from '../components/MarkdownPreviewModal';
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
  goalMarkdownBody,
  normalizeGoalState,
  parseGoalText,
  patchStatusLabel,
  plainSummary,
  planProgress,
  skillName,
  type SkillRecord,
  type GoalDetailResult,
  type GoalRecord,
  type GoalState,
  type PlanRecord,
} from '../lib/goals';
import type { ScopeDescriptor } from '../lib/types';
import TypesPanel from '../types/TypesPanel';
import AnnotationsPanel from '../annotations/AnnotationsPanel';
import { useFocusTrap } from '../state/useFocusTrap';

interface GoalDialogProps {
  open: boolean;
  /** The active project; goals, skills and plans are always scoped to it. */
  scope: ScopeDescriptor | null;
  onClose: () => void;
  onOpenSchema: (schemaId: string) => void;
  onOpenDraft: (draftId: string) => void;
  onAskAssistant?: () => void;
  /** Optional tab requested by the opener (e.g. a Type mention focuses Types). */
  initialTab?: Tab;
}

type Tab = 'goal' | 'skill' | 'plan' | 'types' | 'annotations';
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

/** Short plain description shown in folded goal and skill lists. */
function goalDescription(goal: GoalRecord): string {
  const body = goalMarkdownBody(goal.intent, goal.title) || goal.intent;
  return plainSummary(body, 170) || 'No description yet.';
}

/**
 * Goal workspace for one project: folded goal list and skill list that open in
 * the shared Markdown preview modal, plus per-patch plans.
 */
export default function GoalDialog({
  open,
  scope,
  onClose,
  onOpenSchema,
  onOpenDraft,
  onAskAssistant,
  initialTab = 'goal',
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
  const [previewGoal, setPreviewGoal] = useState<GoalRecord | null>(null);
  const [previewSkill, setPreviewSkill] = useState<SkillRecord | null>(null);
  const [skillFormOpen, setSkillFormOpen] = useState(false);

  const openDialog = open && Boolean(scope) && !scope?.compatibility;
  const nestedModalOpen = Boolean(previewGoal || previewSkill || skillFormOpen);

  const requestClose = useCallback(() => {
    if (!busy) onClose();
  }, [busy, onClose]);

  useFocusTrap(dialogRef, openDialog && !nestedModalOpen, requestClose, {
    initialFocus: true,
    restoreFocus: true,
  });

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
        window.dispatchEvent(new CustomEvent('fnscope:context-library-changed'));
      }
    },
    [scope]
  );

  useEffect(() => {
    if (!openDialog || !scope) return;
    setTab(initialTab);
    setFormMode('view');
    setPreviewGoal(null);
    setPreviewSkill(null);
    setSkillFormOpen(false);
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

  function openGoalPreview(goal: GoalRecord) {
    selectGoal(goal.id);
    setPreviewGoal(goal);
  }

  function startCreateGoal() {
    setFormMode('create');
    setEditTitle('');
    setEditIntent('');
    setEditConstraints('');
    setPreviewGoal(null);
    setError(null);
    setNotice(null);
  }

  function startEditGoalFrom(goal: GoalRecord) {
    setSelectedGoalId(goal.id);
    setEditTitle(goal.title);
    setEditIntent(goal.intent);
    setEditConstraints(goal.constraints.join('\n'));
    setFormMode('edit');
    setPreviewGoal(null);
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
      setPreviewGoal(null);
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
      setPreviewSkill(null);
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
      setSkillFormOpen(false);
      await load(selectedGoalId);
    }, 'Skill added and selected.');
  }

  async function removeSkill(skillId: string) {
    await perform(async (valid) => {
      await deleteSkill(valid, skillId);
      setPreviewSkill(null);
      await load(selectedGoalId);
    }, 'Skill deleted.');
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
  const previewSkillCurrent = previewSkill
    ? skills.find((skill) => skill.id === previewSkill.id) ?? previewSkill
    : null;
  const previewGoalIsActive = Boolean(
    previewGoal && goalState.activeGoalId === previewGoal.id
  );
  const previewGoalDetail =
    previewGoal && detail?.goal?.id === previewGoal.id ? detail : null;
  const previewGoalHistory = previewGoalDetail
    ? previewGoalDetail.revisions.filter(
        (revision) =>
          !(
            revision.status === 'approved' &&
            previewGoalDetail.goal?.revision === revision.revision
          )
      )
    : [];
  const previewGoalBody = previewGoal
    ? goalMarkdownBody(previewGoal.intent, previewGoal.title)
    : '';
  const shownPlans = selectedGoalId
    ? plans.filter((plan) => plan.goalId === selectedGoalId)
    : plans;
  const planList = shownPlans.length ? shownPlans : plans;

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
                own goals, skills and plans; the assistant and operator stay global.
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
              ['types', 'Types / Models', Boxes],
              ['annotations', 'Annotations', MessageSquare],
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
          {error && !skillFormOpen ? (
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
                  <h3 className="text-[15px] font-semibold text-ink">
                    {formMode === 'create'
                      ? 'Write a goal for this project'
                      : 'Edit this project goal'}
                  </h3>
                  <p className="mt-1 text-[12.5px] leading-5 text-muted">
                    Write freely in Markdown. Switch to Preview to read it the way the assistant
                    will. Saving an edit records a new approved revision.
                  </p>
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
                      minHeightClass="min-h-[260px]"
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
                      <Button size="md" disabled={busy} onClick={() => setFormMode('view')}>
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
              ) : (
                <div className="space-y-4">
                  <div className="flex flex-wrap items-end justify-between gap-3">
                    <div>
                      <h3 className="text-[15px] font-semibold text-ink">Goals</h3>
                      <p className="mt-1 max-w-[640px] text-[12.5px] leading-5 text-muted">
                        Click a goal to preview it as Markdown. The active goal is written to{' '}
                        <span className="font-mono text-ink">.agents/goals/GOAL.md</span> so
                        agents can read it when needed, and it guides planning for {projectLabel}.
                      </p>
                    </div>
                    <Button
                      variant="primary"
                      size="sm"
                      disabled={busy || loading}
                      onClick={startCreateGoal}
                    >
                      <Plus className="h-3.5 w-3.5" aria-hidden="true" />
                      New goal
                    </Button>
                  </div>

                  {goals.length > 0 ? (
                    <div className="space-y-2.5">
                      {goals.map((goal) => {
                        const active = goalState.activeGoalId === goal.id;
                        return (
                          <button
                            key={goal.id}
                            type="button"
                            onClick={() => openGoalPreview(goal)}
                            className="group flex w-full items-start justify-between gap-3 rounded-xl border border-line bg-bg px-4 py-3.5 text-left transition-colors hover:border-line-strong hover:bg-raised focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50"
                          >
                            <span className="min-w-0">
                              <span className="block truncate text-[14px] font-semibold text-ink group-hover:text-accent">
                                {goal.title}
                              </span>
                              <span className="mt-1 block text-[12.5px] leading-5 text-muted">
                                {goalDescription(goal)}
                              </span>
                            </span>
                            {active ? <Badge tone="ok">active</Badge> : null}
                          </button>
                        );
                      })}
                    </div>
                  ) : !loading ? (
                    <section className="rounded-xl border border-dashed border-line-strong bg-bg px-6 py-8 text-center">
                      <span className="mx-auto grid h-11 w-11 place-items-center rounded-full border border-accent/25 bg-accent/10 text-accent">
                        <Target className="h-5 w-5" aria-hidden="true" />
                      </span>
                      <h3 className="mt-3 text-[15px] font-semibold text-ink">
                        No goal yet for {projectLabel}
                      </h3>
                      <p className="mx-auto mt-1.5 max-w-[520px] text-[13px] leading-5 text-muted">
                        Describe what this project should achieve in Markdown. Every project,
                        including projects you already scanned, can have its own persistent goal.
                      </p>
                      <div className="mt-4 flex justify-center">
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

                  <details className="group rounded-xl border border-line bg-bg">
                    <summary className="flex cursor-pointer list-none items-center justify-between gap-2 px-5 py-3 text-[13px] font-medium text-muted hover:text-ink focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50">
                      Paste a goal instead (JSON or plain text)
                      <span className="font-mono text-[10.5px] text-faint group-open:hidden">
                        Open
                      </span>
                      <span className="hidden font-mono text-[10.5px] text-faint group-open:inline">
                        Close
                      </span>
                    </summary>
                    <div className="border-t border-line px-5 py-4">
                      <p className="text-[12px] leading-5 text-muted">
                        Paste JSON{' '}
                        <span className="font-mono">{'{title, intent, constraints}'}</span> or plain
                        text: the first line is the title and the rest is the intent. Importing adds
                        the goal to this project and activates it.
                      </p>
                      <textarea
                        aria-label="Goal text"
                        rows={4}
                        value={importText}
                        onChange={(event) => setImportText(event.target.value)}
                        placeholder={
                          'Book rooms for guests\nLet guests reserve a room, see availability and avoid double bookings.'
                        }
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
                      </div>
                    </div>
                  </details>
                </div>
              )}
            </div>
          ) : null}

          {tab === 'skill' ? (
            <div
              role="tabpanel"
              id="fnscope-goal-panel-skill"
              aria-labelledby="fnscope-goal-tab-skill"
              className="space-y-4"
            >
              <div className="flex flex-wrap items-end justify-between gap-3">
                <div>
                  <h3 className="text-[15px] font-semibold text-ink">Skills</h3>
                  <p className="mt-1 max-w-[660px] text-[12.5px] leading-5 text-muted">
                    Click a skill to preview its instructions. Every skill in this project is
                    written to{' '}
                    <span className="font-mono text-ink">.agents/skills/&lt;name&gt;/SKILL.md</span>{' '}
                    so OpenCode and other coding agents discover it automatically. The active skill
                    guides planning for {projectLabel}.
                  </p>
                </div>
                <Button
                  variant="primary"
                  size="sm"
                  disabled={busy || loading}
                  onClick={() => {
                    setError(null);
                    setNotice(null);
                    setSkillFormOpen(true);
                  }}
                >
                  <Plus className="h-3.5 w-3.5" aria-hidden="true" />
                  Add Skill
                </Button>
              </div>

              <div className="space-y-2.5">
                {skills.map((skill) => {
                  const isActive = skill.id === activeSkillIdNow;
                  return (
                    <button
                      key={skill.id}
                      type="button"
                      onClick={() => setPreviewSkill(skill)}
                      className="group flex w-full items-start justify-between gap-3 rounded-xl border border-line bg-bg px-4 py-3.5 text-left transition-colors hover:border-line-strong hover:bg-raised focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50"
                    >
                      <span className="min-w-0">
                        <span className="block truncate text-[14px] font-semibold text-ink group-hover:text-accent">
                          {skill.name}
                        </span>
                        <span className="mt-1 block text-[12.5px] leading-5 text-muted">
                          {skill.description.trim() || 'No description yet.'}
                        </span>
                      </span>
                      <span className="flex shrink-0 items-center gap-1.5">
                        {skill.builtin ? <Badge tone="neutral">built-in</Badge> : null}
                        {isActive ? <Badge tone="ok">active</Badge> : null}
                      </span>
                    </button>
                  );
                })}
              </div>
            </div>
          ) : null}

          {tab === 'types' ? <TypesPanel scope={scope} onOpenSchema={onOpenSchema} /> : null}
          {tab === 'annotations' ? (
            <AnnotationsPanel
              scope={scope}
              onOpenSchema={onOpenSchema}
              onOpenDraft={onOpenDraft}
            />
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
                    Active skill:{' '}
                    <span className="text-ink">
                      {activeSkill ? activeSkill.name : activeSkillIdNow}
                    </span>
                    . Each plan is an ordered list of patches; patch rows link to the real schemas
                    and drafts in this project.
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

      <MarkdownPreviewModal
        open={Boolean(previewGoal)}
        title={previewGoal?.title || ''}
        subtitle={
          previewGoal ? (
            <span>
              Goal &middot; revision {previewGoal.revision}
              {previewGoalIsActive ? ' · Active' : ''}
            </span>
          ) : undefined
        }
        markdown={previewGoalBody}
        onClose={() => setPreviewGoal(null)}
        footer={
          previewGoal ? (
            <>
              {!previewGoalIsActive ? (
                <Button
                  variant="primary"
                  size="sm"
                  disabled={busy}
                  onClick={() => void activateGoal(previewGoal.id)}
                >
                  Make active
                </Button>
              ) : null}
              <Button
                size="sm"
                disabled={busy}
                onClick={() => startEditGoalFrom(previewGoal)}
              >
                <Pencil className="h-3.5 w-3.5" aria-hidden="true" />
                Edit
              </Button>
              <Button
                size="sm"
                variant="danger"
                disabled={busy}
                onClick={() => void removeGoal(previewGoal.id)}
              >
                <Trash2 className="h-3.5 w-3.5" aria-hidden="true" />
                Delete
              </Button>
              <Button size="sm" onClick={() => setPreviewGoal(null)}>
                Close
              </Button>
            </>
          ) : undefined
        }
      >
        {previewGoal && previewGoal.constraints.length ? (
          <div>
            <span className={LABEL}>Constraints and non-goals</span>
            <ul className="mt-1 grid gap-1.5 sm:grid-cols-2">
              {previewGoal.constraints.map((constraint) => (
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
        {previewGoal && previewGoalHistory.length > 0 ? (
          <div className={previewGoal.constraints.length ? 'mt-4' : undefined}>
            <h4 className="mb-2 text-[12px] font-semibold uppercase tracking-[0.08em] text-faint">
              Goal history
            </h4>
            <div className="space-y-2.5">
              {previewGoalHistory.map((revision) => {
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
                      <p className="mt-1.5 text-[11.5px] text-faint">Note: {revision.note}</p>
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
          </div>
        ) : null}
      </MarkdownPreviewModal>

      <MarkdownPreviewModal
        open={Boolean(previewSkillCurrent)}
        title={previewSkillCurrent?.name || ''}
        subtitle={
          previewSkillCurrent ? (
            <span>
              Skill
              {previewSkillCurrent.builtin ? ' · Built-in' : ' · Custom'}
              {previewSkillCurrent.id === activeSkillIdNow ? ' · Active' : ''}
            </span>
          ) : undefined
        }
        markdown={previewSkillCurrent?.instructions || ''}
        onClose={() => setPreviewSkill(null)}
        footer={
          previewSkillCurrent ? (
            <>
              {previewSkillCurrent.id !== activeSkillIdNow ? (
                <Button
                  variant="primary"
                  size="sm"
                  disabled={busy}
                  onClick={() => void chooseSkill(previewSkillCurrent.id)}
                >
                  Use this skill
                </Button>
              ) : null}
              {!previewSkillCurrent.builtin ? (
                <Button
                  variant="danger"
                  size="sm"
                  disabled={busy}
                  onClick={() => void removeSkill(previewSkillCurrent.id)}
                >
                  <Trash2 className="h-3.5 w-3.5" aria-hidden="true" />
                  Delete skill
                </Button>
              ) : null}
              <Button size="sm" onClick={() => setPreviewSkill(null)}>
                Close
              </Button>
            </>
          ) : undefined
        }
      >
        {previewSkillCurrent?.description ? (
          <p className="text-[12.5px] leading-5 text-muted">{previewSkillCurrent.description}</p>
        ) : null}
      </MarkdownPreviewModal>

      <AppModal
        open={skillFormOpen}
        onClose={() => setSkillFormOpen(false)}
        eyebrow="Skills"
        title="Add Skill"
        subtitle={
          <span>
            Saved under <span className="font-mono text-ink">.agents/skills</span> in {projectLabel}{' '}
            and made active for this project.
          </span>
        }
        icon={<BookOpen className="h-5 w-5" aria-hidden="true" />}
        maxWidthClass="max-w-[620px]"
        busy={busy}
        footer={
          <>
            <Button size="md" disabled={busy} onClick={() => setSkillFormOpen(false)}>
              Cancel
            </Button>
            <Button
              variant="primary"
              size="md"
              disabled={busy || loading}
              onClick={() => void importSkill()}
            >
              <Plus className="h-4 w-4" aria-hidden="true" />
              Add Skill
            </Button>
          </>
        }
      >
        <div className="space-y-3">
          {error ? (
            <div
              role="alert"
              className="flex items-start gap-2 rounded-lg border border-err/35 bg-err/10 px-3 py-2 text-[12.5px] leading-5 text-ink"
            >
              <AlertCircle className="mt-0.5 h-4 w-4 shrink-0 text-err" aria-hidden="true" />
              <span>{error}</span>
            </div>
          ) : null}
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
              Description
            </label>
            <input
              id="fnscope-skill-description"
              type="text"
              value={skillDescription}
              onChange={(event) => setSkillDescription(event.target.value)}
              placeholder="One sentence shown in the skills list"
              className={INPUT}
            />
          </div>
          <div>
            <label htmlFor="fnscope-skill-instructions" className={LABEL}>
              Instructions (Markdown)
            </label>
            <textarea
              id="fnscope-skill-instructions"
              rows={8}
              value={skillInstructions}
              onChange={(event) => setSkillInstructions(event.target.value)}
              placeholder={'1. Read the project goal.\n2. Design schemas before drafts.\n3. Save ordered patches with plan.upsert.'}
              className={`${TEXTAREA} font-sans text-[13px] leading-5`}
            />
          </div>
        </div>
      </AppModal>
    </div>
  );
}

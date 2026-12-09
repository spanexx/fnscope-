import React, { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import ReactMarkdown from 'react-markdown';
import remarkGfm from 'remark-gfm';
import {
  Bot,
  CornerDownLeft,
  KeyRound,
  Loader2,
  Send,
  Settings2,
  ShieldAlert,
  Sparkles,
  Wrench,
  X,
} from 'lucide-react';
import IconButton from '../components/IconButton';
import { applyBlueprintPatch, askAssistant, fetchBlueprintCheck, fetchHealth } from '../api';
import {
  sortFindings,
  type BlueprintCheckResult,
  type BlueprintFinding,
  type BlueprintSeverity,
} from '../lib/blueprintCheck';
import type {
  AssistantContextSummary,
  AssistantMessage,
  FnGraph,
  FnRecord,
  ScopeDescriptor,
} from '../lib/types';
import { assistantContextLine, assistantNeighbours } from './context';
import type { AssistantMention } from './askContext';

export interface AssistantPanelProps {
  scope: ScopeDescriptor;
  /** The focused function; null on a data-only project where only the audit runs. */
  fn: FnRecord | null;
  graph: FnGraph;
  /** Whether the persistent right dock is visible. */
  open: boolean;
  /** Closes the dock. */
  onClose: () => void;
  /** Contextual mention from a function, input, caller or step. */
  mention?: AssistantMention | null;
  /** Bumped when AI settings are saved, so capability is re-checked. */
  aiRevision?: number;
  /** Opens the shared browser AI setup dialog. */
  onOpenSettings?: () => void;
  /** Hands the latest workspace findings to App so the canvas can badge cards. */
  onFindingsChange?: (findings: BlueprintFinding[]) => void;
}

interface Turn {
  role: 'user' | 'assistant';
  content: string;
  context?: AssistantContextSummary;
  mentions?: AssistantMention[];
}

const MAX_INCLUDED = 3;

/** One chip tone per severity, shared by the summary list and each row. */
const SEVERITY_CHIP: Record<BlueprintSeverity, string> = {
  error: 'border-err/40 bg-err/10 text-err',
  warning: 'border-warn/40 bg-warn/10 text-warn',
  info: 'border-accent/40 bg-accent/10 text-accent',
};

/**
 * Floating, non-modal assistant. It never holds a second copy of the project:
 * the server receives the selected function, its source and immediate neighbours.
 */
export default function AssistantPanel({
  scope,
  fn,
  graph,
  open,
  onClose,
  mention,
  aiRevision = 0,
  onOpenSettings,
  onFindingsChange,
}: AssistantPanelProps) {
  const [configured, setConfigured] = useState<boolean | null>(null);
  const [turns, setTurns] = useState<Turn[]>([]);
  const [question, setQuestion] = useState('');
  const [mentions, setMentions] = useState<AssistantMention[]>([]);
  const [include, setInclude] = useState<string[]>([]);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [blueprint, setBlueprint] = useState<BlueprintCheckResult | null>(null);
  const [checking, setChecking] = useState(false);
  const [applyingFix, setApplyingFix] = useState<string | null>(null);
  const [blueprintError, setBlueprintError] = useState<string | null>(null);
  const inputRef = useRef<HTMLTextAreaElement>(null);
  const listRef = useRef<HTMLDivElement>(null);
  const requestRef = useRef<AbortController | null>(null);
  const checkRef = useRef<AbortController | null>(null);

  const findings = useMemo(
    () => (blueprint ? sortFindings(blueprint.findings) : []),
    [blueprint]
  );
  const severityCounts = useMemo(() => {
    const counts: Record<BlueprintSeverity, number> = { error: 0, warning: 0, info: 0 };
    for (const finding of blueprint?.findings ?? []) counts[finding.severity] += 1;
    return counts;
  }, [blueprint]);

  const neighbours = useMemo(() => (fn ? assistantNeighbours(graph, fn) : []), [graph, fn]);

  // A different function is a different conversation; context must not leak across selections.
  useEffect(() => {
    requestRef.current?.abort();
    setTurns([]);
    setQuestion('');
    setMentions([]);
    setInclude([]);
    setError(null);
    setBusy(false);
  }, [scope.id, fn?.id]);

  useEffect(() => {
    if (!open) return;
    const controller = new AbortController();
    fetchHealth(controller.signal)
      .then((health) => setConfigured(health.assistant?.configured ?? null))
      .catch(() => {
        // An older server may not report assistant capability; the first ask decides.
      });
    return () => controller.abort();
  }, [open, aiRevision]);

  useEffect(() => {
    if (!open) return;
    const frame = window.requestAnimationFrame(() => inputRef.current?.focus());
    return () => window.cancelAnimationFrame(frame);
  }, [open]);

  useEffect(() => {
    if (!open || !mention) return;
    setMentions((previous) => {
      if (previous.some((entry) => entry.id === mention.id)) return previous;
      return [...previous, mention];
    });
    const frame = window.requestAnimationFrame(() => inputRef.current?.focus());
    return () => window.cancelAnimationFrame(frame);
  }, [open, mention?.seq]);

  useEffect(() => {
    const list = listRef.current;
    if (list) list.scrollTop = list.scrollHeight;
  }, [turns, busy]);

  const ask = useCallback(
    async (text: string) => {
      const trimmed = text.trim();
      if (!fn || !trimmed || busy || configured === false) return;
      const activeMentions = mentions;
      const focus = activeMentions.length
        ? `The user explicitly mentioned: ${activeMentions
            .map((entry) => `${entry.label}${entry.detail ? ` (${entry.detail})` : ''}`)
            .join('; ')}. Treat these as the focus of the question.`
        : '';
      const serverQuestion = focus ? `${focus}\n\n${trimmed}` : trimmed;
      const history: AssistantMessage[] = turns
        .slice(-12)
        .map((turn) => ({ role: turn.role, content: turn.content }));
      requestRef.current?.abort();
      const controller = new AbortController();
      requestRef.current = controller;

      setTurns((previous) => [
        ...previous,
        { role: 'user', content: trimmed, mentions: activeMentions },
      ]);
      setQuestion('');
      setMentions([]);
      setBusy(true);
      setError(null);
      try {
        const response = await askAssistant(
          scope,
          { fnId: fn.id, question: serverQuestion, history, include },
          controller.signal
        );
        if (controller.signal.aborted) return;
        if (response.ok && response.answer) {
          setTurns((previous) => [
            ...previous,
            { role: 'assistant', content: response.answer as string, context: response.context },
          ]);
          return;
        }
        const message = response.error || 'The assistant returned no answer.';
        if (/not configured/i.test(message)) {
          setConfigured(false);
          setError(null);
        } else {
          setError(message);
        }
      } catch (caught) {
        if (controller.signal.aborted) return;
        setError(caught instanceof Error ? caught.message : String(caught));
      } finally {
        if (!controller.signal.aborted) setBusy(false);
      }
    },
    [busy, configured, fn, include, mentions, scope, turns]
  );

  const toggleNeighbour = useCallback((id: string) => {
    setInclude((previous) => {
      if (previous.includes(id)) return previous.filter((entry) => entry !== id);
      if (previous.length >= MAX_INCLUDED) return previous;
      return [...previous, id];
    });
  }, []);

  useEffect(() => () => checkRef.current?.abort(), []);

  /** Read-only audit of the whole blueprint; App receives the findings for badges. */
  const runBlueprintCheck = useCallback(async () => {
    checkRef.current?.abort();
    const controller = new AbortController();
    checkRef.current = controller;
    setChecking(true);
    setBlueprintError(null);
    try {
      const result = await fetchBlueprintCheck(scope, controller.signal);
      if (controller.signal.aborted) return;
      setBlueprint(result);
      onFindingsChange?.(result.findings);
    } catch (caught) {
      if (controller.signal.aborted) return;
      setBlueprintError(caught instanceof Error ? caught.message : String(caught));
    } finally {
      if (!controller.signal.aborted) setChecking(false);
    }
  }, [onFindingsChange, scope]);

  /** Apply a deterministic patch through the normal PUT, then re-audit. */
  const applyFinding = useCallback(
    async (finding: BlueprintFinding) => {
      if (!finding.patch || applyingFix) return;
      setApplyingFix(finding.id);
      setBlueprintError(null);
      try {
        await applyBlueprintPatch(scope, finding.patch);
        await runBlueprintCheck();
      } catch (caught) {
        setBlueprintError(caught instanceof Error ? caught.message : String(caught));
      } finally {
        setApplyingFix(null);
      }
    },
    [applyingFix, runBlueprintCheck, scope]
  );

  const lastQuestion = [...turns].reverse().find((turn) => turn.role === 'user')?.content;

  if (!open) return null;

  return (
    <section
      id="fnscope-assistant-panel"
      aria-label="fnscope assistant"
      className="flex h-full w-full flex-col overflow-hidden bg-surface"
      onKeyDown={(event) => {
        if (event.key === 'Escape') {
          event.stopPropagation();
          onClose();
        }
      }}
    >
        <header className="flex shrink-0 items-start justify-between gap-2 border-b border-line px-3 py-2">
          <div className="min-w-0">
            <div className="flex items-center gap-1.5">
              <span className="grid h-6 w-6 place-items-center rounded-full bg-accent/15 text-accent">
                <Bot className="h-3.5 w-3.5" aria-hidden="true" />
              </span>
              <span className="text-[13.5px] font-medium text-ink">fnscope assistant</span>
            </div>
            <p className="mt-1 truncate font-mono text-[11.5px] text-muted" title={`${scope.label}${fn ? ` \u00b7 ${fn.filePath}:${fn.line}` : ''}`}>
              {fn ? `${fn.name}() \u00b7 ` : ''}{scope.label}
            </p>
          </div>
          <div className="flex shrink-0 items-center gap-0.5">
            {onOpenSettings ? (
              <IconButton
                label="AI setup"
                size="sm"
                onClick={onOpenSettings}
                title="Set up the AI provider"
              >
                <Settings2 className="h-3.5 w-3.5" aria-hidden="true" />
              </IconButton>
            ) : null}
            <IconButton label="Close assistant" size="sm" onClick={onClose}>
              <X className="h-3.5 w-3.5" aria-hidden="true" />
            </IconButton>
          </div>
        </header>

        <section
          data-blueprint-panel
          aria-label="Blueprint check"
          className="shrink-0 border-b border-line bg-wash/30 px-3 py-2"
        >
          <div className="flex items-center justify-between gap-2">
            <span className="flex items-center gap-1.5 text-[10.5px] font-medium uppercase tracking-[0.12em] text-muted">
              <ShieldAlert className="h-3.5 w-3.5 text-accent" aria-hidden="true" />
              Blueprint
            </span>
            <button
              type="button"
              onClick={() => void runBlueprintCheck()}
              disabled={checking}
              className="inline-flex items-center gap-1.5 rounded-md border border-accent bg-accent px-2 py-1 text-[11.5px] font-medium text-accent-ink hover:bg-accent/90 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50 disabled:cursor-not-allowed disabled:opacity-50"
            >
              {checking ? (
                <Loader2 className="h-3 w-3 animate-spin" aria-hidden="true" />
              ) : (
                <ShieldAlert className="h-3 w-3" aria-hidden="true" />
              )}
              Inspect Blueprint
            </button>
          </div>

          {blueprintError ? (
            <p
              role="alert"
              className="mt-1.5 rounded border border-err/35 bg-err/10 px-2 py-1 text-[11.5px] leading-4 text-ink"
            >
              {blueprintError}
            </p>
          ) : null}

          {blueprint ? (
            <>
              <p className="mt-1.5 font-mono text-[10.5px] tabular-nums text-muted">
                {severityCounts.error} errors {'\u00b7'} {severityCounts.warning} warnings{' '}
                {'\u00b7'} {severityCounts.info} info
              </p>
              {findings.length ? (
                <ul className="mt-1.5 max-h-[190px] space-y-1 overflow-y-auto overscroll-contain pr-0.5">
                  {findings.map((finding) => (
                    <li
                      key={finding.id}
                      data-blueprint-finding={finding.id}
                      className="border border-line bg-panel px-2 py-1.5"
                    >
                      <div className="flex items-center gap-1.5">
                        <span
                          className={`shrink-0 border px-1 py-0.5 font-mono text-[8.5px] uppercase tracking-[0.1em] ${SEVERITY_CHIP[finding.severity]}`}
                        >
                          {finding.severity}
                        </span>
                        <span
                          className="min-w-0 flex-1 truncate font-mono text-[10px] text-faint"
                          title={`${finding.rule} \u00b7 ${finding.targetKind}:${finding.targetId}`}
                        >
                          {finding.rule} {'\u00b7'} {finding.targetKind}:{finding.targetId}
                        </span>
                        {finding.patch ? (
                          <button
                            type="button"
                            onClick={() => void applyFinding(finding)}
                            disabled={Boolean(applyingFix)}
                            title="Apply this deterministic fix and re-check"
                            className="inline-flex shrink-0 items-center gap-1 rounded border border-accent/40 bg-accent/10 px-1.5 py-0.5 text-[10px] font-medium text-accent hover:bg-accent/20 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50 disabled:cursor-not-allowed disabled:opacity-50"
                          >
                            {applyingFix === finding.id ? (
                              <Loader2 className="h-2.5 w-2.5 animate-spin" aria-hidden="true" />
                            ) : (
                              <Wrench className="h-2.5 w-2.5" aria-hidden="true" />
                            )}
                            Apply Fix
                          </button>
                        ) : null}
                      </div>
                      <p className="mt-1 text-[11.5px] leading-4 text-muted">{finding.message}</p>
                    </li>
                  ))}
                </ul>
              ) : (
                <p className="mt-1.5 text-[11.5px] text-muted">
                  No blueprint findings. Schemas, drafts and wires agree.
                </p>
              )}
              <p className="mt-1 font-mono text-[9.5px] text-faint">
                Checked {blueprint.checked.schemas} schemas {'\u00b7'} {blueprint.checked.drafts}{' '}
                drafts {'\u00b7'} {blueprint.checked.edges} edges {'\u00b7'}{' '}
                {blueprint.checked.rules} rules
              </p>
            </>
          ) : null}
        </section>

        <div
          ref={listRef}
          className="min-h-[170px] flex-1 space-y-3 overflow-y-auto px-3 py-3"
          aria-live="polite"
        >
          {configured === false ? (
            <div className="rounded-md border border-warn/35 bg-warn/10 p-2.5 text-[12px] leading-5 text-ink">
              <div className="mb-1 flex items-center gap-1.5 font-medium">
                <KeyRound className="h-3.5 w-3.5 text-warn" aria-hidden="true" />
                Assistant setup
              </div>
              <p className="text-muted">
                No AI provider is configured yet. Set the API URL, model and key here in the
                browser. fnscope sends nothing until you do.
              </p>
              {onOpenSettings ? (
                <button
                  type="button"
                  onClick={onOpenSettings}
                  className="mt-2 inline-flex items-center gap-1.5 rounded-md border border-accent bg-accent px-2 py-1 text-[12px] font-medium text-accent-ink hover:bg-accent/90 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50"
                >
                  <Settings2 className="h-3.5 w-3.5" aria-hidden="true" />
                  Set up AI
                </button>
              ) : null}
              <p className="mt-1.5 text-[11px] text-muted">
                Works with OpenAI, Ollama, LM Studio and any OpenAI-compatible endpoint.
              </p>
            </div>
          ) : turns.length === 0 && !busy ? (
            <p className="flex items-center gap-1.5 px-1 text-[11.5px] text-faint">
              <Sparkles className="h-3 w-3 text-accent" aria-hidden="true" />
              {fn
                ? `Ask about ${fn.name}(); context stays local to this function.`
                : 'Inspect the blueprint above, or select a function to ask questions about it.'}
            </p>
          ) : null}

          {turns.map((turn, index) =>
            turn.role === 'user' ? (
              <div key={index} className="ml-6 rounded-md border border-accent/25 bg-accent/10 px-2.5 py-2 text-[12.5px] leading-5 text-ink">
                <span className="sr-only">You asked</span>
                <p className="whitespace-pre-wrap">{turn.content}</p>
                {turn.mentions?.length ? (
                  <div className="mt-1 flex flex-wrap gap-1">
                    {turn.mentions.map((entry) => (
                      <span
                        key={`${entry.id}-${entry.seq}`}
                        className="rounded border border-accent/25 bg-surface/60 px-1.5 py-0.5 font-mono text-[10px] text-accent"
                      >
                        {entry.label}
                      </span>
                    ))}
                  </div>
                ) : null}
              </div>
            ) : (
              <div key={index} className="mr-2 py-1">
                <div className="mb-1 flex items-center gap-1.5 text-[11px] font-medium uppercase tracking-[0.12em] text-muted">
                  <Bot className="h-3 w-3 text-accent" aria-hidden="true" />
                  Assistant
                </div>
                <div className="assistant-markdown">
                  <ReactMarkdown remarkPlugins={[remarkGfm]}>{turn.content}</ReactMarkdown>
                </div>
                {turn.context ? (
                  <p className="mt-2 border-t border-line/60 pt-1.5 font-mono text-[10.5px] leading-4 text-faint">
                    {assistantContextLine(turn.context)}
                  </p>
                ) : null}
              </div>
            )
          )}

          {busy ? (
            <div className="mr-2 flex items-center gap-2 rounded-md border border-line bg-bg px-2.5 py-2 text-[12px] text-muted">
              <Loader2 className="h-3.5 w-3.5 animate-spin text-accent" aria-hidden="true" />
              Reading the selected context…
            </div>
          ) : null}

          {error ? (
            <div className="rounded-md border border-err/35 bg-err/10 p-2.5 text-[12px] leading-5 text-ink" role="alert">
              <p className="whitespace-pre-wrap">{error}</p>
              {lastQuestion ? (
                <button
                  type="button"
                  className="mt-1 text-[11.5px] font-medium text-accent underline-offset-2 hover:underline"
                  onClick={() => void ask(lastQuestion)}
                >
                  Try again
                </button>
              ) : null}
            </div>
          ) : null}
        </div>

        {neighbours.length > 0 && configured !== false && turns.length > 0 ? (
          <div className="shrink-0 border-t border-line/70 px-3 py-2">
            <div className="mb-1 flex items-center justify-between gap-2">
              <span className="text-[10.5px] font-medium uppercase tracking-[0.12em] text-muted">
                Go one hop deeper
              </span>
              <span className="font-mono text-[10px] text-faint">
                {include.length}/{MAX_INCLUDED} neighbour sources
              </span>
            </div>
            <div className="flex flex-wrap gap-1">
              {neighbours.slice(0, 8).map((neighbour) => {
                const selected = include.includes(neighbour.id);
                const full = include.length >= MAX_INCLUDED;
                return (
                  <button
                    key={neighbour.id}
                    type="button"
                    aria-pressed={selected}
                    disabled={!selected && full}
                    title={`${neighbour.kind === 'caller' ? 'Caller' : 'Callee'} source is only sent when included`}
                    onClick={() => toggleNeighbour(neighbour.id)}
                    className={`rounded border px-1.5 py-0.5 font-mono text-[10.5px] transition-colors focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50 ${
                      selected
                        ? 'border-accent/40 bg-accent/15 text-accent'
                        : 'border-line bg-panel text-muted hover:border-line-strong hover:text-ink disabled:cursor-not-allowed disabled:opacity-45'
                    }`}
                  >
                    {neighbour.kind === 'caller' ? '\u2191' : '\u2193'} {neighbour.name}
                  </button>
                );
              })}
            </div>
          </div>
        ) : null}

        {mentions.length ? (
          <div className="flex shrink-0 flex-wrap items-center gap-1 border-t border-line/70 bg-wash/40 px-3 py-1.5">
            <span className="text-[10.5px] font-medium uppercase tracking-[0.12em] text-muted">
              Context
            </span>
            {mentions.map((entry) => (
              <span
                key={entry.id}
                className="inline-flex items-center gap-1 rounded border border-accent/25 bg-accent/[0.07] px-1.5 py-0.5 font-mono text-[10.5px] text-accent"
              >
                {entry.label}
                <button
                  type="button"
                  aria-label={`Remove ${entry.label} from context`}
                  onClick={() =>
                    setMentions((previous) => previous.filter((item) => item.id !== entry.id))
                  }
                  className="rounded p-0.5 hover:bg-accent/15 focus-visible:outline-none focus-visible:ring-1 focus-visible:ring-accent/50"
                >
                  <X className="h-2.5 w-2.5" aria-hidden="true" />
                </button>
              </span>
            ))}
          </div>
        ) : null}

        <form
          className="shrink-0 border-t border-line bg-surface px-2.5 py-2"
          onSubmit={(event) => {
            event.preventDefault();
            void ask(question);
          }}
        >
          <div className="flex items-end gap-1.5">
            <textarea
              ref={inputRef}
              value={question}
              onChange={(event) => setQuestion(event.target.value)}
              onKeyDown={(event) => {
                if (event.key === 'Enter' && !event.shiftKey && !event.nativeEvent.isComposing) {
                  event.preventDefault();
                  void ask(question);
                }
              }}
              rows={2}
              maxLength={2000}
              disabled={busy || configured === false || !fn}
              placeholder={
                !fn
                  ? 'Select a function to ask questions'
                  : configured === false
                    ? 'Configure a model backend first'
                    : `Ask about ${fn.name}()…`
              }
              aria-label={fn ? `Ask about ${fn.name}` : 'Blueprint assistant question'}
              className="max-h-28 min-h-[46px] flex-1 resize-y rounded-md border border-line bg-bg px-2 py-1.5 text-[12.5px] leading-5 text-ink placeholder:text-faint focus-visible:border-accent/60 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/30 disabled:opacity-60"
            />
            <button
              type="submit"
              disabled={busy || configured === false || !fn || !question.trim()}
              aria-label="Send question"
              title="Send (Enter)"
              className="grid h-9 w-9 shrink-0 place-items-center rounded-md border border-accent bg-accent text-accent-ink transition-colors hover:bg-accent/90 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50 disabled:cursor-not-allowed disabled:opacity-40"
            >
              {busy ? (
                <Loader2 className="h-4 w-4 animate-spin" aria-hidden="true" />
              ) : (
                <Send className="h-4 w-4" aria-hidden="true" />
              )}
            </button>
          </div>
          <p className="mt-1 flex items-center justify-between gap-2 text-[10px] text-faint">
            <span className="inline-flex items-center gap-1">
              <CornerDownLeft className="h-2.5 w-2.5" aria-hidden="true" />
              Enter sends {'\u00b7'} Shift+Enter adds a line
            </span>
            <span>only the selected context is sent</span>
          </p>
        </form>
    </section>
  );
}

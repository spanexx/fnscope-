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
  Sparkles,
  X,
} from 'lucide-react';
import Badge from '../components/Badge';
import IconButton from '../components/IconButton';
import { askAssistant, fetchHealth } from '../api';
import type {
  AssistantContextSummary,
  AssistantMessage,
  FnGraph,
  FnRecord,
  ScopeDescriptor,
} from '../lib/types';
import { assistantContextLine, assistantNeighbours } from './context';

export interface AssistantPanelProps {
  scope: ScopeDescriptor;
  fn: FnRecord;
  graph: FnGraph;
  /** Bumped when AI settings are saved, so capability is re-checked. */
  aiRevision?: number;
  /** Opens the shared browser AI setup dialog. */
  onOpenSettings?: () => void;
}

interface Turn {
  role: 'user' | 'assistant';
  content: string;
  context?: AssistantContextSummary;
}

const MAX_INCLUDED = 3;

/**
 * Floating, non-modal assistant. It never holds a second copy of the project:
 * the server receives the selected function, its source and immediate neighbours.
 */
export default function AssistantPanel({
  scope,
  fn,
  graph,
  aiRevision = 0,
  onOpenSettings,
}: AssistantPanelProps) {
  const [open, setOpen] = useState(false);
  const [configured, setConfigured] = useState<boolean | null>(null);
  const [turns, setTurns] = useState<Turn[]>([]);
  const [question, setQuestion] = useState('');
  const [include, setInclude] = useState<string[]>([]);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const inputRef = useRef<HTMLTextAreaElement>(null);
  const listRef = useRef<HTMLDivElement>(null);
  const requestRef = useRef<AbortController | null>(null);

  const neighbours = useMemo(() => assistantNeighbours(graph, fn), [graph, fn]);

  // A different function is a different conversation; context must not leak across selections.
  useEffect(() => {
    requestRef.current?.abort();
    setTurns([]);
    setQuestion('');
    setInclude([]);
    setError(null);
    setBusy(false);
  }, [scope.id, fn.id]);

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
    const list = listRef.current;
    if (list) list.scrollTop = list.scrollHeight;
  }, [turns, busy]);

  const ask = useCallback(
    async (text: string) => {
      const trimmed = text.trim();
      if (!trimmed || busy || configured === false) return;
      const history: AssistantMessage[] = turns
        .slice(-12)
        .map((turn) => ({ role: turn.role, content: turn.content }));
      requestRef.current?.abort();
      const controller = new AbortController();
      requestRef.current = controller;

      setTurns((previous) => [...previous, { role: 'user', content: trimmed }]);
      setQuestion('');
      setBusy(true);
      setError(null);
      try {
        const response = await askAssistant(
          scope,
          { fnId: fn.id, question: trimmed, history, include },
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
    [busy, configured, fn.id, include, scope, turns]
  );

  const toggleNeighbour = useCallback((id: string) => {
    setInclude((previous) => {
      if (previous.includes(id)) return previous.filter((entry) => entry !== id);
      if (previous.length >= MAX_INCLUDED) return previous;
      return [...previous, id];
    });
  }, []);

  const lastQuestion = [...turns].reverse().find((turn) => turn.role === 'user')?.content;

  if (!open) {
    return (
      <div className="ws-assistant">
        <button
          type="button"
          onClick={() => setOpen(true)}
          aria-expanded={false}
          aria-controls="fnscope-assistant-panel"
          aria-label="Ask the fnscope assistant about this function"
          title="Ask about this function"
          className="grid h-12 w-12 place-items-center rounded-full border border-accent/40 bg-accent text-accent-ink shadow-lg transition-transform hover:scale-[1.04] focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50"
        >
          <Bot className="h-5 w-5" aria-hidden="true" />
        </button>
      </div>
    );
  }

  return (
    <div className="ws-assistant">
      <section
        id="fnscope-assistant-panel"
        aria-label="fnscope assistant"
        className="ws-assistant-panel flex flex-col overflow-hidden rounded-lg border border-line-strong bg-surface shadow-2xl"
        onKeyDown={(event) => {
          if (event.key === 'Escape') {
            event.stopPropagation();
            setOpen(false);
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
              <Badge tone="accent">bounded</Badge>
            </div>
            <p className="mt-1 truncate font-mono text-[11.5px] text-muted" title={`${scope.label} \u00b7 ${fn.filePath}:${fn.line}`}>
              {fn.name}() {'\u00b7'} {scope.label}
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
            <IconButton label="Close assistant" size="sm" onClick={() => setOpen(false)}>
              <X className="h-3.5 w-3.5" aria-hidden="true" />
            </IconButton>
          </div>
        </header>

        <div className="flex shrink-0 flex-wrap items-center gap-1 border-b border-line/70 bg-wash/60 px-3 py-1.5">
          <Badge tone="info" title="The selected function source is always included">
            source first
          </Badge>
          <Badge title="Callers are the colours: who reaches this function">
            {fn.calledBy.length} caller{fn.calledBy.length === 1 ? '' : 's'}
          </Badge>
          <Badge>
            {neighbours.filter((entry) => entry.kind === 'callee').length} callee
            {neighbours.filter((entry) => entry.kind === 'callee').length === 1 ? '' : 's'}
          </Badge>
          <Badge>
            {fn.steps.length} step{fn.steps.length === 1 ? '' : 's'}
          </Badge>
        </div>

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
            <div className="rounded-md border border-line bg-bg p-2.5 text-[12px] leading-5 text-muted">
              <div className="mb-1 flex items-center gap-1.5 font-medium text-ink">
                <Sparkles className="h-3.5 w-3.5 text-accent" aria-hidden="true" />
                Ask about {fn.name}()
              </div>
              The assistant sees this function&apos;s source and its immediate callers and
              callees. It can read a neighbour&apos;s source only when you include it below.
            </div>
          ) : null}

          {turns.map((turn, index) =>
            turn.role === 'user' ? (
              <div key={index} className="ml-6 rounded-md border border-accent/25 bg-accent/10 px-2.5 py-2 text-[12.5px] leading-5 text-ink">
                <span className="sr-only">You asked</span>
                <p className="whitespace-pre-wrap">{turn.content}</p>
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

        {turns.length === 0 && configured !== false ? (
          <div className="flex shrink-0 flex-wrap gap-1 border-t border-line/70 px-3 py-2">
            {[
              'Explain this function in plain English.',
              'How does data flow through it?',
              fn.calledBy.length > 0 ? 'Who calls it, and why?' : 'What returns or throws here?',
            ].map((prompt) => (
              <button
                key={prompt}
                type="button"
                disabled={busy}
                onClick={() => void ask(prompt)}
                className="rounded-full border border-line bg-panel px-2 py-1 text-[11.5px] text-muted transition-colors hover:border-line-strong hover:text-ink disabled:opacity-50"
              >
                {prompt}
              </button>
            ))}
          </div>
        ) : null}

        {neighbours.length > 0 && configured !== false ? (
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
              disabled={busy || configured === false}
              placeholder={
                configured === false
                  ? 'Configure a model backend first'
                  : `Ask about ${fn.name}()…`
              }
              aria-label={`Ask about ${fn.name}`}
              className="max-h-28 min-h-[46px] flex-1 resize-y rounded-md border border-line bg-bg px-2 py-1.5 text-[12.5px] leading-5 text-ink placeholder:text-faint focus-visible:border-accent/60 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/30 disabled:opacity-60"
            />
            <button
              type="submit"
              disabled={busy || configured === false || !question.trim()}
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
    </div>
  );
}

import React from 'react';
import ReactMarkdown from 'react-markdown';
import remarkGfm from 'remark-gfm';
import { ArrowUpRight, ChevronDown, ChevronUp, ListChecks, MessageSquare, ShieldAlert, X } from 'lucide-react';
import type { ActionChip } from './actions';
import type { ScopeTask } from './agentEvents';
import type { Turn } from './AssistantProvider';
import { PeekTask } from './LiveOperatorParts';

export interface HudReplySurfaceProps {
  configured: boolean | null;
  hasScope: boolean;
  reply: Turn | null;
  replyText: string;
  chips: ActionChip[];
  error: string | null;
  listening: boolean;
  thread: Turn[];
  threadOpen: boolean;
  tasks: ScopeTask[];
  tasksOpen: boolean;
  onToggleThread: () => void;
  onToggleTasks: () => void;
  onDismiss: () => void;
  onOpenDrawer: () => void;
}

/**
 * HUD reply surface: latest answer, compact thread view, consent/action chips.
 * Kept as a black box so the floating HUD stays under its modularity ceiling.
 */
export function HudReplySurface({
  configured,
  hasScope,
  reply,
  replyText,
  chips,
  error,
  listening,
  thread,
  threadOpen,
  tasks,
  tasksOpen,
  onToggleThread,
  onToggleTasks,
  onDismiss,
  onOpenDrawer,
}: HudReplySurfaceProps) {
  const showThread = Boolean(reply && threadOpen && thread.length > 0);
  const showTasks = Boolean(reply && tasksOpen && tasks.length > 0);
  const doneTasks = tasks.filter((task) => task.status === 'completed').length;
  return (
    <div
      data-live-reply-surface
      className="rounded-xl border border-line/70 bg-surface/90 px-3 py-2.5 text-ink shadow-[0_8px_24px_rgba(0,0,0,0.18)] backdrop-blur"
    >
      {configured === false ? (
        <p className="text-[12px] leading-5 text-ink">
          No AI provider is configured yet. Set the API URL, model and key in the drawer.
        </p>
      ) : null}
      {hasScope ? null : (
        <p role="status" className="text-[12px] leading-5 text-ink">
          No project open. Add or select a project to use the Live Operator.
        </p>
      )}
      {showThread ? (
        <ol
          data-live-thread
          aria-label="Recent conversation"
          className="flex max-h-[240px] flex-col gap-2 overflow-y-auto overscroll-contain pr-1"
        >
          {thread.map((turn) => (
            <li
              key={turn.id}
              data-thread-role={turn.role}
              className={
                turn.role === 'user'
                  ? 'max-w-[88%] self-end rounded-lg border border-line/70 bg-raised/60 px-2.5 py-1.5 text-[12px] leading-[1.5] text-ink'
                  : 'text-[12px] leading-[1.5] text-ink'
              }
            >
              <span className="mb-0.5 block font-mono text-[9.5px] uppercase tracking-[0.08em] text-faint">
                {turn.role === 'user' ? 'You' : 'Operator'}
              </span>
              {turn.role === 'assistant' ? (
                <div
                  data-live-thread-markdown
                  className="assistant-markdown hud-markdown min-w-0 break-words"
                >
                  <ReactMarkdown remarkPlugins={[remarkGfm]}>{turn.content}</ReactMarkdown>
                </div>
              ) : (
                <span className="whitespace-pre-wrap break-words">{turn.content}</span>
              )}
            </li>
          ))}
        </ol>
      ) : replyText ? (
        <div
          aria-live="polite"
          data-live-reply-markdown
          className="assistant-markdown hud-markdown min-w-0 break-words"
        >
          <ReactMarkdown remarkPlugins={[remarkGfm]}>{replyText}</ReactMarkdown>
        </div>
      ) : null}
      {error ? (
        <p role="alert" className="whitespace-pre-wrap text-[12px] leading-5 text-err">
          {error}
        </p>
      ) : null}
      {reply && chips.length ? (
        <ul className="mt-2 space-y-1.5" aria-label="Latest actions">
          {chips.map((chip) => {
            const needsConsent = chip.status === 'confirmation-required';
            return (
              <li
                key={chip.id}
                data-hud-chip={chip.status}
                className={`rounded border px-2 py-1.5 ${
                  needsConsent
                    ? 'border-warn/35 bg-warn/10'
                    : chip.status === 'failed'
                      ? 'border-err/35 bg-err/10'
                      : 'border-line/70 bg-surface/90'
                }`}
              >
                {needsConsent ? (
                  <div className="flex items-start gap-1.5">
                    <ShieldAlert className="mt-0.5 h-3 w-3 shrink-0 text-warn" aria-hidden="true" />
                    <p className="min-w-0 flex-1 text-[12px] leading-[1.5] text-ink">
                      {chip.preview ?? chip.message}
                    </p>
                  </div>
                ) : (
                  <p
                    className={`text-[11.5px] leading-[1.5] ${
                      chip.status === 'failed' ? 'text-err' : 'text-muted'
                    }`}
                  >
                    {chip.message}
                  </p>
                )}
              </li>
            );
          })}
        </ul>
      ) : null}
      {listening ? (
        <p role="status" className="mt-1 text-[11px] text-accent">
          {'Listening\u2026 click the mic to stop'}
        </p>
      ) : null}
      {showTasks ? (
        <div
          id="live-operator-tasks"
          data-live-tasks-dropdown
          className="mt-2 max-h-[200px] overflow-y-auto overscroll-contain rounded-lg border border-line/70 bg-bg/55 p-2"
        >
          <ul aria-label="Live tasks" className="space-y-0.5">
            {tasks.map((task) => (
              <PeekTask key={task.id} task={task} />
            ))}
          </ul>
        </div>
      ) : null}
      {reply ? (
        <div className="mt-2 flex items-center gap-1 border-t border-line/50 pt-1.5">
          {tasks.length > 0 ? (
            <button
              type="button"
              data-live-tasks-toggle
              aria-expanded={tasksOpen}
              aria-controls="live-operator-tasks"
              aria-label={tasksOpen ? 'Hide tasks' : 'Show tasks'}
              title={tasksOpen ? 'Hide tasks' : 'Show tasks'}
              onClick={onToggleTasks}
              className="inline-flex h-6 items-center gap-1.5 rounded-md px-1.5 text-[11px] font-medium text-muted transition-colors hover:bg-raised hover:text-ink focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/40"
            >
              <ListChecks className="h-3 w-3" aria-hidden="true" />
              Tasks {doneTasks}/{tasks.length}
              {tasksOpen ? (
                <ChevronDown className="h-3 w-3 text-faint" aria-hidden="true" />
              ) : (
                <ChevronUp className="h-3 w-3 text-faint" aria-hidden="true" />
              )}
            </button>
          ) : null}
          <button
            type="button"
            data-live-thread-toggle={showThread ? 'open' : 'closed'}
            aria-label={showThread ? 'Show latest reply' : 'Show conversation thread'}
            aria-pressed={showThread}
            title={showThread ? 'Show latest reply' : 'Show conversation thread'}
            onClick={onToggleThread}
            className="inline-flex h-6 items-center gap-1.5 rounded-md px-1.5 text-[11px] font-medium text-muted transition-colors hover:bg-raised hover:text-ink focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/40"
          >
            <MessageSquare className="h-3 w-3" aria-hidden="true" />
            {showThread ? 'Latest reply' : `Thread (${thread.length})`}
          </button>
          <button
            type="button"
            aria-label="Open full assistant"
            title="Open the full assistant"
            onClick={onOpenDrawer}
            className="inline-flex h-6 items-center gap-1 rounded-md px-1.5 text-[11px] font-medium text-muted transition-colors hover:bg-raised hover:text-ink focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/40"
          >
            Full assistant
            <ArrowUpRight className="h-3 w-3" aria-hidden="true" />
          </button>
          <button
            type="button"
            aria-label="Dismiss reply"
            title="Dismiss reply"
            onClick={onDismiss}
            className="ml-auto grid h-6 w-6 place-items-center rounded-md text-faint transition-colors hover:bg-raised hover:text-ink focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/40"
          >
            <X className="h-3.5 w-3.5" aria-hidden="true" />
          </button>
        </div>
      ) : null}
    </div>
  );
}

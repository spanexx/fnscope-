import React from 'react';
import { Plus, X } from 'lucide-react';
import type { TerminalSessionView, TerminalStatus } from '../lib/types';
import type { TerminalTab } from '../state/uiState';

export interface TerminalTabsProps {
  tab: TerminalTab;
  sessions: TerminalSessionView[];
  sessionId: string | null;
  notice: string | null;
  busy?: boolean;
  onSelectCards: () => void;
  onSelectSession: (sessionId: string) => void;
  onCreate: () => void;
  onClose: (sessionId: string) => void;
}

/** One colour per lifecycle state; the dot is decorative, the label is not. */
const STATUS_DOT: Record<TerminalStatus, string> = {
  idle: 'bg-faint',
  running: 'bg-accent animate-pulse',
  awaiting_input: 'bg-warn',
  exited: 'bg-err',
};

const STATUS_LABEL: Record<TerminalStatus, string> = {
  idle: 'idle',
  running: 'running',
  awaiting_input: 'awaiting input',
  exited: 'exited',
};

/** Slim tab strip that shares the terminal header with the resize controls. */
export default function TerminalTabs({
  tab,
  sessions,
  sessionId,
  notice,
  busy = false,
  onSelectCards,
  onSelectSession,
  onCreate,
  onClose,
}: TerminalTabsProps) {
  const cardsActive = tab === 'cards';
  return (
    <div
      className="flex min-w-0 shrink-0 items-center gap-1 overflow-x-auto border-t border-line/70 bg-bg/35 px-2 py-1"
      aria-label="Terminal tabs"
      role="tablist"
    >
      <button
        type="button"
        role="tab"
        aria-selected={cardsActive}
        data-active={cardsActive ? 'true' : 'false'}
        onClick={onSelectCards}
        className={`shrink-0 border px-2 py-0.5 text-[10.5px] font-medium transition-colors focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50 ${
          cardsActive
            ? 'border-line-strong bg-panel text-ink'
            : 'border-transparent text-muted hover:bg-raised hover:text-ink'
        }`}
      >
        Cards
      </button>

      {sessions.map((session) => {
        const selected = tab === 'pty' && session.id === sessionId;
        return (
          <div
            key={session.id}
            data-active={selected ? 'true' : 'false'}
            className={`flex shrink-0 items-center border transition-colors ${
              selected
                ? 'border-line-strong bg-panel text-ink'
                : 'border-transparent text-muted hover:bg-raised hover:text-ink'
            }`}
          >
            <button
              type="button"
              role="tab"
              aria-selected={selected}
              onClick={() => onSelectSession(session.id)}
              title={`${session.title} · ${STATUS_LABEL[session.status]}`}
              className="flex min-w-0 items-center gap-1.5 py-0.5 pl-2 pr-1 text-[10.5px] focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50"
            >
              <span
                className={`h-1.5 w-1.5 shrink-0 rounded-full ${STATUS_DOT[session.status]}`}
                aria-hidden="true"
              />
              <span className="max-w-[9rem] truncate">{session.title}</span>
              <span
                className={`shrink-0 border px-1 py-px font-mono text-[8.5px] uppercase tracking-[0.08em] ${
                  session.owner === 'agent'
                    ? 'border-accent/40 text-accent'
                    : 'border-line text-faint'
                }`}
              >
                {session.owner}
              </span>
            </button>
            <button
              type="button"
              onClick={() => onClose(session.id)}
              title={`Close ${session.title}`}
              aria-label={`Close ${session.title}`}
              className="grid h-5 w-5 shrink-0 place-items-center text-faint transition-colors hover:bg-raised hover:text-err focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50"
            >
              <X className="h-3 w-3" aria-hidden="true" />
            </button>
          </div>
        );
      })}

      <button
        type="button"
        onClick={onCreate}
        disabled={busy}
        title="New terminal tab"
        aria-label="New terminal tab"
        className="grid h-5 w-5 shrink-0 place-items-center text-muted transition-colors hover:bg-raised hover:text-ink disabled:cursor-wait disabled:opacity-50 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50"
      >
        <Plus className="h-3.5 w-3.5" aria-hidden="true" />
      </button>

      {notice ? (
        <span
          role="alert"
          title={notice}
          className="ml-1 min-w-0 truncate font-mono text-[10px] text-warn"
        >
          {notice}
        </span>
      ) : null}
    </div>
  );
}

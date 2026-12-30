import React from 'react';
import { Plus, X } from 'lucide-react';
import type { TerminalSessionView, TerminalStatus } from '../types/index';
import type { TerminalTab } from '../state/uiState';
import { CARDS_TAB_KEY, nextTabIndex, panelDomId, tabDomId } from './tabs';

export interface TerminalTabsProps {
  tab: TerminalTab;
  sessions: TerminalSessionView[];
  sessionId: string | null;
  notice: string | null;
  busy?: boolean;
  onSelectCards: () => void;
  /** `focusOnActivate` is true only for a direct tab click, never keyboard roving. */
  onSelectSession: (sessionId: string, focusOnActivate: boolean) => void;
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

/** Compact native-style tab strip; Cards stays available as a command runner. */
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
  const keys = [CARDS_TAB_KEY, ...sessions.map((session) => session.id)];
  const selectedKey = cardsActive
    ? CARDS_TAB_KEY
    : sessionId && sessions.some((session) => session.id === sessionId)
      ? sessionId
      : CARDS_TAB_KEY;
  const selectedIndex = Math.max(0, keys.indexOf(selectedKey));

  const selectKey = (key: string) => {
    if (key === CARDS_TAB_KEY) onSelectCards();
    // Roving keyboard navigation keeps focus on the tab, not inside xterm.
    else onSelectSession(key, false);
  };

  /** Roving tabindex: arrows move focus and selection, Home/End jump. */
  const onTabKeyDown = (event: React.KeyboardEvent<HTMLButtonElement>) => {
    if (
      (event.key === 'Delete' || event.key === 'Backspace') &&
      selectedKey !== CARDS_TAB_KEY
    ) {
      // The close control is not in the tab order; Delete closes the focused tab.
      event.preventDefault();
      onClose(selectedKey);
      return;
    }
    const next = nextTabIndex(selectedIndex, keys.length, event.key);
    if (next === null) return;
    event.preventDefault();
    const key = keys[next];
    selectKey(key);
    document.getElementById(tabDomId(key))?.focus();
  };

  return (
    <div className="flex min-w-0 flex-1 items-center gap-1">
      <div
        role="tablist"
        aria-label="Terminal tabs"
        aria-orientation="horizontal"
        className="flex min-w-0 items-center gap-1 overflow-x-auto"
      >
        <button
          type="button"
          role="tab"
          id={tabDomId(CARDS_TAB_KEY)}
          aria-controls={panelDomId(CARDS_TAB_KEY)}
          aria-selected={cardsActive}
          tabIndex={selectedKey === CARDS_TAB_KEY ? 0 : -1}
          data-active={cardsActive ? 'true' : 'false'}
          onClick={onSelectCards}
          onKeyDown={onTabKeyDown}
          title="One-shot command runner with formatted output"
          className={`shrink-0 border px-1.5 py-0.5 text-[10.5px] font-medium transition-colors focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50 ${
            cardsActive
              ? 'border-line-strong bg-panel text-ink'
              : 'border-transparent text-muted hover:bg-raised hover:text-ink'
          }`}
        >
          Commands
        </button>

        {sessions.map((session) => {
          const selected = tab === 'pty' && session.id === sessionId;
          const statusLabel = STATUS_LABEL[session.status];
          return (
            // A presentational row keeps Close beside its tab; only the tab
            // button takes the roving tab stop inside the tablist.
            <div
              key={session.id}
              role="presentation"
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
                id={tabDomId(session.id)}
                aria-controls={panelDomId(session.id)}
                aria-selected={selected}
                aria-label={`${session.title}, ${session.owner} session, ${statusLabel}`}
                aria-keyshortcuts="Delete"
                tabIndex={selected ? 0 : -1}
                onClick={() => onSelectSession(session.id, true)}
                onKeyDown={onTabKeyDown}
                title={`${session.title} · ${statusLabel}`}
                className="flex min-w-0 items-center gap-1.5 py-0.5 pl-1.5 pr-1 text-[10.5px] focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50"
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
                  aria-hidden="true"
                >
                  {session.owner}
                </span>
                <span className="sr-only">Status: {statusLabel}</span>
              </button>
              <button
                type="button"
                onClick={() => onClose(session.id)}
                title={`Close ${session.title}`}
                aria-label={`Close ${session.title}`}
                tabIndex={-1}
                className="grid h-5 w-5 shrink-0 place-items-center text-faint transition-colors hover:bg-raised hover:text-err focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50"
              >
                <X className="h-3 w-3" aria-hidden="true" />
              </button>
            </div>
          );
        })}
      </div>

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

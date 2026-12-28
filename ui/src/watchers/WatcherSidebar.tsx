import { Clock3, Loader2, Plus, ShieldAlert } from 'lucide-react';
import Button from '../components/Button';
import type { WatcherProfileView, WatcherScopeView } from './types';
import { countdownClock, watcherModeLabel, watcherStopLabel } from './rules';

/** Saved watcher profile rail with project enablement and countdown status. */
export default function WatcherSidebar({
  profiles,
  scopeRows,
  selectedId,
  creating,
  loading,
  busy,
  onSelect,
  onNew,
}: {
  profiles: WatcherProfileView[];
  scopeRows: WatcherScopeView[];
  selectedId: string | null;
  creating: boolean;
  loading: boolean;
  busy: string | null;
  onSelect: (profile: WatcherProfileView) => void;
  onNew: () => void;
}) {
  return (
        <aside
          className="flex max-h-[35%] w-full shrink-0 flex-col border-b border-line bg-bg/40 md:max-h-none md:w-[270px] md:border-b-0 md:border-r"
          data-watcher-sidebar
        >
          <div className="flex shrink-0 items-center justify-between gap-2 border-b border-line/70 px-3 py-2.5">
            <div className="min-w-0">
              <h4 className="text-[12px] font-semibold uppercase tracking-[0.08em] text-muted">
                Profiles
              </h4>
              <p className="mt-0.5 font-mono text-[10px] text-faint">
                {profiles.length} saved
              </p>
            </div>
            <Button
              type="button"
              variant="secondary"
              size="sm"
              disabled={loading || busy !== null}
              onClick={onNew}
              data-watcher-new
            >
              <Plus className="h-3.5 w-3.5" aria-hidden="true" />
              New watcher
            </Button>
          </div>
          <div className="min-h-0 flex-1 overflow-y-auto p-2">
            {loading ? (
              <p className="flex items-center gap-2 px-2 py-3 text-[12px] text-muted">
                <Loader2 className="h-3.5 w-3.5 animate-spin text-accent" aria-hidden="true" />
                Reading watchers…
              </p>
            ) : profiles.length ? (
              <ul className="space-y-1">
                {profiles.map((profile) => {
                  const row = scopeRows.find((entry) => entry.profile.id === profile.id);
                  const rowEnabled = row ? row.enabled : profile.enabled;
                  const active = !creating && selectedId === profile.id;
                  return (
                    <li key={profile.id}>
                      <button
                        type="button"
                        onClick={() => onSelect(profile)}
                        disabled={busy !== null}
                        aria-current={active ? 'true' : undefined}
                        data-watcher-row={profile.id}
                        className={`flex w-full min-w-0 items-start gap-2 rounded-md px-2.5 py-2 text-left transition-colors focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50 disabled:opacity-50 ${
                          active
                            ? 'bg-accent/10 text-ink'
                            : 'text-muted hover:bg-raised hover:text-ink'
                        }`}
                      >
                        <span
                          className={`mt-1.5 h-1.5 w-1.5 shrink-0 rounded-full ${
                            rowEnabled ? 'bg-ok' : 'bg-line-strong'
                          }`}
                          aria-hidden="true"
                        />
                        <span className="min-w-0 flex-1">
                          <span className="flex min-w-0 flex-wrap items-center gap-1.5">
                            <span className="truncate text-[12.5px] font-medium text-ink">
                              {profile.name}
                            </span>
                            <span className="rounded border border-line bg-raised px-1.5 py-px text-[10px] text-muted">
                              {watcherModeLabel(profile.mode)}
                            </span>
                          </span>
                          <span className="mt-0.5 block truncate text-[11px] text-muted">
                            {rowEnabled ? 'On' : 'Off'}
                            {row?.countdown
                              ? ` · ${countdownClock(row.countdown.remainingSeconds)}`
                              : row?.stop
                                ? ` · ${watcherStopLabel(row.stop.reason)}`
                                : row?.lastFinding
                                  ? ` · ${row.lastFinding}`
                                  : ''}
                          </span>
                        </span>
                        {row?.countdown?.state === 'running' ? (
                          <Clock3
                            className="mt-0.5 h-3 w-3 shrink-0 text-accent"
                            aria-hidden="true"
                          />
                        ) : row?.stop ? (
                          <ShieldAlert
                            className="mt-0.5 h-3 w-3 shrink-0 text-warn"
                            aria-hidden="true"
                          />
                        ) : null}
                      </button>
                    </li>
                  );
                })}
              </ul>
            ) : (
              <div className="px-2 py-3 text-[12px] leading-5 text-muted">
                No watcher profiles yet. Create one to audit this project without write
                access.
              </div>
            )}
          </div>
        </aside>
  );
}

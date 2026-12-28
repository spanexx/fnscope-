import { useMemo, useState } from 'react';
import { ChevronDown, ChevronUp, Lock } from 'lucide-react';
import { AI_HELPER, AI_LABEL } from '../ai/settingsUi';
import {
  MUTATING_WATCHER_TOOLS,
  READ_ONLY_WATCHER_TOOLS,
  countAllowedWatcherTools,
  toggleWatcherNamespace,
  toggleWatcherTool,
  watcherNamespaceAllowed,
  watcherToolGroups,
} from './rules';

/** Read-only tool allowlist selector; mutating watcher tools stay permanently locked. */
export default function WatcherToolsField({
  allowedTools,
  busy,
  onChange,
}: {
  allowedTools: string[];
  busy: string | null;
  onChange: (allowedTools: string[]) => void;
}) {
  const [showTools, setShowTools] = useState(false);
  const allowedCount = countAllowedWatcherTools(allowedTools);
  const toolGroups = useMemo(() => watcherToolGroups(READ_ONLY_WATCHER_TOOLS), []);
  return (
    <div className="mt-4 border-t border-line/70 pt-3.5">
      <div className="flex flex-wrap items-start justify-between gap-2">
        <div>
          <h5 className="text-[13px] font-medium text-ink">Allowed read tools</h5>
          <p className={`mt-0.5 flex items-center gap-1.5 ${AI_HELPER}`}>
            <Lock className="h-3 w-3 shrink-0" aria-hidden="true" />
            <span>
              {allowedCount} tool{allowedCount === 1 ? '' : 's'} allowed · write access is
              strictly blocked
            </span>
          </p>
        </div>
        <button
          type="button"
          aria-expanded={showTools}
          onClick={() => setShowTools((value) => !value)}
          className="inline-flex items-center gap-1 rounded-md px-2 py-1 text-[11.5px] font-medium text-muted transition-colors hover:bg-raised hover:text-ink focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50"
        >
          Customize tools
          {showTools ? (
            <ChevronUp className="h-3.5 w-3.5" aria-hidden="true" />
          ) : (
            <ChevronDown className="h-3.5 w-3.5" aria-hidden="true" />
          )}
        </button>
      </div>

      <div className="mt-2 flex flex-wrap gap-1.5">
        {toolGroups.map((group) => {
          const allOn = watcherNamespaceAllowed(allowedTools, group.namespace);
          const partial =
            !allOn && group.tools.some((tool) => allowedTools.includes(tool));
          return (
            <button
              key={group.namespace}
              type="button"
              aria-pressed={allOn}
              disabled={busy !== null}
              onClick={() =>
                onChange(toggleWatcherNamespace(allowedTools, group.namespace))
              }
              title={`Toggle all ${group.namespace} read tools`}
              className={`inline-flex items-center gap-1.5 rounded-full border px-2.5 py-1 font-mono text-[11px] transition-colors focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50 disabled:opacity-40 ${
                allOn
                  ? 'border-accent/50 bg-accent/15 text-ink'
                  : partial
                    ? 'border-warn/40 bg-warn/10 text-ink'
                    : 'border-line bg-transparent text-muted hover:border-line-strong hover:text-ink'
              }`}
            >
              <span
                className={`h-1.5 w-1.5 shrink-0 rounded-full ${
                  allOn ? 'bg-accent' : partial ? 'bg-warn' : 'bg-line-strong'
                }`}
                aria-hidden="true"
              />
              <span>{group.label}</span>
              <span className="text-faint">{group.count}</span>
            </button>
          );
        })}
      </div>

      {showTools ? (
        <div className="mt-2.5 rounded-md border border-line bg-bg/40 p-2.5">
          <div className="grid grid-cols-2 gap-x-3 gap-y-1 sm:grid-cols-3">
            {READ_ONLY_WATCHER_TOOLS.map((tool) => (
              <label
                key={tool}
                className="flex min-w-0 cursor-pointer items-center gap-1.5 rounded px-1 py-0.5 text-[11px] text-muted hover:bg-raised/60"
              >
                <input
                  type="checkbox"
                  className="h-3 w-3 shrink-0 accent-accent"
                  checked={allowedTools.includes(tool)}
                  onChange={() =>
                    onChange(toggleWatcherTool(allowedTools, tool))
                  }
                />
                <span className="min-w-0 truncate font-mono" title={tool}>
                  {tool}
                </span>
              </label>
            ))}
            {MUTATING_WATCHER_TOOLS.map((tool) => (
              <label
                key={tool}
                data-watcher-locked-tool={tool}
                title={`${tool} · locked: watchers are read-only`}
                className="flex min-w-0 cursor-not-allowed items-center gap-1.5 rounded px-1 py-0.5 text-[11px] text-faint"
              >
                <input
                  type="checkbox"
                  className="h-3 w-3 shrink-0 accent-accent"
                  checked={false}
                  disabled
                  onChange={() => undefined}
                />
                <Lock className="h-2.5 w-2.5 shrink-0" aria-hidden="true" />
                <span className="min-w-0 truncate font-mono" title={tool}>
                  {tool}
                </span>
              </label>
            ))}
          </div>
          <p className="mt-2 flex items-center gap-1.5 border-t border-line/60 pt-2 text-[10.5px] text-faint">
            <Lock className="h-2.5 w-2.5 shrink-0" aria-hidden="true" />
            {MUTATING_WATCHER_TOOLS.length} mutating tools stay locked; watchers are read-only.
          </p>
        </div>
      ) : null}
    </div>
  );
}

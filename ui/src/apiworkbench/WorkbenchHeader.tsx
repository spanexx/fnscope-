import React, { useEffect } from 'react';
import { ChevronDown, KeyRound, Link2, Moon, Sun, Waypoints, X } from 'lucide-react';
import OperatorMark from '../components/OperatorMark';
import { useTheme } from '../components/ThemeProvider';
import { API_WORKSPACE } from '../state/panelRecovery';
import { LIVE_OPERATOR_TOGGLE_EVENT } from '../state/shortcutEvents';
import {
  LIVE_OPERATOR_SHORTCUT,
  THEME_SHORTCUT,
  shortcutLabel,
  shortcutTitle,
} from '../state/shortcuts';
import { IconAction } from './ui';
import type { WorkbenchTab } from './WorkbenchTabs';

export type { WorkbenchTab };

interface Props {
  scopeLabel: string;
  baseUrl: string;
  onBaseUrl: (value: string) => void;
  authLabel: string;
  onOpenAuth: () => void;
  liveOperatorOn: boolean;
  onToggleLiveOperator: () => void;
  onClose: () => void;
  running?: boolean;
}

function targetLabel(baseUrl: string): string {
  try {
    const url = new URL(baseUrl);
    return `${url.hostname}${url.port ? `:${url.port}` : ''}`;
  } catch {
    return baseUrl || 'no target';
  }
}

/** Single-row plan header: brand and scope, live target pill, then quiet icon actions. */
export default function WorkbenchHeader({
  scopeLabel, baseUrl, onBaseUrl, authLabel, onOpenAuth, liveOperatorOn, onToggleLiveOperator, onClose, running = false,
}: Props) {
  const { theme, toggleTheme } = useTheme();
  const nextTheme = theme === 'paper' ? 'Graphite' : 'Paper';
  const themeTitle = shortcutTitle(`Switch to ${nextTheme} palette`, THEME_SHORTCUT);
  useEffect(() => {
    // The API workspace is outside WorkspaceApp; its detached window handles
    // the Live Operator shortcut locally (the overlay is handled by App).
    if (!API_WORKSPACE) return undefined;
    const onToggle = () => onToggleLiveOperator();
    window.addEventListener(LIVE_OPERATOR_TOGGLE_EVENT, onToggle);
    return () => window.removeEventListener(LIVE_OPERATOR_TOGGLE_EVENT, onToggle);
  }, [onToggleLiveOperator]);
  return (
    <header className="api-topbar flex shrink-0 items-center gap-3 px-4">
      {API_WORKSPACE ? null : (
        <div className="flex min-w-0 items-center gap-2.5" data-workbench-brand>
          <span className="api-logo">
            <Waypoints className="h-[15px] w-[15px]" aria-hidden="true" />
          </span>
          <span className="font-serif text-[17px] font-semibold tracking-[-0.01em] text-ink">fnscope</span>
          <span className="api-scope" title="Active scope">
            {scopeLabel}
            <ChevronDown className="api-scope-chevron h-3 w-3" aria-hidden="true" />
          </span>
        </div>
      )}
      <div className="pointer-events-none absolute left-1/2 hidden -translate-x-1/2 items-center md:flex">
        <span className="api-target">
          <span className="api-target-dot" aria-hidden="true" />
          {running ? 'API running' : 'API target'} · {targetLabel(baseUrl)}
        </span>
      </div>
      <div className="ml-auto flex items-center gap-1">
        <label className="api-url-pill hidden lg:inline-flex">
          <Link2 className="h-3 w-3 shrink-0" aria-hidden="true" />
          <input
            className="w-[176px] bg-transparent font-mono text-[11px] text-ink outline-none placeholder:text-faint"
            value={baseUrl}
            onChange={(event) => onBaseUrl(event.target.value)}
            placeholder="http://127.0.0.1:3000"
            aria-label="Base URL"
            data-base-url
          />
        </label>
        <IconAction
          label={`Auth profiles${authLabel ? ` · ${authLabel}` : ''}`}
          title={`Auth profiles · ${authLabel || 'none'}`}
          onClick={onOpenAuth}
          variant="bare"
          {...(authLabel ? { 'data-badge': 'true' } : {})}
          data-open-auth
        >
          <KeyRound className="h-[15px] w-[15px]" aria-hidden="true" />
        </IconAction>
        <IconAction
          label={`Live Operator (${shortcutLabel(LIVE_OPERATOR_SHORTCUT)})`}
          title={
            liveOperatorOn
              ? shortcutTitle('Live Operator is on', LIVE_OPERATOR_SHORTCUT)
              : shortcutTitle('Show Live Operator', LIVE_OPERATOR_SHORTCUT)
          }
          onClick={onToggleLiveOperator}
          variant="bare"
          className={liveOperatorOn ? 'on' : ''}
          aria-pressed={liveOperatorOn}
          data-live-operator-toggle
        >
          <OperatorMark size={15} />
        </IconAction>
        <IconAction label={themeTitle} title={themeTitle} onClick={toggleTheme} variant="bare">
          {theme === 'paper' ? <Moon className="h-[15px] w-[15px]" aria-hidden="true" /> : <Sun className="h-[15px] w-[15px]" aria-hidden="true" />}
        </IconAction>
        {API_WORKSPACE ? null : (
          <IconAction label="Close API workbench" onClick={onClose} variant="bare" data-close-workbench>
            <X className="h-4 w-4" aria-hidden="true" />
          </IconAction>
        )}
      </div>
    </header>
  );
}

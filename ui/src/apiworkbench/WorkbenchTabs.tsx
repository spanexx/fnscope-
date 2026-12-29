import React from 'react';
import { Gauge, History as HistoryIcon, PlayCircle, Route } from 'lucide-react';

export type WorkbenchTab = 'endpoints' | 'scenarios' | 'load' | 'history';

const TABS: Array<{ id: WorkbenchTab; label: string; Icon: typeof Route }> = [
  { id: 'endpoints', label: 'Endpoints', Icon: Route },
  { id: 'scenarios', label: 'Scenarios', Icon: PlayCircle },
  { id: 'load', label: 'Load', Icon: Gauge },
  { id: 'history', label: 'History', Icon: HistoryIcon },
];

interface Props {
  tab: WorkbenchTab;
  onTab: (tab: WorkbenchTab) => void;
}

/** Icon-first workbench switcher sitting at the top of the left rail, as in the plan. */
export default function WorkbenchTabs({ tab, onTab }: Props) {
  return (
    <nav className="api-tabs shrink-0" aria-label="API workbench tabs">
      {TABS.map(({ id, label, Icon }) => (
        <button
          key={id}
          type="button"
          onClick={() => onTab(id)}
          aria-label={label}
          title={label}
          aria-current={tab === id ? 'page' : undefined}
          data-api-tab={id}
          data-active={tab === id ? 'true' : 'false'}
          className="api-tab"
        >
          <Icon className="h-4 w-4" aria-hidden="true" />
        </button>
      ))}
    </nav>
  );
}

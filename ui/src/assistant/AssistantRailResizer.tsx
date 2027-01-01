import React from 'react';
import ResizableSeparator from '../components/ResizableSeparator';
import {
  useResizableWidth,
  type ResizableWidthHandlers,
} from '../components/useResizableWidth';

export const ASSISTANT_RAIL_DEFAULT_WIDTH = 236;
export const ASSISTANT_RAIL_MIN_WIDTH = 200;
export const ASSISTANT_RAIL_MAX_WIDTH = 420;
const ASSISTANT_RAIL_VIEWPORT_RESERVE = 280;
const ASSISTANT_RAIL_STORAGE_KEY = 'fnscope.assistantSideRailWidth';

/** Persisted width state for the wide assistant's left side rail. */
export function useAssistantRailWidth(): {
  width: number;
  handlers: ResizableWidthHandlers;
  reset: () => void;
} {
  return useResizableWidth({
    defaultWidth: ASSISTANT_RAIL_DEFAULT_WIDTH,
    min: ASSISTANT_RAIL_MIN_WIDTH,
    max: ASSISTANT_RAIL_MAX_WIDTH,
    reserve: ASSISTANT_RAIL_VIEWPORT_RESERVE,
    storageKey: ASSISTANT_RAIL_STORAGE_KEY,
  });
}

interface AssistantRailResizerProps {
  width: number;
  handlers: ResizableWidthHandlers;
}

/** Right-edge drag handle that widens the assistant side rail. */
export default function AssistantRailResizer({
  width,
  handlers,
}: AssistantRailResizerProps) {
  return (
    <ResizableSeparator
      {...handlers}
      label="Resize assistant side rail"
      value={width}
      min={ASSISTANT_RAIL_MIN_WIDTH}
      max={ASSISTANT_RAIL_MAX_WIDTH}
      dataAttributes={{ 'data-assistant-rail-resizer': 'true' }}
    />
  );
}

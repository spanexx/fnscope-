import { useMemo } from 'react';
import { useAssistant } from './AssistantProvider';
import TasksSticker from './TasksSticker';
import { latestTasks } from './scopes';

/**
 * Mounts the tasks sticker outside the assistant drawer so it survives the
 * panel being closed; the drawer only decides where it docks.
 */
export default function TasksStickerDock({
  panelOpen,
  panelWidth,
  inline = false,
}: {
  panelOpen: boolean;
  panelWidth: number;
  /** Render inside a floating or pop-out assistant panel. */
  inline?: boolean;
}) {
  const { turns } = useAssistant();
  const tasks = useMemo(() => latestTasks(turns), [turns]);
  return (
    <TasksSticker
      tasks={tasks}
      panelOpen={panelOpen}
      panelWidth={panelWidth}
      inline={inline}
    />
  );
}

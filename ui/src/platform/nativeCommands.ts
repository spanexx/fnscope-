import type { ViewId } from '../types/index';
import {
  API_WORKSPACE_TOGGLE_EVENT,
  LIVE_OPERATOR_TOGGLE_EVENT,
  SOURCE_CONTROL_TOGGLE_EVENT,
  THEME_TOGGLE_EVENT,
  WORKSPACE_OPEN_EVENT,
} from '../state/shortcutEvents';

/** Real frontend commands the native OS menu may emit (mirrors Rust menu ids). */
export const NATIVE_MENU_COMMAND_IDS = [
  'new-project',
  'open-folder',
  'open-file',
  'save-file',
  'save-file-as',
  'new-file',
  'new-folder',
  'rename-active-file',
  'delete-active-file',
  'search-project',
  'search-repository',
  'quote-selection',
  'view-story',
  'view-map',
  'view-split',
  'view-raw',
  'view-node',
  'toggle-explorer',
  'toggle-terminal',
  'toggle-assistant',
  'toggle-source-control',
  'toggle-live-operator',
  'open-api-workspace',
  'open-workspace',
  'toggle-theme',
  'keyboard-shortcuts',
] as const;

export type NativeMenuCommand = (typeof NATIVE_MENU_COMMAND_IDS)[number];

export type NativeMenuAction =
  | { type: 'project-new' }
  | { type: 'project-open-folder' }
  | { type: 'project-open-file' }
  | { type: 'explorer-new'; kind: 'file' | 'folder' }
  | { type: 'editor'; command: 'save' | 'save-as' | 'quote' }
  | { type: 'explorer-rename' }
  | { type: 'explorer-delete' }
  | { type: 'search-project' }
  | { type: 'repo-search' }
  | { type: 'view'; view: ViewId }
  | { type: 'toggle-explorer' }
  | { type: 'toggle-terminal' }
  | { type: 'toggle-assistant' }
  | { type: 'toggle-source-control' }
  | { type: 'toggle-live-operator' }
  | { type: 'open-api-workspace' }
  | { type: 'open-workspace' }
  | { type: 'toggle-theme' }
  | { type: 'shortcuts' };

/** Callbacks from the mounted App; every native command reaches a real action. */
export interface NativeMenuActions {
  newProject: () => void;
  openFolder: () => void;
  openFile: () => void;
  newFile: () => void;
  newFolder: () => void;
  searchProject: () => void;
  renameActiveFile: () => void;
  deleteActiveFile: () => void;
  onChangeView: (view: ViewId) => void;
  toggleExplorer: () => void;
  toggleTerminal: () => void;
  toggleAssistant: () => void;
}

export type EventDispatcher = (name: string, detail?: string) => void;

/** Dispatches one existing App custom event; no native APIs or placeholders. */
function emitWindowEvent(name: string, detail?: string): void {
  if (typeof window === 'undefined') return;
  window.dispatchEvent(
    detail === undefined ? new CustomEvent(name) : new CustomEvent(name, { detail })
  );
}

/** Pure command-to-action table shared with tests. */
export function nativeMenuAction(command: string): NativeMenuAction | null {
  switch (command) {
    case 'new-project':
      return { type: 'project-new' };
    case 'open-folder':
      return { type: 'project-open-folder' };
    case 'open-file':
      return { type: 'project-open-file' };
    case 'save-file':
      return { type: 'editor', command: 'save' };
    case 'save-file-as':
      return { type: 'editor', command: 'save-as' };
    case 'quote-selection':
      return { type: 'editor', command: 'quote' };
    case 'new-file':
      return { type: 'explorer-new', kind: 'file' };
    case 'new-folder':
      return { type: 'explorer-new', kind: 'folder' };
    case 'rename-active-file':
      return { type: 'explorer-rename' };
    case 'delete-active-file':
      return { type: 'explorer-delete' };
    case 'search-project':
      return { type: 'search-project' };
    case 'search-repository':
      return { type: 'repo-search' };
    case 'view-story':
      return { type: 'view', view: 'story' };
    case 'view-map':
      return { type: 'view', view: 'map' };
    case 'view-split':
      return { type: 'view', view: 'split' };
    case 'view-raw':
      return { type: 'view', view: 'raw' };
    case 'view-node':
      return { type: 'view', view: 'node' };
    case 'toggle-explorer':
      return { type: 'toggle-explorer' };
    case 'toggle-terminal':
      return { type: 'toggle-terminal' };
    case 'toggle-assistant':
      return { type: 'toggle-assistant' };
    case 'toggle-source-control':
      return { type: 'toggle-source-control' };
    case 'toggle-live-operator':
      return { type: 'toggle-live-operator' };
    case 'open-api-workspace':
      return { type: 'open-api-workspace' };
    case 'open-workspace':
      return { type: 'open-workspace' };
    case 'toggle-theme':
      return { type: 'toggle-theme' };
    case 'keyboard-shortcuts':
      return { type: 'shortcuts' };
    default:
      return null;
  }
}

/** Executes one native menu command against real App actions and existing events. */
export function runNativeMenuCommand(
  command: string,
  actions: NativeMenuActions,
  dispatch: EventDispatcher = emitWindowEvent
): boolean {
  const action = nativeMenuAction(command);
  if (!action) return false;
  switch (action.type) {
    case 'project-new':
      actions.newProject();
      break;
    case 'project-open-folder':
      actions.openFolder();
      break;
    case 'project-open-file':
      actions.openFile();
      break;
    case 'explorer-new':
      if (action.kind === 'file') actions.newFile();
      else actions.newFolder();
      break;
    case 'editor':
      dispatch('fnscope:editor-menu', action.command);
      break;
    case 'explorer-rename':
      actions.renameActiveFile();
      break;
    case 'explorer-delete':
      actions.deleteActiveFile();
      break;
    case 'search-project':
      actions.searchProject();
      break;
    case 'repo-search':
      dispatch('fnscope:open-repo-search');
      break;
    case 'view':
      actions.onChangeView(action.view);
      break;
    case 'toggle-explorer':
      actions.toggleExplorer();
      break;
    case 'toggle-terminal':
      actions.toggleTerminal();
      break;
    case 'toggle-assistant':
      actions.toggleAssistant();
      break;
    case 'toggle-source-control':
      dispatch(SOURCE_CONTROL_TOGGLE_EVENT);
      break;
    case 'toggle-live-operator':
      dispatch(LIVE_OPERATOR_TOGGLE_EVENT);
      break;
    case 'open-api-workspace':
      dispatch(API_WORKSPACE_TOGGLE_EVENT);
      break;
    case 'open-workspace':
      dispatch(WORKSPACE_OPEN_EVENT);
      break;
    case 'toggle-theme':
      dispatch(THEME_TOGGLE_EVENT);
      break;
    case 'shortcuts':
      dispatch('fnscope:open-shortcuts');
      break;
  }
  return true;
}

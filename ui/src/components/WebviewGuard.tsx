import { useEffect } from 'react';
import { installWebviewShortcutGuard } from '../state/webviewGuards';

/** Suppresses browser chrome shortcuts inside fnscope's standalone windows. */
export default function WebviewGuard() {
  useEffect(() => installWebviewShortcutGuard({ blockContextMenu: true }), []);
  return null;
}

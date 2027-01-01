/** Desktop/browser "Save As..." helper used by Ctrl+Shift+S and the File menu. */
import { desktopInvoke, isDesktopShell } from '../platform/desktop';

export interface SaveFilePickerWindow extends Window {
  showSaveFilePicker?: (options?: { suggestedName?: string }) => Promise<{
    createWritable: () => Promise<{ write: (data: string) => Promise<void>; close: () => Promise<void> }>;
  }>;
}

/** Opens the native save picker when available, otherwise downloads the text. */
export async function saveTextFileAs(
  suggestedName: string,
  text: string
): Promise<'saved' | 'downloaded' | 'cancelled'> {
  if (isDesktopShell()) {
    const saved = await desktopInvoke<string | null>('save_file_as', {
      suggestedName,
      content: text,
    });
    return saved ? 'saved' : 'cancelled';
  }
  const picker = (window as SaveFilePickerWindow).showSaveFilePicker;
  if (typeof picker === 'function') {
    try {
      const handle = await picker({ suggestedName });
      const writable = await handle.createWritable();
      await writable.write(text);
      await writable.close();
      return 'saved';
    } catch (caught) {
      if ((caught as { name?: string } | null)?.name === 'AbortError') return 'cancelled';
    }
  }
  const blob = new Blob([text], { type: 'text/plain;charset=utf-8' });
  const url = URL.createObjectURL(blob);
  const anchor = document.createElement('a');
  anchor.href = url;
  anchor.download = suggestedName;
  anchor.click();
  window.setTimeout(() => URL.revokeObjectURL(url), 1000);
  return 'downloaded';
}

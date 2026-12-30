/** Content-based language hints for extensionless files created from the explorer. */
import { languageForPath } from '../graph/graph';
import { normalizeManagedPath } from './fileManagement';

export interface LanguageSuggestion {
  extension: string;
  label: string;
  path: string;
}

function hasKnownExtension(path: string): boolean {
  const name = normalizeManagedPath(path).split('/').pop() || '';
  if (name.startsWith('.')) return name.includes('.', 1);
  return name.includes('.');
}

/** Suggests a source extension when an extensionless/unknown file looks like code. */
export function detectLanguageSuggestion(
  path: string,
  content: string
): LanguageSuggestion | null {
  if (!content.trim() || hasKnownExtension(path)) return null;
  if (languageForPath(path) !== 'Other') return null;
  let extension = '';
  let label = '';
  if (
    /(^|\n)\s*(export\s+)?(interface|type)\s+\w+/.test(content) ||
    /\b[:][ \t\r\n]*(string|number|boolean|unknown|any|void)\b/.test(content) ||
    /\bimport\s+type\b/.test(content)
  ) {
    extension = '.ts';
    label = 'TypeScript';
  } else if (
    /(^|\n)\s*(def\s+\w+\s*\(|class\s+\w+.*:|from\s+\w+\s+import\b|import\s+\w+)/.test(content)
  ) {
    extension = '.py';
    label = 'Python';
  } else if (
    /(^|\n)\s*(const|let|var)\s+\w+\s*=/.test(content) ||
    /(^|\n)\s*(export\s+)?(async\s+)?function\s+\w+\s*\(/.test(content)
  ) {
    extension = '.js';
    label = 'JavaScript';
  } else if (/(^|\n)\s*(pub\s+)?fn\s+\w+\s*\(/.test(content) || /(^|\n)\s*use\s+\w+::/.test(content)) {
    extension = '.rs';
    label = 'Rust';
  }
  if (!extension) return null;
  return {
    extension,
    label,
    path: `${normalizeManagedPath(path)}${extension}`,
  };
}

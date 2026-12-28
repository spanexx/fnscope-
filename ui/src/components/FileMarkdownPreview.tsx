import React from 'react';
import ReactMarkdown from 'react-markdown';
import remarkGfm from 'remark-gfm';

interface FileMarkdownPreviewProps {
  path: string;
  markdown: string;
}

/** Inline rendered Markdown for the illustrated preview side of the file editor. */
export default function FileMarkdownPreview({ path, markdown }: FileMarkdownPreviewProps) {
  return (
    <div
      className="assistant-markdown h-full overflow-auto px-4 py-3 text-[14px] leading-6"
      data-file-markdown-preview={path}
      role="region"
      aria-label={`${path} Markdown preview`}
      tabIndex={0}
    >
      {markdown.trim() ? (
        <ReactMarkdown remarkPlugins={[remarkGfm]}>{markdown}</ReactMarkdown>
      ) : (
        <p className="text-[13px] leading-5 text-faint">Nothing to preview yet.</p>
      )}
    </div>
  );
}

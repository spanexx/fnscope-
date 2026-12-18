import React from 'react';
import ReactMarkdown from 'react-markdown';
import remarkGfm from 'remark-gfm';
import { FileText } from 'lucide-react';
import AppModal from './AppModal';

interface MarkdownPreviewModalProps {
  open: boolean;
  title: string;
  subtitle?: React.ReactNode;
  /** Markdown source rendered in the preview body. */
  markdown: string;
  onClose: () => void;
  footer?: React.ReactNode;
  /** Extra details shown below the rendered Markdown (for example constraints or history). */
  children?: React.ReactNode;
  emptyText?: string;
}

/**
 * One shared Markdown preview modal for goals, skills and any future document
 * surface. Callers supply the title, source and optional footer actions.
 */
export default function MarkdownPreviewModal({
  open,
  title,
  subtitle,
  markdown,
  onClose,
  footer,
  children,
  emptyText = 'Nothing to preview yet.',
}: MarkdownPreviewModalProps) {
  return (
    <AppModal
      open={open}
      onClose={onClose}
      eyebrow="Markdown preview"
      title={title}
      subtitle={subtitle}
      icon={<FileText className="h-5 w-5" aria-hidden="true" />}
      footer={footer}
      maxWidthClass="max-w-[780px]"
    >
      {markdown.trim() ? (
        <div className="assistant-markdown text-[14px] leading-6">
          <ReactMarkdown remarkPlugins={[remarkGfm]}>{markdown}</ReactMarkdown>
        </div>
      ) : (
        <p className="text-[13px] leading-5 text-muted">{emptyText}</p>
      )}
      {children ? <div className="mt-5 border-t border-line/70 pt-4">{children}</div> : null}
    </AppModal>
  );
}

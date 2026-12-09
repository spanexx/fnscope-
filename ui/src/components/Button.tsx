import React from 'react';

export interface ButtonProps extends React.ButtonHTMLAttributes<HTMLButtonElement> {
  variant?: 'primary' | 'secondary' | 'ghost' | 'danger';
  size?: 'sm' | 'md' | 'drawer';
  block?: boolean;
}

const VARIANTS = {
  primary: 'border-accent bg-accent text-accent-ink hover:bg-accent/90',
  secondary: 'border-line bg-panel text-ink hover:border-line-strong hover:bg-raised',
  ghost: 'border-transparent text-muted hover:bg-raised hover:text-ink',
  danger: 'border-err/40 bg-transparent text-err hover:border-err/60 hover:bg-err/10',
};

const SIZES = {
  sm: 'h-8 px-2.5 text-[13px]',
  md: 'h-10 px-3 text-[14px]',
  /** Matches the 36px drawer control height so the action bar stays on one line. */
  drawer: 'h-9 px-3 text-[13px]',
};

/** Shared button; callers own the action, the primitive owns focus and contrast. */
export default function Button({
  variant = 'secondary',
  size = 'sm',
  block = false,
  className = '',
  type = 'button',
  ...rest
}: ButtonProps) {
  return (
    <button
      type={type}
      className={`inline-flex items-center justify-center gap-1.5 rounded-md border font-medium transition-colors focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50 disabled:cursor-not-allowed disabled:opacity-50 ${VARIANTS[variant]} ${SIZES[size]} ${block ? 'w-full' : ''} ${className}`}
      {...rest}
    />
  );
}

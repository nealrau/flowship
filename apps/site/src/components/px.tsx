/*
 * Pixel buttons and links. The control carries the stepped .px-frame; the
 * wrapper carries the hard shadow and the focus ring, which clip-path would
 * otherwise cut off.
 */
import type { AnchorHTMLAttributes, ButtonHTMLAttributes, ReactNode } from 'react';
import { cn } from '@ui/lib/utils';

type Variant = 'primary' | 'secondary';
type Size = 'md' | 'sm';

interface Common {
  variant?: Variant;
  size?: Size;
  /** Hard pixel shadow under the control (default for primary). */
  shadow?: boolean;
  wrapClassName?: string;
  children: ReactNode;
}

const classes = (variant: Variant, size: Size, className?: string) =>
  cn('px-frame px-btn', variant === 'primary' ? 'px-btn--primary' : 'px-btn--secondary', size === 'sm' && 'px-btn--sm', className);

export function PxLink({
  variant = 'primary',
  size = 'md',
  shadow,
  wrapClassName,
  className,
  children,
  ...rest
}: Common & AnchorHTMLAttributes<HTMLAnchorElement>) {
  return (
    <span className={cn('px-btn-wrap', (shadow ?? variant === 'primary') && 'px-btn-wrap--shadow', wrapClassName)}>
      <a className={classes(variant, size, className)} {...rest}>
        {children}
      </a>
    </span>
  );
}

export function PxButton({
  variant = 'secondary',
  size = 'md',
  shadow,
  wrapClassName,
  className,
  children,
  type = 'button',
  ...rest
}: Common & ButtonHTMLAttributes<HTMLButtonElement>) {
  return (
    <span className={cn('px-btn-wrap', (shadow ?? variant === 'primary') && 'px-btn-wrap--shadow', wrapClassName)}>
      <button type={type} className={classes(variant, size, className)} {...rest}>
        {children}
      </button>
    </span>
  );
}

/**
 * A small product window: a stepped frame with a striped title bar
 * (striped chrome after vega.io, drawn with 1 px rules, no images).
 */
export function PxWindow({ title, children, className, bodyClassName }: { title: string; children: ReactNode; className?: string; bodyClassName?: string }) {
  return (
    <div className={cn('px-shadow', className)}>
      <div className="px-frame-lg">
        <div className="flex items-center gap-2 border-b border-ink px-3 py-1.5">
          <span aria-hidden="true" className="flex h-[11px] flex-1 flex-col justify-between">
            <span className="h-px bg-rule" />
            <span className="h-px bg-rule" />
            <span className="h-px bg-rule" />
          </span>
          <span className="label-px whitespace-nowrap text-ink">{title}</span>
          <span aria-hidden="true" className="flex h-[11px] flex-1 flex-col justify-between">
            <span className="h-px bg-rule" />
            <span className="h-px bg-rule" />
            <span className="h-px bg-rule" />
          </span>
        </div>
        <div className={bodyClassName}>{children}</div>
      </div>
    </div>
  );
}

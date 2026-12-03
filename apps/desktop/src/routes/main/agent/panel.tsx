/*
 * Layout pieces shared by the Agent and Code screens: a raised panel on a hard
 * shadow, the screen heading (a display line whose second clause drops into
 * muted ink instead of a small label above it), and a framed word tag.
 */
import type { ReactNode } from 'react';
import { cn } from '@ui/components/cn';
import { FrameLayer } from '@ui/components/pixel';

export function Panel({
  children,
  className,
  sunken = false,
  as: Tag = 'div',
  ...rest
}: {
  children: ReactNode;
  className?: string;
  /** A quiet well instead of a raised card. */
  sunken?: boolean;
  as?: 'div' | 'section' | 'aside';
  'aria-labelledby'?: string;
  'aria-label'?: string;
}) {
  return (
    <Tag className={cn('relative isolate min-w-0', className)} {...rest}>
      {sunken ? (
        <FrameLayer lg className="[--frame-fill:var(--paper-sunken)] [--frame-color:var(--rule)]" />
      ) : (
        <FrameLayer lg shadow />
      )}
      {children}
    </Tag>
  );
}

export function ScreenHeading({ id, title, rest, marker }: { id: string; title: string; rest?: string; marker?: ReactNode }) {
  return (
    <div className="min-w-0">
      <h1 id={id} tabIndex={-1} className="inline font-display text-disp-2 text-ink">
        {title}
        {rest && <span className="text-ink-muted"> {rest}</span>}
      </h1>
      {marker && <span className="ml-2 inline-block align-middle">{marker}</span>}
    </div>
  );
}

/** A small framed word in Inkstep Mono: a risk, a provider, a state. */
export function Tag({ children, tone = 'plain', className }: { children: ReactNode; tone?: 'plain' | 'strong' | 'mark'; className?: string }) {
  return (
    <span
      className={cn(
        'relative isolate inline-flex h-6 shrink-0 items-center gap-1 px-1.5 font-pixel text-px-1 whitespace-nowrap',
        tone === 'mark' ? 'text-on-mark' : tone === 'strong' ? 'text-ink' : 'text-ink-muted',
        className,
      )}
    >
      <FrameLayer
        className={cn(
          tone === 'mark' && '[--frame-fill:var(--mark)]',
          tone === 'strong' && '[--frame-fill:var(--paper)]',
          tone === 'plain' && '[--frame-fill:var(--paper)] [--frame-color:var(--rule)]',
        )}
      />
      {children}
    </span>
  );
}

export function errorText(error: unknown): string {
  if (error instanceof Error && error.message) return error.message;
  if (typeof error === 'string' && error) return error;
  return 'Something went wrong.';
}

/*
 * Snippet: a command you can copy.
 *
 * Idea from "Snippet" by shugar on 21st.dev
 * (https://21st.dev/@shugar/components/snippet, listed as MPL-2.0): command
 * lines with a "$" prompt, a copy control beside them, and a brief "copied"
 * confirmation. Written from scratch for FlowShip, no code copied: a sunken
 * stepped pixel frame, Inkstep Mono at 16 px, a real labelled button (the
 * original clicks an icon), a text confirmation announced to screen readers
 * instead of a fade animation, a select-the-text fallback when the clipboard
 * is unavailable, long commands that wrap, and token colors only.
 */
import { useEffect, useRef, useState } from 'react';
import { useSound } from '@site/lib/sound';
import { Icon } from '@site/components/icon';
import { cn } from '@ui/lib/utils';

export function Snippet({ lines, label, className }: { lines: string[]; label: string; className?: string }) {
  const [status, setStatus] = useState<'idle' | 'copied' | 'selected'>('idle');
  const timer = useRef<number | undefined>(undefined);
  const { play } = useSound();
  const id = `snippet-${label.toLowerCase().replace(/[^a-z0-9]+/g, '-')}`;
  useEffect(() => () => window.clearTimeout(timer.current), []);

  const copy = async () => {
    const text = lines.join('\n');
    let next: 'copied' | 'selected' = 'copied';
    try {
      await navigator.clipboard.writeText(text);
    } catch {
      next = 'selected';
      // Clipboard can be unavailable (insecure context, denied). Select the text so Cmd+C still works.
      const range = document.createRange();
      const node = document.getElementById(id);
      if (node) {
        range.selectNodeContents(node);
        const sel = window.getSelection();
        sel?.removeAllRanges();
        sel?.addRange(range);
      }
    }
    play('tick');
    setStatus(next);
    window.clearTimeout(timer.current);
    timer.current = window.setTimeout(() => setStatus('idle'), 2400);
  };

  return (
    <div className={cn('px-frame px-well flex items-start gap-3 p-3', className)}>
      <pre id={id} className="label-px min-w-0 flex-1 whitespace-pre-wrap break-all py-2 text-ink">
        {lines.map((line) => (
          <span key={line} className="block leading-6">
            <span aria-hidden="true" className="text-ink-faint select-none">
              ${' '}
            </span>
            {line}
          </span>
        ))}
      </pre>
      <span className="px-btn-wrap shrink-0">
        <button type="button" onClick={copy} className="px-frame px-btn px-btn--secondary px-btn--sm gap-2" aria-label={`Copy: ${label}`}>
          <Icon name={status === 'copied' ? 'check' : 'copy'} />
          <span aria-hidden="true">{status === 'copied' ? 'Copied' : status === 'selected' ? 'Press \u2318C' : 'Copy'}</span>
        </button>
      </span>
      <span className="sr-only" aria-live="polite">
        {status === 'copied' ? 'Copied to the clipboard' : status === 'selected' ? 'Selected. Press Command C to copy.' : ''}
      </span>
    </div>
  );
}

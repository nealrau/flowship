/*
 * The keyboard line of a question in the approval queue: "Tab to allow · Esc
 * to deny" in the app's key caps (packages/ui keycap.tsx), or "Click to allow
 * · Esc to deny" for a payment or an install, which only a click allows. The
 * queue's top card and the notch draw the same line; the notch in white.
 * Only the top card carries `keys` (src-tauri approvals.rs `Approvals::cards`).
 */
import type { ApprovalCard } from '@/bridge/areas/ghost';
import { cn } from '@ui/components/cn';
import { Keycap } from '@ui/components/keycap';
import { FLOW } from '@/routes/main/agent/flow';

/** What Tab and Esc do on a card, in the words of its own buttons ("allow", or "ask Flow" for smart parsing). */
export function keyWords(card: Pick<ApprovalCard, 'source'>): { allow: string; deny: string } {
  if (card.source === 'intent') return { allow: `ask ${FLOW}`, deny: 'type it' };
  return { allow: 'allow', deny: 'deny' };
}

/** The keyboard line as a screen reader hears it, or null on a card the keys do not answer. */
export function keyHintText(card: Pick<ApprovalCard, 'source' | 'keys'>): string | null {
  if (!card.keys) return null;
  const words = keyWords(card);
  return `${card.keys === 'tab' ? 'Tab' : 'Click'} to ${words.allow} · Esc to ${words.deny}`;
}

/** Key caps drawn in white on the notch's black. */
export const WHITE_CAPS = 'text-white [&_.px-frame]:[--frame-color:rgba(255,255,255,0.6)] [&_.px-frame]:[--frame-fill:transparent]';

export function KeyHint({ card, className, white = false }: { card: Pick<ApprovalCard, 'source' | 'keys'>; className?: string; white?: boolean }) {
  const text = keyHintText(card);
  if (!text || !card.keys) return null;
  const words = keyWords(card);
  const caps = white ? WHITE_CAPS : undefined;
  return (
    <span role="note" className={cn('flex min-w-0 flex-wrap items-center gap-x-1.5 gap-y-1 text-[12px] leading-4', className)} aria-label={text} data-key-hint={card.keys}>
      {card.keys === 'tab' ? <Keycap k="tab" size="sm" className={caps} aria-hidden /> : <span aria-hidden>Click</span>}
      <span aria-hidden>to {words.allow}</span>
      <span aria-hidden>·</span>
      <Keycap k="esc" size="sm" className={caps} aria-hidden />
      <span aria-hidden>to {words.deny}</span>
    </span>
  );
}

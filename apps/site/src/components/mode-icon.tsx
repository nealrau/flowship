/*
 * ModeIcon: a mode's mark from the shared pixel icon set (`scribe`, `agent`,
 * and `code` in packages/ui/src/icons), with tone 1 in ink and tone 2 in the
 * mode's accent: sepia, moss, and slate, the same colors as the active tab's
 * underline. Used by the mode tabs, the mode panels' headings, and the
 * navigation's mode links. Decorative, since it always sits next to the
 * mode's name.
 */
import { Icon } from '@site/components/icon';
import { cn } from '@ui/lib/utils';

export type ModeId = 'scribe' | 'agent' | 'code';

/** Each mode's accent as whole class names, so Tailwind sees them: the icon's tone 2 and the tab's underline. */
export const MODE_ACCENT: Record<ModeId, { tone: string; bar: string }> = {
  scribe: { tone: '[--pixel-icon-2:var(--sepia)]', bar: 'bg-sepia' },
  agent: { tone: '[--pixel-icon-2:var(--moss)]', bar: 'bg-moss' },
  code: { tone: '[--pixel-icon-2:var(--slate)]', bar: 'bg-slate' },
};

export function ModeIcon({ id, size = 16, className }: { id: ModeId; size?: 16 | 32; className?: string }) {
  return <Icon name={id} size={size} className={cn('text-ink', MODE_ACCENT[id].tone, className)} />;
}

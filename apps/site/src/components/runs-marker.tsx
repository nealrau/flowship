/*
 * RunsMarker: the icon-only marker beside a mode's title that says where its
 * work runs (docs/design/icons.md, "Where it runs"): `runs-local`, a laptop
 * with a check, or `runs-cloud`, a cloud with an arrow rising into it. Tone 1
 * is ink and tone 2 takes the pigment the icon set suggests: moss for local,
 * slate for cloud.
 *
 * No visible text says what it means, so its accessible name does, and a
 * tooltip shows it on hover, while the tab it sits in has keyboard focus, and
 * on tap on touch screens. The 16 px icon has an invisible 32 px hit area so
 * a fingertip can find it.
 */
import { cn } from '@ui/lib/utils';
import { Icon } from '@site/components/icon';
import { Tooltip } from '@site/components/tooltip';

export type Runs = 'local' | 'cloud';

const RUNS = {
  local: { icon: 'runs-local', label: 'Runs on your Mac', tone: '[--pixel-icon-2:var(--moss)]' },
  cloud: { icon: 'runs-cloud', label: 'Uses your provider’s cloud with your key', tone: '[--pixel-icon-2:var(--slate)]' },
} as const;

export function RunsMarker({ runs, className }: { runs: Runs; className?: string }) {
  const r = RUNS[runs];
  return (
    <Tooltip label={r.label} tap showOnHostFocus className={className}>
      <span role="img" aria-label={r.label} className={cn('-m-2 block p-2 text-ink', r.tone)}>
        <Icon name={r.icon} />
      </span>
    </Tooltip>
  );
}

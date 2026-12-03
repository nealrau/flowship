/*
 * Where a mode or feature runs: an icon right after a page's title, on your
 * Mac or in the cloud. Icon only, with an accessible name and a tooltip on
 * hover and keyboard focus that says what goes where.
 */
import { Tooltip } from '@ui/components/tooltip';
import { cn } from '@ui/components/cn';
import { PixelIcon } from '@ui/icons/PixelIcon';
import { PROVIDERS } from '@/lib/providers';
import type { ProviderId } from '@/bridge/types';

export type RunsWhereProps =
  | { where: 'local'; className?: string }
  | {
      where: 'cloud';
      /** What goes where, in a few words: "prompts and approved files go to Anthropic". */
      what: string;
      className?: string;
    };

export function RunsWhere(props: RunsWhereProps) {
  const local = props.where === 'local';
  const name = local ? 'Runs on your Mac' : 'Uses the cloud';
  const tip = local ? name : `${name}: ${props.what}`;
  return (
    <Tooltip content={tip} side="bottom">
      <span
        role="img"
        tabIndex={0}
        aria-label={name}
        className={cn(
          'inline-grid size-7 shrink-0 cursor-default place-items-center text-ink-muted hover:text-ink focus-visible:text-ink',
          props.className,
        )}
      >
        {/* A laptop with a check, or a cloud with a rising arrow; the second tone is moss or slate. */}
        <PixelIcon name={local ? 'runs-local' : 'runs-cloud'} className={local ? '[--pixel-icon-2:var(--moss)]' : '[--pixel-icon-2:var(--slate)]'} />
      </span>
    </Tooltip>
  );
}

/** "your Anthropic key's provider" when a key is known, a plain phrase otherwise. */
export function providerPhrase(provider: ProviderId | undefined | null): string {
  return provider ? PROVIDERS[provider].name : 'the provider of your Code key';
}

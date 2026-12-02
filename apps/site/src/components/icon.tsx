/*
 * Icon: the shared FlowShip pixel icons (packages/ui/src/icons), and nothing
 * else: no icon library, no emoji, no stand-in. Icons on the site are
 * decorative, always next to a text label (or inside a control that has an
 * accessible name), so PixelIcon renders them hidden from assistive technology.
 *
 * An icon the icon set has not drawn yet renders nothing, so the site can name
 * an icon that is on its way (listed in PendingIcon) without breaking.
 */
import { PixelIcon } from '@ui/icons/PixelIcon';
import { icons, type IconName } from '@ui/icons/icons';
import { cn } from '@ui/lib/utils';

/** Icons the site uses that the icon set is still drawing. */
type PendingIcon = 'github';

const drawn = (name: string): name is IconName => Object.prototype.hasOwnProperty.call(icons, name);

export function Icon({ name, size = 16, className }: { name: IconName | PendingIcon; size?: 16 | 32; className?: string }) {
  if (!drawn(name)) return null;
  return <PixelIcon name={name} size={size} className={cn('block shrink-0', className)} />;
}

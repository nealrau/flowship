/*
 * Settings > Agent > Permissions: Obvious mode (docs/obvious-mode.md). A
 * plain, harmless request ("play some Christmas music", "open Safari", "turn
 * the volume down") runs at once from a fixed recipe on this computer, with
 * no model planning it. On by default. Off, every request goes to Flow's
 * full agent, as before. The permission mode above it applies either way.
 */
import { Switch } from '@ui/components/switch';
import { FLOW } from './flow';

export const OBVIOUS_LABEL = 'Obvious mode';
export const OBVIOUS_LINE = `Plain requests like “play some Christmas music” or “open Safari” run at once from a fixed recipe on this computer, with no model planning them. Everything else goes to ${FLOW} as before, and your permission mode applies either way.`;

export function ObviousSwitch({ on, ready, onChange }: { on: boolean; ready: boolean; onChange: (next: boolean) => void }) {
  return <Switch checked={on} disabled={!ready} onCheckedChange={onChange} label={OBVIOUS_LABEL} description={OBVIOUS_LINE} />;
}

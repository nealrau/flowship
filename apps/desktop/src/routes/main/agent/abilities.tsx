/*
 * Settings > Flow > Abilities: what Flow may do, one row each, a switch and a
 * one-line description. Adding an ability is one entry in ABILITIES: its
 * words, where the setting lives, and how to write it back. Under the rows,
 * the same summary as Agent's "What Flow can do" page.
 */
import { buddyDefaults } from '@/bridge/areas/buddies';
import type { Settings } from '@/bridge/types';
import { Switch } from '@ui/components/switch';
import { useCloudProvider } from '../agent-remote';
import { useMain } from '../context';
import { Panel, Rule } from '../kit';
import { CapabilityNote } from './capability-note';
import { FLOW } from './flow';

export interface Ability {
  id: string;
  label: string;
  /** One line: what Flow does when it is on. */
  line: string;
  /** Whether it is on in these settings (with the default when the field is missing). */
  on: (settings: Settings) => boolean;
  /** The settings patch that turns it on or off. */
  set: (settings: Settings, on: boolean) => Partial<Settings>;
}

/** Flow's abilities, in the order the page lists them. One entry per row. */
export const ABILITIES: readonly Ability[] = [
  {
    id: 'buddies',
    label: `${FLOW} Buddies`,
    line: `Helpers that do parts of a large task at once. ${FLOW} asks first.`,
    on: (s) => s.buddies?.enabled ?? buddyDefaults.enabled,
    set: (s, on) => ({ buddies: { ...(s.buddies ?? buddyDefaults), enabled: on } }),
  },
];

export function AbilityRows({ abilities = ABILITIES }: { abilities?: readonly Ability[] }) {
  const { settings, updateSettings } = useMain();
  return (
    <Panel tone="quiet" className="flex flex-col px-4 py-1">
      <ul aria-label={`${FLOW}'s abilities`} className="flex flex-col">
        {abilities.map((a, i) => (
          <li key={a.id} data-ability={a.id}>
            {i > 0 && <Rule />}
            <div className="py-3">
              <Switch
                checked={settings ? a.on(settings) : false}
                disabled={!settings}
                onCheckedChange={(on) => settings && void updateSettings(a.set(settings, on))}
                label={a.label}
                description={a.line}
              />
            </div>
          </li>
        ))}
      </ul>
    </Panel>
  );
}

export function AbilitiesPage() {
  const { go } = useMain();
  const cloud = useCloudProvider();
  return (
    <div className="flex flex-col gap-4">
      <AbilityRows />
      <CapabilityNote cloudProvider={cloud} onOpenSettings={() => go('settings', { section: 'flow', page: 'models', focus: true })} />
    </div>
  );
}

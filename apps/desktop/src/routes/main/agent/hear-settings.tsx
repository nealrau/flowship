/*
 * Settings > Agent: Flow hearing the Mac's own sound during a task (src-tauri agent/hear.rs).
 * On by default. The sound stays on the Mac; only a short text of what was heard goes to the model.
 */
import { Switch } from '@ui/components/switch';
import { FLOW } from './flow';

export const HEAR_LABEL = `${FLOW} can hear your Mac's sound`;
export const HEAR_LINE = `When a task needs it, ${FLOW} listens for a few seconds to what your Mac plays, such as a note, a recording or a video's speech. The sound stays on this Mac and is never saved; only a short text of what ${FLOW} heard goes to the model you chose. Uses the Screen Recording permission.`;

export function HearSwitch({ on, ready, onChange }: { on: boolean; ready: boolean; onChange: (on: boolean) => void }) {
  return <Switch checked={on} disabled={!ready} onCheckedChange={onChange} label={HEAR_LABEL} description={HEAR_LINE} data-hear-settings />;
}

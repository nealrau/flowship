/*
 * Settings > Agent: talking to Flow while it works (src-tauri converse.rs).
 * Listening during tasks is on by default; spoken progress is off.
 */
import { Switch } from '@ui/components/switch';
import { FLOW } from './flow';

export const LISTEN_LINE = `While ${FLOW} works on a task it keeps listening. What you say goes to the task as a note; “stop”, “wait” and “go on” act at once. Your voice is turned into words on this Mac, and the notch has a mic toggle.`;
export const PROGRESS_LINE = `${FLOW} says a short word now and then on how a task is going, such as a new app it moved to.`;

export function ConverseSwitches({
  listen,
  progress,
  ready,
  onListen,
  onProgress,
}: {
  listen: boolean;
  progress: boolean;
  ready: boolean;
  onListen: (on: boolean) => void;
  onProgress: (on: boolean) => void;
}) {
  return (
    <div className="flex flex-col gap-4" data-converse-settings>
      <Switch checked={listen} disabled={!ready} onCheckedChange={onListen} label={`Listen while ${FLOW} works`} description={LISTEN_LINE} />
      <Switch checked={progress} disabled={!ready} onCheckedChange={onProgress} label="Spoken progress" description={PROGRESS_LINE} />
    </div>
  );
}

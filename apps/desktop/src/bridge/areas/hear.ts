/*
 * Flow hearing the Mac's own sound during a task (the `hear` tool, src-tauri agent/hear.rs).
 * One file per area (docs/flow-upgrade/contracts.md): its settings (mirroring
 * src-tauri/src/settings/hear.rs, camelCase JSON, same defaults) and the events
 * it sends to the webviews. It has no commands of its own.
 */

export interface HearSettings {
  /** Flow may listen to what the Mac plays during a task, a few seconds at a time. The sound stays on the Mac; only a short text of what was heard goes to the model. On by default. */
  macSound: boolean;
}

export const hearDefaults: HearSettings = { macSound: true };

/** The `hear` event: Flow is listening to the Mac's sound right now (the notch shows it). */
export interface HearState {
  on: boolean;
}

export const hearIdle: HearState = { on: false };

/** Events this area sends to the webviews: name to payload. */
export interface HearEvents {
  hear: HearState;
  /** The level of the Mac's sound while Flow listens to it, 0 to 1, about 30 a second. */
  'hear-level': number;
}

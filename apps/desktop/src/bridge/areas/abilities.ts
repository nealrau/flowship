/*
 * The bridge for what Flow may do beyond reading and acting in apps: teach
 * lessons, search the web, and use the pointer for a moment when an app takes
 * no other clicks. Its settings mirror src-tauri/src/settings/abilities.rs
 * (camelCase JSON, same defaults). Lessons have their own area (src/lesson).
 */
import { invoke } from '@tauri-apps/api/core';

export interface AbilitySettings {
  /** Flow can teach: "teach me ..." opens a lesson window. */
  lessons: boolean;
  /** Flow can search the web and read pages to answer a question. */
  webSearch: boolean;
  /** In Watch mode, Flow may use the real pointer for a moment when an app ignores every other way (a drawing in a web page). */
  realPointer: boolean;
}

export const abilityDefaults: AbilitySettings = { lessons: true, webSearch: true, realPointer: true };

/** A web page Flow used for an answer, shown under it. */
export interface WebSource {
  title: string;
  url: string;
}

/** Commands of this area, as `bridge.abilities`. */
export interface AbilityBridge {
  /** Opens a source under an answer in the default browser (public http and https pages only). */
  openSource(url: string): Promise<void>;
}

export const abilityTauri: AbilityBridge = {
  openSource: (url) => invoke('agent_open_source', { url }),
};

export function abilityMock(): AbilityBridge {
  return {
    openSource: async (url) => {
      if (/^https?:\/\//.test(url)) window.open(url, '_blank', 'noopener');
    },
  };
}

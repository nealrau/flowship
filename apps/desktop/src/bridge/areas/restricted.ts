/*
 * What macOS and the app in front let FlowShip do (src-tauri/src/restricted.rs):
 * the Mac access page, Flow's pause while an app holds the Mac in a controlled
 * session, and the short lines the notch shows about it. One file per area
 * (docs/flow-upgrade/contracts.md).
 */
import { invoke } from '@tauri-apps/api/core';
import type { ContinuationCard, PermissionKind } from '../types';

/** One line of the Mac access page. */
export interface AccessRow {
  id: string;
  name: string;
  /** Its state in words. */
  state: string;
  /** What it means for FlowShip. */
  affects: string;
  attention: boolean;
  /** The System Settings pane that changes it. */
  fix?: PermissionKind;
}

/** An app holds this Mac in a controlled session. */
export interface Held {
  /** "Flow is paused while ...". */
  line: string;
  /** Only what macOS itself says about the app. */
  facts: string;
  /** Apple's ways out, for a session the person did not start. Empty when Apple has checked the app. */
  advice: string[];
  supportUrl?: string;
}

export interface AccessReport {
  held: Held | null;
  rows: AccessRow[];
  /** The rows as text, with nothing personal in it. */
  details: string;
}

/** A short line on the notch, also while Flow is idle, with a button when there is something to do. */
export interface NotchNotice {
  text: string;
  ms: number;
  action?: 'kill' | 'pane' | null;
  pane?: PermissionKind | null;
}

/** Events this area sends to the webviews: name to payload. */
export interface RestrictedEvents {
  restricted: { held: Held | null };
  'notch-notice': NotchNotice;
  /** A task that had to stop can be continued now. */
  'continuation-offer': ContinuationCard;
}

/** Commands of this area, as `bridge.restricted`. */
export interface RestrictedBridge {
  /** Everything on the Mac access page, read now. */
  report(): Promise<AccessReport>;
  now(): Promise<{ held: Held | null }>;
  /** Opens Apple's support page on starting in safe mode. */
  support(): Promise<void>;
}

export const restrictedTauri: RestrictedBridge = {
  report: () => invoke('access_report'),
  now: () => invoke('restricted_now'),
  support: () => invoke('restricted_support'),
};

const ROWS: AccessRow[] = [
  { id: 'accessibility', name: 'Accessibility', state: 'On', affects: "Your dictation key, the emergency stop's keys, typing into apps, and Flow working in them.", attention: false },
  { id: 'screen-recording', name: 'Screen Recording', state: 'Off', affects: 'Flow seeing the window it works in.', attention: true, fix: 'screenRecording' },
  { id: 'microphone', name: 'Microphone', state: 'On', affects: 'Dictation, the wake word, and talking to Flow.', attention: false },
  { id: 'automation', name: 'Automation', state: 'Asked per app, the first time', affects: 'Flow controlling apps such as Safari or Music directly.', attention: false, fix: 'automation' },
  { id: 'front', name: 'App in front', state: 'Nothing limited', affects: 'Full screen changes nothing. Flow pauses only when an app turns off app switching or Force Quit.', attention: false },
  { id: 'secure-input', name: 'Secure typing', state: 'Off', affects: 'While an app has it on, as for a password, macOS hides your typing from FlowShip, and an Esc emergency stop may not be seen.', attention: false },
  { id: 'session', name: 'This login', state: 'Active', affects: 'Flow does nothing while the screen is locked or another user is on the screen.', attention: false },
  { id: 'network', name: 'Internet', state: 'Working', affects: "Flow's cloud models, your account, downloads and updates. Dictation works without it.", attention: false },
  { id: 'proxy', name: 'Network proxy', state: 'None', affects: 'FlowShip follows the proxy set in System Settings, a proxy file included.', attention: false },
  { id: 'managed', name: 'Device management', state: 'Not managed', affects: "An organization's profile can turn permissions on or off. Only whoever manages the device can change that.", attention: false },
];

const HELD: Held = {
  line: 'Flow is paused while Example Guard has this Mac in a controlled session.',
  facts: 'Example Guard has turned off app switching. It is not notarized by Apple.',
  advice: [
    'Press Option, Command and Esc together, choose the app, and click Force Quit.',
    'Open the Apple menu and choose Force Quit or Restart.',
    'If neither works, hold the power button until the Mac turns off, then turn it on again.',
    'To start without other apps, start the Mac in safe mode.',
    'Do not call a number or pay because a screen tells you to.',
  ],
  supportUrl: 'https://support.apple.com/guide/mac-help/mh21245/mac',
};

/** The browser preview: one permission off; `?held` on the address shows a controlled session. */
export function restrictedMock(): RestrictedBridge {
  const held = typeof location !== 'undefined' && new URLSearchParams(location.search).has('held') ? HELD : null;
  return {
    report: async () => ({ held, rows: ROWS, details: ROWS.map((r) => `${r.name}: ${r.state}`).join('\n') }),
    now: async () => ({ held }),
    support: async () => undefined,
  };
}

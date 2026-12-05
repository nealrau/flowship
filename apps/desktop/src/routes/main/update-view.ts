/*
 * The words and small rules behind the update screens, kept apart from the
 * components so they can be tested: what each channel is, what the notice and
 * the buttons say, and what the Updates section says in each state.
 */
import { isDowngrade, parseVersion } from '@/bridge/areas/updates';
import type { UpdateChannel, UpdateStatus } from '@/bridge/types';
export { onWindows } from '@/lib/system-words';

/** The one action that installs a ready update and relaunches into it. Same words in the window and the menu bar. */
export const RELOAD_LABEL = 'Reload to update';

export interface ChannelInfo {
  value: UpdateChannel;
  label: string;
  /** What the channel is, in plain words. */
  what: string;
}

export const CHANNELS: ChannelInfo[] = [
  { value: 'stable', label: 'Stable', what: 'Tested releases. Updates come less often. This is the safe choice.' },
  { value: 'dev', label: 'Dev', what: 'Work in progress. You get new things first, and sometimes broken things. Pick it to help test.' },
];

export function channelInfo(channel: UpdateChannel): ChannelInfo {
  return CHANNELS.find((c) => c.value === channel) ?? (CHANNELS[0] as ChannelInfo);
}

/** What the channel choice means for the build that is running now. Empty when it changes nothing. */
export function switchNote(runningVersion: string, channel: UpdateChannel): string {
  const running = parseVersion(runningVersion);
  if (channel === 'stable' && running && running.pre.length > 0) {
    return 'You are running a Dev build. Stable installs the newest stable build, even when its version number is lower. Your settings and history stay.';
  }
  return '';
}

export interface Notice {
  title: string;
  message: string;
  actionLabel: string;
}

/**
 * What Reload does, said before the person presses it. The same on both systems, except that only the Mac puts
 * the old version back by itself when the new one does not start: on Windows the installer replaces FlowShip in
 * place and keeps no copy (builder-windows, W42), so the window says so instead of promising it.
 */
export function reloadWords(windows: boolean, appName: string): string {
  const same = 'Reload to update? It takes a few seconds. Your history, dictionary, and settings stay just as they are.';
  return windows
    ? `${same} On Windows the installer shows its progress and starts ${appName} again. If the new version does not start, ${appName} cannot go back by itself yet: install the version you had again from the Releases page.`
    : `${same} If the new version does not start, ${appName} puts the old one back.`;
}

/** The notice shown once when an update is ready. */
export function readyNotice(status: UpdateStatus, appName: string): Notice {
  const version = status.version ? ` ${status.version}` : '';
  const lower = status.version && isDowngrade(status.currentVersion, status.version);
  return {
    title: 'Update ready',
    message: lower ? `${appName}${version} is the newest Stable build. Reload to switch to it.` : `${appName}${version} is ready. Reload whenever it suits you.`,
    actionLabel: RELOAD_LABEL,
  };
}

/** The notice shown once after a new version did not start and the old one came back. */
export function rolledBackNotice(rolledBack: NonNullable<UpdateStatus['rolledBack']>, appName: string): Notice {
  return {
    title: 'Update undone',
    message: `${appName} ${rolledBack.version} did not start, so ${appName} went back to ${rolledBack.restored}. It will not try ${rolledBack.version} again.`,
    actionLabel: 'OK',
  };
}

/** "Checked just now", "Checked 3 hours ago", "Checked yesterday". */
export function lastCheckedText(at: number | undefined, now: number): string {
  if (!at) return 'Not checked yet.';
  const minutes = Math.max(0, Math.round((now - at) / 60_000));
  if (minutes < 1) return 'Checked just now.';
  if (minutes < 60) return `Checked ${minutes} ${minutes === 1 ? 'minute' : 'minutes'} ago.`;
  const hours = Math.round(minutes / 60);
  if (hours < 24) return `Checked ${hours} ${hours === 1 ? 'hour' : 'hours'} ago.`;
  const days = Math.round(hours / 24);
  return days === 1 ? 'Checked yesterday.' : `Checked ${days} days ago.`;
}

export type Line =
  | { kind: 'text'; text: string }
  | { kind: 'progress'; text: string; percent: number }
  | { kind: 'ready'; text: string }
  | { kind: 'problem'; text: string };

/**
 * What the Updates section says under the version. A background check that failed says nothing (the status
 * carries no message then); only a check the person asked for, or an install that did not work, shows a problem.
 */
export function updateLine(status: UpdateStatus | null, asked: boolean, appName: string, now: number): Line {
  const state = status?.state ?? 'idle';
  if (state === 'checking') return { kind: 'text', text: 'Checking for updates' };
  if (state === 'downloading') {
    const percent = Math.round((status?.progress ?? 0) * 100);
    return { kind: 'progress', percent, text: `Downloading ${appName} ${status?.version ?? ''}, ${percent}%.`.replace('  ', ' ') };
  }
  if (state === 'ready') {
    const problem = status?.message ? ` ${status.message}` : '';
    return { kind: 'ready', text: `${appName} ${status?.version ?? ''} is ready.${problem}`.replace('  ', ' ') };
  }
  if (state === 'error') return { kind: 'problem', text: status?.message ?? 'The update check did not work. Check your connection and try again.' };
  if (state === 'up-to-date' || (asked && state === 'idle')) {
    return { kind: 'text', text: `You have the newest version. ${lastCheckedText(status?.lastCheckedAt, now)}`.trim() };
  }
  return { kind: 'text', text: lastCheckedText(status?.lastCheckedAt, now) };
}

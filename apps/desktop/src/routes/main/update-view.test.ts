import { describe, expect, it } from 'vitest';
import type { UpdateStatus } from '@/bridge/types';
import { CHANNELS, RELOAD_LABEL, channelInfo, lastCheckedText, readyNotice, reloadWords, rolledBackNotice, switchNote, updateLine } from './update-view';

const status = (patch: Partial<UpdateStatus>): UpdateStatus => ({ state: 'idle', channel: 'stable', currentVersion: '0.1.2', ...patch });

describe('the update notice', () => {
  it('offers Reload to update, in the window and the menu', () => {
    expect(RELOAD_LABEL).toBe('Reload to update');
    const notice = readyNotice(status({ state: 'ready', version: '0.1.3' }), 'FlowShip');
    expect(notice.actionLabel).toBe('Reload to update');
    expect(notice.message).toContain('FlowShip 0.1.3 is ready');
  });

  it('says so when reloading goes down to a lower Stable number', () => {
    const notice = readyNotice(status({ state: 'ready', version: '0.1.4', currentVersion: '0.2.0-dev.57' }), 'FlowShip');
    expect(notice.message).toContain('newest Stable build');
  });

  it('tells the person once when a new version did not start', () => {
    const notice = rolledBackNotice({ version: '0.1.3', restored: '0.1.2' }, 'FlowShip');
    expect(notice.message).toContain('did not start');
    expect(notice.message).toContain('went back to 0.1.2');
  });
});

describe('the channel switch', () => {
  it('has Stable and Dev, each described in plain words', () => {
    expect(CHANNELS.map((c) => c.value)).toEqual(['stable', 'dev']);
    expect(channelInfo('stable').what).toMatch(/tested/i);
    expect(channelInfo('dev').what).toMatch(/new things first/i);
  });

  it('explains going from a Dev build back to Stable, and nothing otherwise', () => {
    expect(switchNote('0.2.0-dev.57', 'stable')).toMatch(/even when its version number is lower/);
    expect(switchNote('0.2.0-dev.57', 'dev')).toBe('');
    expect(switchNote('0.1.2', 'stable')).toBe('');
  });
});

describe('the Updates section', () => {
  const now = Date.UTC(2026, 11, 4, 12, 0, 0);

  it('says nothing alarming after a quiet background failure', () => {
    // The app sets no message for a background failure and goes back to idle.
    const line = updateLine(status({ state: 'idle', lastCheckedAt: now - 3 * 3_600_000 }), false, 'FlowShip', now);
    expect(line).toEqual({ kind: 'text', text: 'Checked 3 hours ago.' });
  });

  it('is plain when a check asked for by hand failed', () => {
    const line = updateLine(status({ state: 'error', message: 'No internet connection. FlowShip will check again when you are back online.' }), true, 'FlowShip', now);
    expect(line).toEqual({ kind: 'problem', text: 'No internet connection. FlowShip will check again when you are back online.' });
  });

  it('shows the download and the ready state with the reason an install failed', () => {
    expect(updateLine(status({ state: 'downloading', version: '0.1.3', progress: 0.4 }), false, 'FlowShip', now)).toEqual({ kind: 'progress', percent: 40, text: 'Downloading FlowShip 0.1.3, 40%.' });
    const ready = updateLine(status({ state: 'ready', version: '0.1.3', message: 'The update could not be installed, and nothing was changed.' }), false, 'FlowShip', now);
    expect(ready.kind).toBe('ready');
    expect(ready.text).toContain('FlowShip 0.1.3 is ready.');
    expect(ready.text).toContain('nothing was changed');
  });

  it('says the newest version is installed after a check', () => {
    expect(updateLine(status({ state: 'up-to-date', lastCheckedAt: now - 20_000 }), true, 'FlowShip', now).text).toBe('You have the newest version. Checked just now.');
  });

  it('writes the time since the last check in words', () => {
    expect(lastCheckedText(undefined, now)).toBe('Not checked yet.');
    expect(lastCheckedText(now - 5 * 60_000, now)).toBe('Checked 5 minutes ago.');
    expect(lastCheckedText(now - 60 * 60_000, now)).toBe('Checked 1 hour ago.');
    expect(lastCheckedText(now - 26 * 3_600_000, now)).toBe('Checked yesterday.');
    expect(lastCheckedText(now - 5 * 24 * 3_600_000, now)).toBe('Checked 5 days ago.');
  });
});

describe('what Reload says before it is pressed (W42)', () => {
  it('promises going back only where it happens', () => {
    const mac = reloadWords(false, 'FlowShip');
    expect(mac).toBe('Reload to update? It takes a few seconds. Your history, dictionary, and settings stay just as they are. If the new version does not start, FlowShip puts the old one back.');
    const windows = reloadWords(true, 'FlowShip');
    expect(windows).not.toContain('puts the old one back');
    expect(windows).toContain('cannot go back by itself yet: install the version you had again from the Releases page.');
    expect(windows).not.toContain('install this version');
    expect(windows.startsWith('Reload to update?')).toBe(true);
    for (const text of [mac, windows]) {
      expect(text).not.toContain(String.fromCharCode(8212));
      expect(text).not.toMatch(/[\u{1F300}-\u{1FAFF}]/u);
    }
  });
});

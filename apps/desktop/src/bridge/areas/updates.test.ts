import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { UpdateChannel, UpdateStatus } from '../types';
import { MOCK_RELEASES, compareVersions, isDowngrade, parseVersion, shouldOffer, updatesMock, type Version } from './updates';

const v = (text: string) => parseVersion(text) as Version;

describe('update version rules (the twin of flowship_core::update)', () => {
  it('orders versions like SemVer', () => {
    expect(compareVersions(v('0.2.0'), v('0.2.0-dev.57'))).toBeGreaterThan(0);
    expect(compareVersions(v('0.2.0-dev.10'), v('0.2.0-dev.9'))).toBeGreaterThan(0);
    expect(compareVersions(v('1.0.0'), v('0.9.9'))).toBeGreaterThan(0);
    expect(compareVersions(v('v0.3.1'), v('0.3.0'))).toBeGreaterThan(0);
    expect(compareVersions(v('0.1.0'), v('0.1.0'))).toBe(0);
    expect(parseVersion('soon')).toBeNull();
  });

  it('offers on each channel the way the app does', () => {
    expect(shouldOffer('0.1.0', '0.1.1', 'stable')).toBe(true);
    expect(shouldOffer('0.1.1', '0.1.0', 'stable')).toBe(false);
    expect(shouldOffer('0.1.0', '0.2.0-dev.3', 'stable')).toBe(false);
    expect(shouldOffer('0.1.0', '0.2.0-dev.3', 'dev')).toBe(true);
    expect(shouldOffer('0.2.0-dev.3', '0.2.0-dev.4', 'dev')).toBe(true);
    expect(shouldOffer('0.2.0-dev.9', '0.2.0', 'dev')).toBe(true);
    // Back to Stable from a dev build: the newest stable build, even when its number is lower.
    expect(shouldOffer('0.3.0-dev.12', '0.2.4', 'stable')).toBe(true);
    expect(shouldOffer('0.2.4', '0.2.4', 'stable')).toBe(false);
  });

  it('knows when an install goes down in number', () => {
    expect(isDowngrade('0.3.0-dev.12', '0.2.4')).toBe(true);
    expect(isDowngrade('0.1.2', '0.1.3')).toBe(false);
    expect(isDowngrade('0.1.2', 'x')).toBe(false);
  });
});

describe('the updater in the browser preview', () => {
  let channel: UpdateChannel;
  let seen: UpdateStatus[];
  let api: ReturnType<typeof updatesMock>;

  beforeEach(() => {
    vi.useFakeTimers();
    channel = 'stable';
    seen = [];
    api = updatesMock((s) => seen.push(s), () => channel);
  });
  afterEach(() => vi.useRealTimers());

  /** Runs a check to the end: checking, downloading, ready (or up to date). */
  async function finish(run: Promise<unknown>) {
    await vi.runAllTimersAsync();
    await run;
    return api.status();
  }

  it('checks, downloads and reports a ready update', async () => {
    const status = await finish(api.check());
    expect(status).toMatchObject({ state: 'ready', channel: 'stable', version: MOCK_RELEASES.stable.version, progress: 1 });
    expect(status.lastCheckedAt).toBeTypeOf('number');
    expect(seen.map((s) => s.state)).toEqual(expect.arrayContaining(['checking', 'downloading', 'ready']));
  });

  it('reloads into the new version and is then up to date', async () => {
    await finish(api.check());
    await api.installAndRelaunch();
    expect(await api.status()).toMatchObject({ state: 'idle', currentVersion: MOCK_RELEASES.stable.version });
    const status = await finish(api.check());
    expect(status.state).toBe('up-to-date');
  });

  it('moves from Stable to Dev and back, installing the lower stable number on the way back', async () => {
    // Stable to Dev: the dev build is offered and installed.
    channel = 'dev';
    let status = await finish(api.channelChanged());
    expect(status).toMatchObject({ state: 'ready', channel: 'dev', version: MOCK_RELEASES.dev.version });
    await api.installAndRelaunch();
    expect((await api.status()).currentVersion).toBe(MOCK_RELEASES.dev.version);
    // Dev to Stable: the newest stable build is offered even though its number is lower.
    channel = 'stable';
    status = await finish(api.channelChanged());
    expect(status).toMatchObject({ state: 'ready', channel: 'stable', version: MOCK_RELEASES.stable.version });
    expect(isDowngrade(status.currentVersion, status.version as string)).toBe(true);
    await api.installAndRelaunch();
    expect((await api.status()).currentVersion).toBe(MOCK_RELEASES.stable.version);
  });

  it('forgets a download for the other channel when the channel changes', async () => {
    await finish(api.check());
    expect((await api.status()).version).toBe(MOCK_RELEASES.stable.version);
    channel = 'dev';
    const status = await finish(api.channelChanged());
    expect(status.version).toBe(MOCK_RELEASES.dev.version);
    expect(status.notes).toBe(MOCK_RELEASES.dev.notes);
  });

  it('a check for the old channel is dropped when the channel changes midway', async () => {
    const first = api.check();
    await vi.advanceTimersByTimeAsync(100);
    channel = 'dev';
    const second = api.channelChanged();
    await vi.runAllTimersAsync();
    await Promise.all([first, second]);
    expect(await api.status()).toMatchObject({ state: 'ready', channel: 'dev', version: MOCK_RELEASES.dev.version });
  });

  it('networkBack checks once when nothing has been found yet and stays quiet otherwise', async () => {
    const run = api.networkBack();
    await vi.runAllTimersAsync();
    await run;
    expect((await api.status()).state).toBe('ready');
    const count = seen.length;
    await api.networkBack();
    expect(seen.length).toBe(count);
  });

  it('dismissing the rolled-back notice clears it', async () => {
    const quiet = updatesMock((s) => seen.push(s), () => channel);
    await quiet.dismissNotice();
    expect(seen).toEqual([]);
  });
});

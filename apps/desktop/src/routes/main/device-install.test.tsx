import { describe, expect, it, vi } from 'vitest';
import { renderToStaticMarkup } from 'react-dom/server';
import { deviceMock, deviceTauri, idleInstall, mockInfo, mockSpecs, type DeviceChange, type DeviceEvents, type DevicePreference, type InstallPlan, type InstallStatus } from '@/bridge/areas/device';
import { applyChoice } from './performance-settings';
import { InstallPassBody, clock, planLine, statusLine } from './install-pass';

const invoked: Array<[string, unknown]> = [];
vi.mock('@tauri-apps/api/core', () => ({ invoke: async (cmd: string, args?: unknown) => void invoked.push([cmd, args]) }));

/** The text a person reads: tags removed, the escaped apostrophe, quote and ampersand turned back. */
function textOf(html: string): string {
  return html.replace(/<[^>]*>/g, ' ').replace(/&#x27;/g, "'").replace(/&quot;/g, '"').replace(/&amp;/g, '&').replace(/\s+/g, ' ').trim();
}

const EMOJI = /[\u{1F300}-\u{1FAFF}\u{2600}-\u{27BF}]/u;
const noop = () => undefined;

const plan: InstallPlan = {
  items: [
    { id: 'parakeet-tdt-0.6b-v2', name: 'Sounder', role: 'Hears dictation in English.', origin: 'download', from: 'huggingface.co', sizeBytes: 475_491_840, status: 'installed', waits: 'Dictation waits for it.' },
    { id: 'qwen3-1.7b', name: 'Tiller', role: "Flow's on-device model.", origin: 'download', from: 'huggingface.co', sizeBytes: 1_107_409_472, status: 'missing', waits: 'Medium cleanup, voice edits and Agent without a key wait for it.' },
    { id: 'phonon-31m-en', name: 'Hailer', role: "Flow's five voices.", origin: 'download', from: 'huggingface.co', sizeBytes: 66_075_633, status: 'missing', waits: 'Spoken replies wait for it.' },
  ],
  totalBytes: 1_173_485_105,
  freeBytes: 120_000_000_000,
  spaceProblem: null,
  notHere: [],
  bundled: [{ id: 'flowship-llm', name: 'Language model worker', origin: 'bundled', from: 'Inside the app' }],
};

const render = (status: InstallStatus, p: InstallPlan | null = plan, withContinue = true) =>
  textOf(renderToStaticMarkup(<InstallPassBody plan={p} status={status} device="this Mac" onStart={noop} onCancel={noop} onContinue={withContinue ? noop : undefined} laterLabel="Download later" />));

describe('the setup pass says the total first and fetches everything in one go', () => {
  it('before it starts: the total, each item with its size, what is already here and inside the app, and the free space', () => {
    const text = render(idleInstall);
    expect(text).toContain("FlowShip downloads everything it needs now, in one go: 1.2 GB. After this, nothing else downloads on its own, except FlowShip's own updates.");
    expect(text).toContain('Tiller , 1.1 GB.');
    expect(text).toContain('On this Mac');
    expect(text).toContain('To download');
    expect(text).toContain('Inside the app already, nothing to fetch: Language model worker.');
    expect(text).toContain('Free space now: 120 GB.');
    expect(text).toContain('Download 1.2 GB');
    // What waits, if the person chooses to wait.
    expect(text).toContain('If you wait: Tiller: Medium cleanup, voice edits and Agent without a key wait for it.');
  });

  it('while it runs: how much of the total, what is being fetched now, what is left, and the time so far', () => {
    const running: InstallStatus = { ...idleInstall, phase: 'running', totalBytes: 1_173_485_105, doneBytes: 600_000_000, now: ['Tiller', 'Hailer'], left: ['Tiller', 'Hailer'], elapsedMs: 65_000 };
    const text = render(running);
    expect(text).toContain('Now: Tiller and Hailer. Left: Tiller and Hailer. Time so far: 1:05.');
    expect(text).toContain('Downloading 600 MB of 1.2 GB. You can keep using this Mac while this runs.');
    expect(text).toContain('Stop');
    expect(text).toContain('Continue while it downloads');
  });

  it('when it is done, nothing else downloads later', () => {
    expect(render({ ...idleInstall, phase: 'done', totalBytes: 1_173_485_105, doneBytes: 1_173_485_105, elapsedMs: 222_000 })).toContain("Everything is here: 1.2 GB in 3:42. Nothing else downloads later, except FlowShip's own updates.");
  });

  it('a file that failed is named with the function that waits, with a way to try again and a way on', () => {
    const failed: InstallStatus = {
      ...idleInstall,
      phase: 'failed',
      installed: ['phonon-31m-en'],
      failed: [{ id: 'qwen3-1.7b', name: 'Tiller', waits: 'Medium cleanup, voice edits and Agent without a key wait for it.', reason: 'The connection dropped and did not come back.' }],
    };
    const text = render(failed);
    expect(text).toContain('Most of it is here. These did not finish:');
    expect(text).toContain('Tiller. The connection dropped and did not come back. Medium cleanup, voice edits and Agent without a key wait for it.');
    expect(text).toContain('Try again');
    expect(text).toContain('Continue without them, and get them later in Settings, Performance, with one button.');
  });

  it('Stop says what is true: what arrived is kept and the next start picks up from there', () => {
    expect(render({ ...idleInstall, phase: 'cancelled' })).toContain('Stopped. What arrived is kept, and the rest picks up where it left off.');
    expect(render({ ...idleInstall, phase: 'cancelled' })).toContain('Download the rest');
  });

  it('offline, metered and a full disk get plain words and a way to continue later', () => {
    const offline = render({ ...idleInstall, phase: 'offline', message: 'FlowShip cannot reach the internet. Connect, then try again, or continue and get these later in Settings, Performance.' });
    expect(offline).toContain('cannot reach the internet');
    expect(offline).toContain('Try again');
    const metered = render({ ...idleInstall, phase: 'metered', message: 'This connection is metered. The setup needs 1.2 GB. Download now anyway, or later on another network from Settings, Performance.' });
    expect(metered).toContain('Download anyway');
    expect(metered).toContain('Download later');
    const full = render(idleInstall, { ...plan, spaceProblem: 'This needs 1.2 GB of free space, and 1.1 GB more to leave room for your files. The disk has 900 MB. Free some space, then try again.' });
    expect(full).toContain('The disk has 900 MB');
  });

  it('a model that changed on the disk after it was installed is listed to download again', () => {
    const changed: InstallPlan = { ...plan, items: plan.items.map((i) => (i.id === 'parakeet-tdt-0.6b-v2' ? { ...i, status: 'changed' as const } : i)) };
    const text = render(idleInstall, changed);
    expect(text).toContain('Sounder , 475 MB.');
    expect(text).toContain('Changed on disk, download again');
  });

  it('a model stopped in the model list is named as not finished, and a Stop says when nothing was kept', () => {
    const one: InstallStatus = { ...idleInstall, phase: 'failed', failed: [{ id: 'whisper-large-v3-turbo', name: 'Sounder World', waits: 'Dictation waits for it.', reason: 'Stopped.' }] };
    const text = render(one);
    expect(text).toContain('These did not finish:');
    expect(text).not.toContain('Most of it is here');
    expect(text).toContain('Sounder World. Stopped. Dictation waits for it.');
    expect(render({ ...one, installed: ['parakeet-tdt-0.6b-v2'] })).toContain('Most of it is here. These did not finish:');
    const notKept = 'Stopped. What had arrived was removed, because your settings do not use it.';
    expect(render({ ...idleInstall, phase: 'cancelled', message: notKept })).toContain(notKept);
    expect(render({ ...idleInstall, phase: 'cancelled', message: notKept })).not.toContain('What arrived is kept');
  });

  it('with nothing missing it says so and fetches nothing', () => {
    const all = { ...plan, totalBytes: 0, items: plan.items.map((i) => ({ ...i, status: 'installed' as const })) };
    expect(planLine(all, 'this PC')).toBe('Everything FlowShip needs is on this PC. Nothing to download.');
    expect(render(idleInstall, all)).not.toContain('Download 0');
  });

  it('uses plain words: no emoji and no long dash in any state', () => {
    for (const phase of ['idle', 'running', 'done', 'failed', 'offline', 'metered', 'no-space', 'cancelled'] as const) {
      const text = render({ ...idleInstall, phase, message: phase === 'failed' ? null : 'x' }) + statusLine({ ...idleInstall, phase }, 'this Mac');
      expect(text).not.toMatch(EMOJI);
      expect(text).not.toContain(String.fromCharCode(8212));
    }
    expect(clock(0)).toBe('0:00');
    expect(clock(3_725_000)).toBe('62:05');
  });
});

describe('a new choice in Settings asks before it downloads', () => {
  it('a click on a choice saves it with download false and shows the plan with the size, Download and Not now', async () => {
    const sent: Array<{ download?: boolean } | undefined> = [];
    const mock = deviceMock(noop);
    const choose = (p: DevicePreference, options?: { download?: boolean }): Promise<DeviceChange> => {
      sent.push(options);
      return mock.setPreference(p, options);
    };
    const { saying, ask } = await applyChoice('battery', choose, () => mock.install.plan());
    expect(sent).toEqual([{ download: false }]);
    expect((await mock.install.status()).phase).toBe('idle');
    expect(saying).not.toContain('Downloading');
    expect(ask?.totalBytes).toBe(1_107_409_472);
    const text = textOf(renderToStaticMarkup(<InstallPassBody plan={ask} status={idleInstall} device="this Mac" choice onStart={noop} onCancel={noop} onContinue={noop} laterLabel="Not now" />));
    expect(text).toContain('This choice needs 1.1 GB more: Tiller.');
    expect(text).toContain('Download 1.1 GB');
    expect(text).toContain('Not now');
    // A choice with nothing missing asks nothing.
    expect((await applyChoice('battery', choose, () => mock.install.plan())).ask).not.toBeNull();
    const back = await applyChoice('quality', choose, () => mock.install.plan());
    expect(back.ask).toBeNull();
  });

  it('a caller that forgets the flag cannot download: the native bridge sends download false', async () => {
    invoked.length = 0;
    await deviceTauri.setPreference('battery');
    expect(invoked).toEqual([['device_set_preference', { preference: 'battery', download: false }]]);
    const mock = deviceMock(noop);
    const change = await mock.setPreference('battery');
    expect(change.install ?? null).toBeNull();
    expect(change.downloading).toEqual([]);
    expect(mockInfo(mockSpecs, 'battery').current.missing.length).toBeGreaterThan(0);
  });
});

describe('the browser preview runs the pass', () => {
  it('a new choice that needs a model runs the pass to the end, with progress events', async () => {
    const events: Array<[string, unknown]> = [];
    const mock = deviceMock(<K extends keyof DeviceEvents>(event: K, payload: DeviceEvents[K]) => void events.push([event, payload]));
    expect((await mock.install.plan()).totalBytes).toBe(0);
    const change = await mock.setPreference('battery', { download: true });
    expect(change.install?.phase).toBe('running');
    expect((await mock.install.plan()).items.find((i) => i.id === 'qwen3-1.7b')?.status).toBe('downloading');
    const done = await new Promise<InstallStatus>((resolve) => {
      const check = setInterval(() => {
        const last = events.filter(([e]) => e === 'install-progress').at(-1)?.[1] as InstallStatus | undefined;
        if (last?.phase === 'done') {
          clearInterval(check);
          resolve(last);
        }
      }, 50);
    });
    expect(done.doneBytes).toBe(done.totalBytes);
    expect((await mock.install.plan()).totalBytes).toBe(0);
  }, 15_000);
});

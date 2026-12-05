import { describe, expect, it } from 'vitest';
import { renderToStaticMarkup } from 'react-dom/server';
import { deviceMock, mockInfo, mockSpecs, type DeviceEvents, type DeviceSpecs } from '@/bridge/areas/device';
import { withTimeout } from '@/lib/use-device';
import { CHOICE_NAMES, CONSUMERS, DeviceChoice, NO_LANGUAGE_MODEL_LINE, SMALL_WINDOWS_LINE, SpecList, capabilityLine, choiceFacts, modelStatusLine, powerHint, specLines } from './device-choice';
import { DeviceStepBody } from './step-device';
import { changeWords } from '../main/performance-settings';

const neo: DeviceSpecs = { system: 'macos', chip: 'Apple A18 Pro', memoryGb: 8, cores: 6, graphics: 'apple', videoMemoryGb: 0, power: 'battery', freeDiskGb: 120 };
const windowsNoGpu: DeviceSpecs = { system: 'windows', chip: 'Intel(R) Core(TM) i5', memoryGb: 8, cores: 4, graphics: 'integrated', videoMemoryGb: 0, power: 'plugged', freeDiskGb: 400 };

/** The text of a piece of markup, tags removed. */
function textOf(html: string): string {
  return html.replace(/<[^>]*>/g, ' ').replace(/\s+/g, ' ').trim();
}

const EMOJI = /[\u{1F300}-\u{1FAFF}\u{2600}-\u{27BF}]/u;
const noop = () => undefined;

describe('the setup shows what was read about this computer', () => {
  it('lists the chip, memory, cores, graphics, power and free space', () => {
    const lines = specLines(mockSpecs);
    expect(lines.map((l) => l.label)).toEqual(['Chip', 'Memory', 'Processor cores', 'Graphics', 'Power', 'Free space']);
    expect(lines.find((l) => l.label === 'Chip')?.value).toBe('Apple M6');
    expect(lines.find((l) => l.label === 'Memory')?.value).toBe('16 GB');
    expect(lines.find((l) => l.label === 'Power')?.value).toBe('On battery');
    const html = textOf(renderToStaticMarkup(<SpecList specs={neo} />));
    expect(html).toContain('Apple A18 Pro');
    expect(html).toContain('8 GB');
    expect(html).toContain('120 GB');
  });

  it('says so when something could not be read, and never shows a zero or a blank', () => {
    const blank: DeviceSpecs = { system: 'windows', chip: ' ', memoryGb: 0, cores: 0, graphics: 'none', videoMemoryGb: 0, power: 'unknown', freeDiskGb: 0 };
    const lines = specLines(blank);
    expect(lines.filter((l) => l.value === 'Not known').map((l) => l.label)).toEqual(['Chip', 'Memory', 'Processor cores', 'Power', 'Free space']);
    expect(lines.find((l) => l.label === 'Graphics')?.value).toBe('None I can use');
  });

  it('names the memory of a separate graphics card when it is known', () => {
    const card: DeviceSpecs = { ...windowsNoGpu, graphics: 'dedicated', videoMemoryGb: 6 };
    expect(specLines(card).find((l) => l.label === 'Graphics')?.value).toBe('A separate graphics card with 6 GB of its own');
  });
});

describe('the setup asks the performance question with three choices', () => {
  const info = mockInfo(mockSpecs, null);
  const html = renderToStaticMarkup(<DeviceChoice info={info} value="balanced" onChange={noop} labelledBy="q" />);

  it('offers exactly three radio choices, one checked', () => {
    expect(html.match(/role="radio"/g)).toHaveLength(3);
    expect(html.match(/aria-checked="true"/g)).toHaveLength(1);
    expect(html).toContain('role="radiogroup"');
    const text = textOf(html);
    for (const name of Object.values(CHOICE_NAMES)) expect(text).toContain(name);
  });

  it('says in each choice what it means for speed, battery and download size', () => {
    const text = textOf(html);
    expect(text.match(/Speed\./g)).toHaveLength(3);
    expect(text.match(/Battery and memory\./g)).toHaveLength(3);
    expect(text.match(/Download\./g)).toHaveLength(3);
    for (const profile of info.profiles) {
      const facts = choiceFacts(profile);
      expect(text).toContain(facts.speed);
      expect(text).toContain(facts.battery);
      expect(text).toContain(facts.download);
      expect(facts.battery).toMatch(/memory/);
      expect(facts.download).toMatch(/on disk/);
    }
  });

  it('says only what the product does: the Buddies limit and the wake gate', () => {
    // Buddies take their limit from the device profile, and the wake listener follows it (check 10.4), so each choice states both.
    expect(CONSUMERS).toEqual({ wakeGate: true, buddyLimit: true });
    const text = textOf(html);
    for (const profile of info.profiles) expect(text).toContain(`Up to ${profile.buddyLimit} Buddies work at once.`);
    // A gated profile says how the wake word listens; a profile that is not gated says nothing about it.
    const gated = 'The wake word listens only when it hears speech.';
    for (const profile of info.profiles) {
      const facts = choiceFacts(profile);
      if (profile.wake === 'gated') expect(facts.battery).toContain(gated);
      else expect(facts.battery).not.toMatch(/wake word listens/);
    }
    const battery = info.profiles.find((p) => p.preference === 'battery')!;
    expect(choiceFacts({ ...battery, wake: 'gated' }).battery).toContain(gated);
    expect(choiceFacts({ ...battery, wake: 'continuous' }).battery).not.toMatch(/wake word listens/);
    expect(choiceFacts(battery).speed).toMatch(/Up to 2 Buddies work at once\.$/);
    // On the 8 GB MacBook Neo every choice is gated, and the screen says so.
    for (const profile of mockInfo(neo, null).profiles) {
      expect(profile.wake).toBe('gated');
      expect(choiceFacts(profile).battery).toContain(gated);
    }
    // A product that did not follow the profile would not state either.
    const silent = choiceFacts({ ...battery, wake: 'gated' }, { wakeGate: false, buddyLimit: false });
    expect(silent.speed).not.toMatch(/Buddies/);
    expect(silent.battery).not.toMatch(/wake word listens/);
  });

  it('names the model of each choice with the real open model it runs on, under the facts (L42, L51)', () => {
    const text = textOf(html);
    for (const profile of info.profiles) {
      expect(profile.languageModel.runsOn).toMatch(/^Runs on Qwen3 .*, an open model \(.* parameters\)\.$/);
      expect(text).toContain(profile.languageModel.runsOn!);
    }
    // Each choice whose speed line names Tiller or Helm also says what it runs on.
    expect(text).toContain('Runs on Qwen3 1.7B, an open model (1.7 billion parameters).');
    expect(text).toContain('Runs on Qwen3 4B Instruct, an open model (4 billion parameters).');
    expect(text.indexOf('Tiller')).toBeLessThan(text.indexOf('Runs on Qwen3 1.7B'));
  });

  it('marks the choice suggested for this computer', () => {
    expect(textOf(html).match(/Suggested for this computer/g)).toHaveLength(1);
    expect(info.recommended).toBe('balanced');
    expect(mockInfo(windowsNoGpu, null).recommended).toBe('battery');
  });

  it('keeps the words plain: no emoji, no em dash', () => {
    for (const specs of [mockSpecs, neo, windowsNoGpu]) {
      const i = mockInfo(specs, null);
      const all = [textOf(renderToStaticMarkup(<DeviceChoice info={i} value="battery" onChange={noop} />)), capabilityLine(i), powerHint(i) ?? '', modelStatusLine(i) ?? ''].join(' ');
      expect(all).not.toMatch(EMOJI);
      expect(all).not.toContain(String.fromCharCode(8212));
    }
  });

  it('describes the lightest choice by what it does here, and the download as one pass when chosen', () => {
    const missing = mockInfo(mockSpecs, null, new Set(['parakeet-tdt-0.6b-v2', 'phonon-31m-en']));
    const light = choiceFacts(missing.profiles.find((p) => p.preference === 'battery')!);
    expect(light.speed).toContain('Tiller');
    expect(light.battery).toContain('system voice');
    expect(light.download).toContain('to download when you choose this, all in one pass');
    expect(light.download).not.toMatch(/later|starts when/);
    const best = choiceFacts(info.profiles.find((p) => p.preference === 'quality')!);
    expect(best.speed).toContain('Helm');
    expect(best.download).toContain('Nothing new to download');
  });
});

describe('a smaller computer gets the same functions with lighter models', () => {
  it('says the smaller model is in use and that everything works the same', () => {
    expect(capabilityLine(mockInfo(neo, null))).toBe('This Mac has only 8 GB of memory, so I use the smaller open model. Everything works the same as on a bigger computer.');
    // A Windows PC once Flow's model runs there (W16): the reason it gets the smaller model. Today Windows says the model does not run (below).
    const bigNoGpu = { ...windowsNoGpu, memoryGb: 16 };
    expect(capabilityLine({ ...mockInfo(bigNoGpu, null), languageModelRuns: true })).toBe('This computer has no graphics I can use for it, so I use the smaller open model. Everything works the same as on a bigger computer.');
    expect(capabilityLine(mockInfo(mockSpecs, null))).toBe('This Mac can run the larger open model, so everything works at full strength.');
  });

  it('shows every choice on 8 GB with the small model and nothing switched off', () => {
    const info = mockInfo(neo, null);
    for (const profile of info.profiles) {
      expect(profile.languageModel.id).toBe('qwen3-1.7b');
      expect(profile.buddyLimit).toBeGreaterThanOrEqual(2);
      expect(profile.fits).toBe(true);
    }
  });
});

describe('the words match what is running', () => {
  it('suggests the battery choice when the computer runs on battery and has not chosen it', () => {
    expect(powerHint(mockInfo(mockSpecs, null))).toBe('This computer is on battery. Longest battery makes it last longer.');
    expect(powerHint(mockInfo(mockSpecs, 'battery'))).toBeNull();
    expect(powerHint(mockInfo(windowsNoGpu, null))).toBeNull();
  });

  it('says which model keeps running while the chosen one downloads, and what Medium does with none', () => {
    const have = new Set(['parakeet-tdt-0.6b-v2', 'qwen3-4b-instruct-2507', 'phonon-31m-en']);
    const info = mockInfo(mockSpecs, 'battery', have, ['qwen3-1.7b']);
    expect(info.running?.id).toBe('qwen3-4b-instruct-2507');
    expect(modelStatusLine(info)).toBe('Tiller is downloading. Flow keeps using Helm until it is here.');
    const none = mockInfo(neo, 'balanced', new Set(['parakeet-tdt-0.6b-v2', 'qwen3-4b-instruct-2507']), ['qwen3-1.7b']);
    expect(none.running).toBeNull();
    expect(modelStatusLine(none)).toBe('Tiller is downloading. Until it is here, Medium cleanup works like Light.');
    expect(modelStatusLine(mockInfo(mockSpecs, 'quality'))).toBeNull();
  });
});

describe('a model the person kept by hand is the one the screen shows', () => {
  it('does not say the choice is missing a model the person does not use', () => {
    // A 16 GB Mac on "Longest battery", which would use the small model, whose user kept the large one by hand.
    const info = mockInfo(mockSpecs, 'battery', new Set(['parakeet-tdt-0.6b-v2', 'qwen3-4b-instruct-2507']));
    const large = info.profiles.find((p) => p.preference === 'quality')!.languageModel;
    expect(info.current.languageModel.id).toBe('qwen3-1.7b');
    // The app puts the models the person has into `current`, with only what they still lack in `missing`.
    const kept = { ...info, current: { ...info.current, languageModel: large, missing: [] }, running: large };
    expect(modelStatusLine(kept)).toBe('Flow is using Helm, the model you kept yourself. Longest battery would use Tiller.');
    expect(modelStatusLine(kept)).not.toContain('not downloaded');
    // The profile's own model would have said so: the check can fail.
    expect(modelStatusLine({ ...info, running: large })).toBe('Flow is using Helm. Tiller is not downloaded yet.');
    // A kept model that is not downloaded yet is the one that is said to be missing.
    const waiting = { ...kept, current: { ...kept.current, missing: [{ id: large.id, name: large.name, sizeBytes: 2_497_281_120 }] }, running: info.profiles.find((p) => p.preference === 'battery')!.languageModel };
    expect(modelStatusLine(waiting)).toBe('Flow is using Tiller. Helm is not downloaded yet.');
  });

  it('says nothing when the person has the model the choice picks', () => {
    expect(modelStatusLine(mockInfo(mockSpecs, 'quality'))).toBeNull();
    expect(modelStatusLine(mockInfo(mockSpecs, null))).toBeNull();
  });
});

describe('what the screen says about memory and about a computer that is short of it', () => {
  it('names the memory of a very long text on a small computer, and only there', () => {
    const small = choiceFacts(mockInfo(neo, null).profiles.find((p) => p.preference === 'balanced')!);
    expect(small.battery).toMatch(/Uses up to 3\.2 GB of memory while it works, 4\.8 GB for a moment on a very long text, and /);
    // A computer that holds the long text in what it already uses says only the one figure.
    const big = choiceFacts(mockInfo(mockSpecs, null).profiles.find((p) => p.preference === 'balanced')!);
    expect(big.battery).not.toMatch(/very long text/);
    expect(big.battery).toMatch(/^Uses up to [\d.]+ GB of memory, and /);
  });

  it('keeps every supported computer inside both shares', () => {
    // The preview's own computer and the 8 GB Mac: the preview's rules are short, so the Windows computers are checked in Rust.
    for (const specs of [mockSpecs, neo]) {
      for (const profile of mockInfo(specs, null).profiles) {
        expect(profile.longPeakMb).toBeLessThanOrEqual(profile.longBudgetMb);
        expect(profile.fits).toBe(true);
      }
    }
  });

  it('says what is true on a computer below the 8 GB it is built for, not that everything works', () => {
    // Where Flow's model runs, its memory is what a 4 GB computer is short of. (On Windows today the model does not run, so the
    // same PC holds what does run there; the Windows tests below say so.)
    const tiny: DeviceSpecs = { ...neo, memoryGb: 4 };
    const info = mockInfo(tiny, null);
    expect(info.profiles.every((p) => !p.fits)).toBe(true);
    const line = capabilityLine(info);
    expect(line).toBe('This Mac has less memory than I am built for, so I use the lightest open models. Short dictation and edits work as usual. A very long text can be slow, and I will say so if it is too long.');
    expect(line).not.toMatch(/everything still works/);
    expect(line).not.toMatch(EMOJI);
    expect(line).not.toContain(String.fromCharCode(8212));
  });
});

describe('on Windows, where Flow\'s own language model does not run yet (W16, W38)', () => {
  const info = mockInfo(windowsNoGpu, null);

  it('says in plain words that the model does not run, in place of the model it would pick', () => {
    expect(info.languageModelRuns).toBe(false);
    expect(capabilityLine(info)).toBe(NO_LANGUAGE_MODEL_LINE);
    expect(NO_LANGUAGE_MODEL_LINE).toContain('does not run on Windows yet');
    expect(modelStatusLine(info)).toBeNull();
    expect(modelStatusLine(mockInfo(windowsNoGpu, 'balanced', new Set(), ['qwen3-1.7b']))).toBeNull();
  });

  it('never offers the model: no choice names it, counts its memory, or downloads it', () => {
    const text = textOf(renderToStaticMarkup(<DeviceChoice info={info} value="battery" onChange={noop} labelledBy="q" />));
    expect(text).not.toMatch(/Qwen|qwen/);
    expect(text.match(/Speed\./g)).toHaveLength(3);
    for (const profile of info.profiles) {
      expect(profile.missing.map((m) => m.id)).not.toContain('qwen3-1.7b');
      expect(profile.missing.map((m) => m.id)).not.toContain('qwen3-4b-instruct-2507');
      // The speech model and the voices: what Windows downloads and runs.
      expect(profile.downloadMb).toBe(455 + 66);
      expect(profile.longPeakMb).toBe(profile.peakMb);
      expect(profile.fits).toBe(true);
      const facts = choiceFacts(profile, CONSUMERS, false);
      expect(facts.speed).toMatch(/^Spoken replies start quickly for /);
      expect(`${facts.speed} ${facts.battery} ${facts.download}`).not.toMatch(/Qwen|very long text/);
    }
  });

  it('says what is true on a PC below the 8 GB it is built for, and offers nothing that will not run', () => {
    // 4 GB: what runs on Windows (the speech model, the voices, the app) still fits, so the line is the plain one.
    const four = mockInfo({ ...windowsNoGpu, memoryGb: 4, cores: 2, graphics: 'none' }, null);
    expect(four.profiles.every((p) => p.fits)).toBe(true);
    expect(capabilityLine(four)).toBe(NO_LANGUAGE_MODEL_LINE);
    // 2 GB: too small even for speech. Said plainly; nothing is switched off and nothing more is offered.
    const two = mockInfo({ ...windowsNoGpu, memoryGb: 2, cores: 2, graphics: 'none' }, null);
    expect(two.profiles.every((p) => !p.fits)).toBe(true);
    expect(capabilityLine(two)).toBe(SMALL_WINDOWS_LINE);
    expect(SMALL_WINDOWS_LINE).toContain('does not run on Windows yet');
    expect(SMALL_WINDOWS_LINE).not.toMatch(/lightest (open )?models|very long text|everything works/i);
    for (const info of [four, two]) {
      expect(info.languageModelRuns).toBe(false);
      expect(modelStatusLine(info)).toBeNull();
      const text = textOf(renderToStaticMarkup(<DeviceChoice info={info} value="battery" onChange={noop} labelledBy="q" />));
      expect(text).not.toMatch(/Qwen|qwen|very long text/);
      for (const profile of info.profiles) {
        expect(profile.missing.every((m) => !m.id.startsWith('qwen'))).toBe(true);
        expect(profile.downloadMb).toBe(455 + 66);
      }
    }
  });

  it('keeps the words plain: no emoji, no em dash', () => {
    const text = textOf(renderToStaticMarkup(<DeviceChoice info={info} value="battery" onChange={noop} labelledBy="q" />)) + capabilityLine(info) + SMALL_WINDOWS_LINE;
    expect(text).not.toMatch(EMOJI);
    expect(text).not.toContain(String.fromCharCode(8212));
  });
});

describe('the setup step never blocks', () => {
  it('lets the person continue when the computer could not be read', () => {
    const html = renderToStaticMarkup(<DeviceStepBody info={null} problem="I could not read this computer." value={undefined} saving={false} failed={null} onPick={noop} onContinue={noop} />);
    const text = textOf(html);
    expect(text).toContain('I could not read this computer, so I will run as Balanced');
    expect(text).toContain('Continue with Balanced');
    expect(html).not.toMatch(/<button[^>]*\sdisabled(=|\s|>)/);
    expect(html).not.toContain('role="radio"');
    // The check can fail: a saving step does disable the button.
    expect(renderToStaticMarkup(<DeviceStepBody info={null} problem={null} value={undefined} saving failed={null} onPick={noop} onContinue={noop} />)).toMatch(/<button[^>]*\sdisabled(=|\s|>)/);
  });

  it('lets the person continue while it is still reading', () => {
    const html = renderToStaticMarkup(<DeviceStepBody info={null} problem={null} value={undefined} saving={false} failed={null} onPick={noop} onContinue={noop} />);
    expect(textOf(html)).toContain('Continue with Balanced');
    expect(html).not.toMatch(/<button[^>]*\sdisabled(=|\s|>)/);
  });

  it('shows the three choices when it could read, with the suggested one picked', () => {
    const info = mockInfo(mockSpecs, null);
    const html = renderToStaticMarkup(<DeviceStepBody info={info} problem={null} value={info.recommended} saving={false} failed={null} onPick={noop} onContinue={noop} />);
    expect(html.match(/role="radio"/g)).toHaveLength(3);
    expect(textOf(html)).toContain('Use Balanced and continue');
    expect(textOf(html)).toContain('This computer is on battery.');
  });

  it('gives up on a read that never answers', async () => {
    await expect(withTimeout(new Promise<never>(() => undefined), 20)).rejects.toThrow('timed out');
    await expect(withTimeout(Promise.resolve(3), 1000)).resolves.toBe(3);
  });
});

describe('the browser preview answers the setup', () => {
  it('starts as FlowShip was before the setup, then saves a choice, starts the download it needs, and tells the windows', async () => {
    const events: Array<[string, unknown]> = [];
    const mock = deviceMock(<K extends keyof DeviceEvents>(event: K, payload: DeviceEvents[K]) => void events.push([event, payload]));
    const first = await mock.info();
    expect(first.preference).toBeNull();
    expect(first.current.chosen).toBe(false);
    expect(first.running?.id).toBe('qwen3-4b-instruct-2507');
    // The Download button sends download: true; a choice alone downloads nothing (src/routes/main/device-install.test.tsx).
    const change = await mock.setPreference('battery', { download: true });
    expect(change.info.preference).toBe('battery');
    expect(change.info.current.chosen).toBe(true);
    expect(change.info.current.languageModel.id).toBe('qwen3-1.7b');
    expect(change.changed).toEqual(["Flow's on-device model", "Flow's voice"]);
    expect(change.downloading).toEqual(['qwen3-1.7b']);
    // The difference is fetched by the setup's one pass, not by a download of its own.
    expect(change.install?.phase).toBe('running');
    expect(change.install?.totalBytes).toBe(1_107_409_472);
    expect(change.info.running?.id).toBe('qwen3-4b-instruct-2507');
    expect(modelStatusLine(change.info)).toContain('Flow keeps using Helm');
    expect(events).toEqual([['device-profile', { animation: 'reduced' }]]);
    expect(changeWords('battery', change)).toBe("Set to Longest battery. I changed Flow's on-device model and Flow's voice. Downloading Tiller now, in one pass. Its progress is below.");
    expect((await mock.info()).preference).toBe('battery');
  });

  it('saves a choice without downloading when asked', async () => {
    const mock = deviceMock(noop);
    const change = await mock.setPreference('battery', { download: false });
    expect(change.downloading).toEqual([]);
    expect(change.info.downloading).toEqual([]);
    expect(change.install ?? null).toBeNull();
  });

  it('says what it left alone', () => {
    const info = mockInfo(mockSpecs, 'balanced');
    const kept = changeWords('balanced', { info, changed: [], kept: ["Flow's on-device model"], downloading: [] });
    expect(kept).toBe("Set to Balanced. I left Flow's on-device model as it is: it is your choice, or it was set before this choice existed.");
    expect(changeWords('quality', { info, changed: [], kept: [], downloading: [] })).toBe('Set to Best quality.');
  });
});

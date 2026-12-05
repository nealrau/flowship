import { describe, expect, it } from 'vitest';
import type { PermissionKind, PermissionStatus, Settings } from '@/bridge/types';
import { CONVERSATION, mockQuestion, WAKE_YES } from '@/bridge/areas/privacy';
import { actionFor, currentPermission, knowsFrom, needsRestart, passFinished, passGranted, permissionPass } from './permission-pass';
import { mockAnswer } from './chat-learn';
import { permissionsOk, stepFromRoute, STEPS, stepTitle } from './steps';

function status(granted: PermissionKind[]): PermissionStatus {
  const s = (k: PermissionKind) => (granted.includes(k) ? 'granted' : 'not-determined');
  return {
    microphone: s('microphone'),
    accessibility: s('accessibility'),
    inputMonitoring: s('inputMonitoring'),
    automation: s('automation'),
    screenRecording: s('screenRecording'),
    contacts: s('contacts'),
    fullDiskAccess: s('fullDiskAccess'),
    globeKeyAction: 'do-nothing',
  };
}

describe('onboarding steps', () => {
  it('asks every permission in one pass first, right after hello and the account choice, and downloads only after the device choice', () => {
    // Eight steps: the account step (sign in with Google, or continue free) sits between hello and the permissions.
    expect([...STEPS]).toEqual(['hello', 'account', 'permissions', 'key', 'device', 'chat', 'modes', 'ready']);
    expect(STEPS.indexOf('permissions')).toBe(2);
    expect(STEPS).toContain('device');
    // The device step holds the choice and then the one pass that downloads what it chose (the speech model and the
    // voices are lines of that pass), so no separate models step follows it.
    expect(STEPS as readonly string[]).not.toContain('models');
    expect(STEPS.indexOf('device')).toBeLessThan(STEPS.indexOf('chat'));
    expect(stepTitle('device', 'macos')).toBe('This Mac');
    expect(stepTitle('device', 'windows')).toBe('This PC');
  });

  it('names every step in lower case letters only, so the setup can remember it across restarts', () => {
    // system_onboarding_remember (src-tauri/src/commands.rs) keeps only names of 1 to 20 lower case letters.
    for (const step of STEPS) expect(step).toMatch(/^[a-z]{1,20}$/);
    expect(stepFromRoute('/onboarding/account')).toBe('account');
    expect(stepTitle('account', 'macos')).toBe('Account');
  });

  it('never blocks the setup on Screen Recording', () => {
    expect(permissionsOk(status(['microphone']), 'macos')).toBe(false);
    expect(permissionsOk(status(['microphone', 'accessibility']), 'macos')).toBe(true);
    expect(permissionsOk(status(['microphone']), 'windows')).toBe(true);
  });
});

describe('onboarding permission pass', () => {
  it('covers Microphone, Accessibility and Screen Recording, plus what Flow knows needs when it is on', () => {
    const none = { contacts: false, browser: false };
    const both = { contacts: true, browser: true };
    expect(permissionPass('macos', none).map((p) => p.kind)).toEqual(['microphone', 'accessibility', 'screenRecording']);
    expect(permissionPass('macos', both).map((p) => [p.kind, p.required])).toEqual([
      ['microphone', true],
      ['accessibility', true],
      ['screenRecording', false],
      ['contacts', false],
      ['fullDiskAccess', false],
    ]);
    // Each "What Flow knows" permission only with its own source.
    expect(permissionPass('macos', knowsFrom({ allowed: true, contacts: true, browser: false })).map((p) => p.kind)).toEqual(['microphone', 'accessibility', 'screenRecording', 'contacts']);
    expect(permissionPass('macos', knowsFrom({ allowed: false, contacts: true, browser: true })).map((p) => p.kind)).toHaveLength(3);
    expect(permissionPass('windows', both).map((p) => p.kind)).toEqual(['microphone']);
  });

  it('walks each permission in order and moves on by itself when one turns on', () => {
    const pass = permissionPass('macos', { contacts: false, browser: false });
    const none = new Set<PermissionKind>();
    expect(currentPermission(pass, status([]), none)?.kind).toBe('microphone');
    expect(currentPermission(pass, status(['microphone']), none)?.kind).toBe('accessibility');
    expect(currentPermission(pass, status(['microphone', 'accessibility']), none)?.kind).toBe('screenRecording');
    expect(passFinished(pass, status(['microphone', 'accessibility']), none)).toBe(false);
    expect(passFinished(pass, status(['microphone', 'accessibility', 'screenRecording']), none)).toBe(true);
    expect(passGranted(pass, status(['microphone', 'accessibility', 'screenRecording']))).toBe(true);
  });

  it('offers a restart when macOS has not applied Screen Recording yet', () => {
    expect(needsRestart('screenRecording', 'not-determined', true)).toBe(true);
    expect(needsRestart('screenRecording', 'not-determined', false)).toBe(false);
    expect(needsRestart('screenRecording', 'granted', true)).toBe(false);
    expect(needsRestart('accessibility', 'not-determined', true)).toBe(false);
    // Set aside, the setup goes on without it.
    const pass = permissionPass('macos', { contacts: false, browser: false });
    expect(passFinished(pass, status(['microphone', 'accessibility']), new Set(['screenRecording']))).toBe(true);
    expect(passGranted(pass, status(['microphone', 'accessibility']))).toBe(true);
  });

  it('lets a permission wait for later without stopping the pass', () => {
    const pass = permissionPass('macos', { contacts: false, browser: false });
    const later = new Set<PermissionKind>(['accessibility']);
    expect(currentPermission(pass, status(['microphone']), later)?.kind).toBe('screenRecording');
    expect(passFinished(pass, status(['microphone', 'screenRecording']), later)).toBe(true);
    expect(passGranted(pass, status(['microphone', 'screenRecording']))).toBe(false);
    expect(passFinished(pass, null, later)).toBe(false);
  });

  it('uses the system prompt first, then Settings', () => {
    expect(actionFor('microphone', 'not-determined', false)).toBe('allow');
    expect(actionFor('screenRecording', 'not-determined', true)).toBe('settings');
    expect(actionFor('accessibility', 'denied', false)).toBe('settings');
    expect(actionFor('fullDiskAccess', 'not-determined', false)).toBe('settings');
    expect(actionFor('contacts', 'restricted', false)).toBe('blocked');
  });
});

describe('onboarding interview (browser preview)', () => {
  it('asks the same questions in the same order as the app, ending with the wake word', () => {
    expect([...CONVERSATION]).toEqual(['name', 'people', 'words', 'apps', 'signoff', 'talk', 'wake']);
    expect(mockQuestion('words', 'Sam', '')?.prompt).toContain('Sam');
    const wake = mockQuestion('wake', '', 'Hey Flow');
    expect(wake?.kind).toBe('choice');
    expect(wake?.prompt).toContain('Hey Flow');
    expect(mockQuestion('model', '', '')).toBeNull();
  });

  it('says back what it took and can undo it', async () => {
    let saved: Partial<Settings> = {};
    const update = async (patch: Partial<Settings>) => {
      saved = { ...saved, ...patch };
    };
    const fake = {
      dictionary: { upsert: async (e: { term: string }) => ({ id: `d-${e.term}`, ...e }) },
      snippets: { upsert: async (s: { trigger: string; expansion: string }) => ({ id: 's-1', ...s }) },
    } as unknown as Parameters<typeof mockAnswer>[5];
    const settings = { displayName: '', wakeWord: 'Hey Flow', triggers: { listen: false, confirmHeard: false, bindings: [] } } as unknown as Settings;
    const name = await mockAnswer('name', "I'm Sam", null, settings, update, fake, null);
    expect(name.reaction).toBe('Nice to meet you, Sam.');
    expect(saved.displayName).toBe('Sam');
    const people = await mockAnswer('people', 'Ashlee, Priya, and my manager Siobhan', null, settings, update, fake, null);
    expect(people.learned.map((l) => l.detail)).toEqual(['Ashlee', 'Priya', 'Siobhan']);
    const wake = await mockAnswer('wake', WAKE_YES, null, settings, update, fake, null);
    expect(saved.triggers?.listen).toBe(true);
    expect(wake.learned[0]).toMatchObject({ kind: 'settings', previous: { triggers: { listen: false, confirmHeard: false, bindings: [] } } });
    const skipped = await mockAnswer('signoff', '   ', null, settings, update, fake, null);
    expect(skipped.learned).toEqual([]);
  });
});

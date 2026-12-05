// Settings, Keyboard, Shortcuts on Windows with Right Alt as the trigger (review of part B1): on layouts that type
// characters with Right Alt (AltGr), a bound key costs those characters, and the screen says so in one line.
//   pnpm --filter @flowship/desktop exec vitest run trigger-bindings
import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it } from 'vitest';
import { triggerDefaults } from '@/bridge/areas/triggers';
import type { PushKey, Settings } from '@/bridge/types';
import { ALTGR_NOTE, TriggerBindings, altGrNote } from './trigger-bindings';

const update = async () => undefined;
const saved = (pushKey: PushKey) => ({ pushKey, triggers: triggerDefaults }) as unknown as Settings;
const render = (pushKey: PushKey, windows: boolean) => renderToStaticMarkup(<TriggerBindings settings={saved(pushKey)} update={update} talk="Ctrl + Win" windows={windows} />);

describe('shortcuts: the AltGr line', () => {
  it('shows the line on Windows when the saved trigger is Right Alt', () => {
    expect(ALTGR_NOTE).toBe('On keyboards that type characters with Right Alt (AltGr), those characters are not typed while a key is bound. Choose another trigger if you use them.');
    expect(render('right-option', true)).toContain(ALTGR_NOTE);
  });

  it('shows nothing of it for the other triggers on Windows, or on a Mac', () => {
    for (const key of ['ctrl-win', 'right-command', 'f19', 'fn'] as PushKey[]) {
      expect(render(key, true)).not.toContain('AltGr');
    }
    expect(render('right-option', false)).not.toContain('AltGr');
    expect(altGrNote(true, undefined)).toBeNull();
  });

  it('never makes Right Alt the trigger on Windows: Ctrl + Win stays the one the screen offers', () => {
    const html = render('ctrl-win', true);
    expect(html).not.toContain('Right Alt');
    // Ctrl + Win is a modifier trigger: a second key works once it is added here.
    expect(html).toContain('a second key works only if you add it here');
  });
});

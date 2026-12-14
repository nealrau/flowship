import { describe, expect, it } from 'vitest';
import { add, assign, chordWords, DEFAULT_BINDINGS, effective, modifierStarts, remove, replaces, resetBindings, triggerDefaults, validate, type BindingSetting } from './triggers';

const fnOf = (list: readonly BindingSetting[], chord: string) => list.find((b) => b.chord === chord)?.function;
/** The defaults of 0.2.x, when fn + A asked Flow. */
const OLD_DEFAULTS: BindingSetting[] = [
  { chord: 'trigger', function: 'dictation', confirmed: false },
  { chord: 'trigger+a', function: 'assistant', confirmed: false },
];

describe('trigger bindings editor', () => {
  it('starts from the defaults: the trigger dictates, and no letter is taken', () => {
    expect(triggerDefaults.bindings.map((b) => [b.chord, b.function])).toEqual([['trigger', 'dictation']]);
    expect(triggerDefaults.listen).toBe(false);
    expect(triggerDefaults.confirmHeard).toBe(false);
    expect(validate(DEFAULT_BINDINGS)).toBeNull();
    expect(chordWords('trigger+a', 'fn')).toBe('fn + A');
    expect(chordWords('trigger', 'fn')).toBe('fn');
  });

  it('takes no default second key from Right Option or Right Command', () => {
    expect(effective(OLD_DEFAULTS, 'fn').map((b) => b.chord)).toEqual(['trigger', 'trigger+a']);
    expect(effective(OLD_DEFAULTS, 'f19').map((b) => b.chord)).toEqual(['trigger', 'trigger+a']);
    expect(effective(OLD_DEFAULTS, 'right-command').map((b) => b.chord)).toEqual(['trigger']);
    expect(effective(OLD_DEFAULTS, 'right-option').map((b) => b.chord)).toEqual(['trigger']);
    expect(effective(DEFAULT_BINDINGS, 'fn').map((b) => b.chord)).toEqual(['trigger']);
    // One the user adds on purpose works with them.
    const r = add(DEFAULT_BINDINGS, 'j', 'code');
    expect(r.ok && effective(r.bindings, 'right-command').map((b) => b.chord)).toEqual(['trigger', 'trigger+j']);
  });

  it('says what a key already does', () => {
    expect(replaces('fn', 'a')).toBe('moves the focus to the Dock');
    expect(replaces('fn', 'j')).toBeNull();
    expect(replaces('right-command', 'a')).toBe('selects all');
    expect(replaces('right-option', 'a')).toContain('special character');
    expect(replaces('f19', 'a')).toBeNull();
  });

  it('assigns a function to a chord', () => {
    const r = add(DEFAULT_BINDINGS, 'p', 'paste-last');
    expect(r.ok).toBe(true);
    if (!r.ok) return;
    expect(fnOf(r.bindings, 'trigger+p')).toBe('paste-last');
    expect(r.bindings.find((b) => b.chord === 'trigger+p')?.confirmed).toBe(true);
    const changed = assign(r.bindings, 'trigger+a', 'code');
    expect(changed.ok && fnOf(changed.bindings, 'trigger+a')).toBe('code');
    const moved = add(OLD_DEFAULTS, 'j', 'assistant');
    expect(moved.ok && fnOf(moved.bindings, 'trigger+a')).toBeUndefined();
    expect(moved.ok && fnOf(moved.bindings, 'trigger+j')).toBe('assistant');
  });

  it('refuses a conflict', () => {
    const r = add(OLD_DEFAULTS, 'A', 'code');
    expect(r.ok).toBe(false);
    if (!r.ok) expect(r.message).toContain('A already starts Flow.');
    expect(add(DEFAULT_BINDINGS, '!', 'code').ok).toBe(false);
    expect(assign(DEFAULT_BINDINGS, 'trigger', 'paste-last').ok).toBe(false);
    expect(remove(DEFAULT_BINDINGS, 'trigger').ok).toBe(false);
    expect(
      validate([
        { chord: 'trigger', function: 'dictation' },
        { chord: 'trigger+a', function: 'assistant' },
        { chord: 'trigger+a', function: 'code' },
      ]),
    ).toContain('already starts');
  });

  it('resets to the defaults', () => {
    const reset = resetBindings();
    expect(reset).toEqual(DEFAULT_BINDINGS);
    expect(reset).not.toBe(DEFAULT_BINDINGS);
    const removed = remove(OLD_DEFAULTS, 'trigger+a');
    expect(removed.ok && removed.bindings.map((b) => b.chord)).toEqual(['trigger']);
  });

  it('starts Agent mode with Control unless voice edits use it (flowship_core::bindings::modifier_function)', () => {
    expect(modifierStarts('control', 'option')).toBe('assistant');
    expect(modifierStarts('option', 'option')).toBe('voice-edit');
    expect(modifierStarts('control', 'off')).toBe('assistant');
    expect(modifierStarts('option', 'off')).toBeNull();
    expect(modifierStarts('control', 'control')).toBe('voice-edit');
    expect(modifierStarts('option', 'control')).toBeNull();
  });
});

// The emergency stop's rules on the page are the app's (crates/flowship-core/src/emergency.rs,
// src-tauri/src/settings/emergency.rs), read from the Rust source so the two never drift.
import { describe, expect, it } from 'vitest';
import core from '../../../../../crates/flowship-core/src/emergency.rs?raw';
import { EMERGENCY_KEYS, emergencyDefaults, emergencyFor, leastPresses, takenBy } from './emergency';

describe('the emergency stop', () => {
  it('offers the same keys, words and order as the app', () => {
    for (const k of EMERGENCY_KEYS) {
      expect(core).toContain(`=> "${k.value}",`);
      expect(core).toContain(`=> "${k.words}",`);
    }
    const order = [...core.split('pub const ALL')[1]!.split('];')[0]!.matchAll(/StopKey::(\w+)/g)].map((m) => m[1]!.replace(/(?<!^)([A-Z])/g, '-$1').toLowerCase());
    expect(order).toEqual(EMERGENCY_KEYS.map((k) => k.value));
    expect(core).toContain(`DEFAULT_TAPS: u8 = ${emergencyDefaults.presses};`);
  });

  it('never shares the dictation key and keeps the count in range', () => {
    expect(takenBy('fn')).toBeNull();
    expect(emergencyFor(emergencyDefaults, 'right-command').key).toBe('right-option');
    expect(emergencyFor({ ...emergencyDefaults, key: 'right-option' }, 'right-option').key).toBe('right-command');
    expect(emergencyFor({ on: true, key: 'escape', presses: 2 }, 'fn').presses).toBe(3);
    expect(emergencyFor({ on: true, key: 'right-shift', presses: 9 }, 'fn').presses).toBe(4);
    expect(leastPresses('right-shift')).toBe(2);
  });
});

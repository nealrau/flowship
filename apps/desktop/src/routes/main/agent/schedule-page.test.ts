import { describe, expect, it } from 'vitest';
import { scheduleMock } from '@/bridge/areas/schedule';
import { whenOf } from './schedule-page';

describe('the schedule form', () => {
  it('turns its fields into a rule', () => {
    expect(whenOf('once', '2026-12-19', '15:00')).toEqual({ kind: 'once', at: '2026-12-19T15:00' });
    expect(whenOf('once', '', '15:00')).toBeNull();
    expect(whenOf('daily', '', '')).toBeNull();
    expect(whenOf('weekdays', '', '09:00')).toEqual({ kind: 'weekly', days: [1, 2, 3, 4, 5], at: '09:00' });
    expect(whenOf('3', '', '07:30')).toEqual({ kind: 'weekly', days: [3], at: '07:30' });
  });

  it('tells the page after every change in the preview', async () => {
    const seen: number[] = [];
    const mock = scheduleMock((_, s) => seen.push(s.sessions.length));
    await mock.add('Read the news', { kind: 'weekly', days: [1], at: '09:00' }, 'cloud');
    await mock.remove('a');
    expect(seen).toEqual([4, 3]);
  });
});

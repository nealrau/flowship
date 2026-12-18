import { describe, expect, it } from 'vitest';
import { renderToStaticMarkup } from 'react-dom/server';
import { SAMPLE_NOTCH_SCREEN, SAMPLE_PLAIN_SCREEN, type NotchScreen } from '@/bridge/areas/ghost';
import { SAMPLE_ASK, type AskCard } from '@/bridge/areas/ask';
import { ASK_ROWS, askCardHeight, askKey, askKeyAction, letterOf } from '../ask';
import { NotchAsk } from './ask-card';
import { NotchController, type NotchPorts } from './controller';
import { emptyFeed, reduce, signalsOf } from './feed';
import { OPEN_BODY, layoutFor } from './geometry';
import { activityOf } from './machine';
import viewSource from './notch-view.tsx?raw';

const MBP16: NotchScreen = { x: 0, y: 0, width: 1728, height: 1117, notch: { x: 774, width: 180, height: 37.5 }, menuBar: 37.5 };
/** The biggest question the card can show: four choices, a reason, and the typed field. */
const BIGGEST: AskCard = { ...SAMPLE_ASK, options: ['One', 'Two', 'Three', 'Four'], why: 'A reason.', allowTyped: true };

describe("Flow's question keys", () => {
  it('pick A to D or 1 to 4 only for a choice that exists, and only while the field is empty', () => {
    expect([askKey('a', 3, true), askKey('B', 3, true), askKey('3', 3, true)]).toEqual([0, 1, 2]);
    expect(askKey('d', 3, true)).toBeNull();
    expect(askKey('4', 4, true)).toBe(3);
    expect(askKey('b', 3, false)).toBeNull();
    expect(askKey('Enter', 3, true)).toBeNull();
    expect([letterOf(0), letterOf(3)]).toEqual(['A', 'D']);
  });

  it('type into the field, send with Return, skip with Esc', () => {
    const card = { options: ['Work', 'Personal'], allowTyped: true };
    expect(askKeyAction('b', card, '')).toEqual({ kind: 'choose', index: 1 });
    expect(askKeyAction('2', card, '')).toEqual({ kind: 'choose', index: 1 });
    expect(askKeyAction('b', card, 'Bo')).toEqual({ kind: 'type' });
    expect(askKeyAction('x', card, '')).toEqual({ kind: 'type' });
    expect(askKeyAction('Enter', card, 'the shared one')).toEqual({ kind: 'send' });
    expect(askKeyAction('Enter', card, '  ')).toEqual({ kind: 'none' });
    expect(askKeyAction('Escape', card, 'half typed')).toEqual({ kind: 'skip' });
    // Command-A selects, it does not choose.
    expect(askKeyAction('a', card, '', true)).toEqual({ kind: 'none' });
    const choicesOnly = { options: ['Work', 'Personal'], allowTyped: false };
    expect(askKeyAction('x', choicesOnly, '')).toEqual({ kind: 'none' });
    expect(askKeyAction('Enter', choicesOnly, '')).toEqual({ kind: 'none' });
  });
});

describe("Flow's question on the notch", () => {
  it('fits the open panel under the camera on a 14-inch and a 16-inch MacBook Pro and on a plain display', () => {
    for (const screen of [SAMPLE_NOTCH_SCREEN, MBP16, SAMPLE_PLAIN_SCREEN]) {
      const panel = layoutFor(screen, { activity: 'working', open: true });
      // The body starts under the band beside the camera (notch-view.tsx: top band + 6, bottom padding 12).
      const top = panel.shape.top + panel.band + 6;
      if (screen.notch) expect(top).toBeGreaterThanOrEqual(screen.notch.height);
      const room = panel.shape.height - panel.band - 6 - 12;
      expect(room).toBe(OPEN_BODY - 18);
      expect(askCardHeight(BIGGEST)).toBeLessThanOrEqual(room);
      // Two choices to a row, each wide enough for a key cap and a short label, beside the 185 pt camera or not.
      expect((panel.shape.width - 32 - ASK_ROWS.gap) / 2).toBeGreaterThanOrEqual(200);
    }
    expect(askCardHeight({ options: ['A', 'B'], allowTyped: false, why: null })).toBe(ASK_ROWS.question + ASK_ROWS.option + ASK_ROWS.hint + 2 * ASK_ROWS.gap);
    // The view lays the panel body out with those numbers.
    expect(viewSource).toContain('style={{ top: band + 6 }}');
    expect(viewSource).toContain('px-4 pb-3');
  });

  it('shows the question, lettered choices in key caps, the typed field, and Tab to answer', () => {
    const html = renderToStaticMarkup(<NotchAsk card={SAMPLE_ASK} keysOpen={false} draft="" onDraft={() => {}} onAnswer={() => {}} open />);
    expect(html).toContain("Which one should I attach?");
    expect(html).toContain('data-notch-ask-choice="A"');
    expect(html).toContain('data-notch-ask-choice="C"');
    expect(html).not.toContain('data-notch-ask-choice="D"');
    expect(html).toContain('Type your own');
    expect(html).toContain('aria-label="Tab to answer"');
    expect(html).toContain(`height:${askCardHeight(SAMPLE_ASK)}px`);
    const open = renderToStaticMarkup(<NotchAsk card={SAMPLE_ASK} keysOpen draft="" onDraft={() => {}} onAnswer={() => {}} open />);
    expect(open).toContain('A to C to choose, Return sends, Esc skips');
    const noTyping = renderToStaticMarkup(<NotchAsk card={{ ...SAMPLE_ASK, allowTyped: false, keys: false }} keysOpen={false} draft="" onDraft={() => {}} onAnswer={() => {}} open />);
    expect(noTyping).not.toContain('Type your own');
    expect(noTyping).toContain('Click a choice');
  });

  it('keeps the card up as work does while a question waits, and goes once it is answered', () => {
    const asked = reduce(emptyFeed, { type: 'ask', card: SAMPLE_ASK });
    expect(asked.ask?.id).toBe(SAMPLE_ASK.id);
    expect(activityOf(signalsOf(asked))).toBe('working');
    expect(reduce(asked, { type: 'ask', card: null }).ask).toBeNull();
  });

  it('takes the keyboard on Tab the way the field does, never as Tell Flow, and gives it back', async () => {
    const calls: string[] = [];
    const p: NotchPorts = {
      typing: async (on, why) => {
        calls.push(`typing:${on}${why ? `:${why}` : ''}`);
        return true;
      },
      noteBegin: async () => {
        calls.push('noteBegin');
        return true;
      },
      noteEnd: async () => {
        calls.push('noteEnd');
      },
      ask: async () => {},
      note: async () => '',
      open: async (open) => {
        calls.push(`open:${open}`);
      },
    };
    const c = new NotchController(p, () => {});
    expect(await c.questionKeys()).toBe(true);
    expect(c.hover.open).toBe(true);
    expect(calls).toEqual(['open:true', 'typing:true']);
    expect(await c.questionKeys()).toBe(true);
    expect(calls).toHaveLength(2);
    await c.fieldDone('sent');
    expect(calls).toEqual(['open:true', 'typing:true', 'typing:false:sent']);
  });
});

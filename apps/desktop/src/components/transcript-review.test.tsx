/*
 * The review of ca48b14 and the live words (L45): the password field, the
 * compact fallback, the paste words, the fit in the window, the final text.
 */
import { afterEach, describe, expect, it, vi } from 'vitest';
import { renderToStaticMarkup } from 'react-dom/server';
import type { BubbleSnapshot } from '@/bridge/types';
import { advance, applyStages, applyText, createTranscript, keptText } from '@/lib/transcript';
import { finalText } from '@/routes/bubble';
import { BubbleBoundary, FALLBACK_LINE } from './bubble-boundary';
import { LIVE_LAYOUT, SpeechBubble, pasteKeys, showsTranscript } from './speech-bubble';
import { LINE_PX, MAX_LINES, TranscriptBox } from './transcript-box';
import routeSource from '../routes/bubble.tsx?raw';
import bubbleRs from '../../src-tauri/src/bubble.rs?raw';

function textOf(html: string): string {
  return html.replace(/<[^>]*>/g, ' ').replace(/&quot;/g, '"').replace(/\s+/g, ' ').trim();
}

const PASSWORD = 'That is a password field, so FlowShip did not type there.';

describe('a password field', () => {
  it('shows its line in the box at once and never a word', () => {
    const snapshot: BubbleSnapshot = { state: 'listening', live: true, secure: true, message: PASSWORD, partial: '' };
    expect(showsTranscript(snapshot)).toBe(true);
    const html = renderToStaticMarkup(
      <SpeechBubble snapshot={snapshot} renderTranscript={(text) => <TranscriptBox transcript={applyText(createTranscript(true), 'never shown', 0)} now={0} text={text} />} />,
    );
    expect(textOf(html)).toContain(PASSWORD);
    expect(html).not.toContain('never shown');
    expect(html).not.toContain('Your words show here.');
  });
});

describe('the compact fallback', () => {
  afterEach(() => {
    vi.restoreAllMocks();
  });

  it('a box that throws gives the compact popup, and one line is logged with no word', () => {
    const warn = vi.spyOn(console, 'warn').mockImplementation(() => undefined);
    const snapshot: BubbleSnapshot = { state: 'inserted', message: 'Inserted' };
    const compact = <SpeechBubble snapshot={snapshot} />;
    const boundary = new BubbleBoundary({ fallback: compact, children: <span>box</span> });
    // What React does when a child throws: the state from the error, then the logging.
    boundary.state = BubbleBoundary.getDerivedStateFromError();
    boundary.componentDidCatch(new Error('boom near boundary-canary-71 words'), { componentStack: '' });
    expect(renderToStaticMarkup(<>{boundary.render()}</>)).toBe(renderToStaticMarkup(compact));
    expect(warn).toHaveBeenCalledTimes(1);
    expect(warn).toHaveBeenCalledWith(FALLBACK_LINE);
    expect(JSON.stringify(warn.mock.calls)).not.toContain('boundary-canary-71');
    // Before an error it shows its children.
    expect(renderToStaticMarkup(<>{new BubbleBoundary({ fallback: compact, children: <span>box</span> }).render()}</>)).toBe('<span>box</span>');
  });

  it('wraps the box and the whole route, each falling back to the compact popup', () => {
    expect(routeSource.match(/<BubbleBoundary /g)).toHaveLength(2);
    expect(routeSource).toContain('fallback={compact}');
    expect(routeSource).toContain('snapshot={{ ...shown, live: false }}');
  });
});

describe('the paste shortcut', () => {
  it('is said in each system\'s own words', () => {
    expect(pasteKeys('Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 Edg/131.0')).toBe('Ctrl+V');
    expect(pasteKeys('Mozilla/5.0 (Macintosh; Intel Mac OS X 15_0) AppleWebKit/605.1.15')).toBe('⌘V');
  });
});

describe('the popup fits the live window', () => {
  const size = (name: string) => Number(new RegExp(`pub const ${name}: f64 = ([0-9.]+);`).exec(bubbleRs)?.[1]);

  it('the widest and the tallest state, with tail, shadow and padding, stay inside 440 by 200', () => {
    const width = size('LIVE_WIDTH');
    const height = size('LIVE_HEIGHT');
    expect([width, height]).toEqual([440, 200]);
    const L = LIVE_LAYOUT;
    // The widest: the fixed 400 px popup and its shadow.
    expect(L.width + L.shadow).toBeLessThanOrEqual(width);
    // The tallest: header, the three-line box, its padding, a footer of buttons, the frame, the tail, the shadow, and the page's own bottom padding.
    const tallest = L.header + LINE_PX * MAX_LINES + L.boxPad + L.footer + L.frame + L.tail + L.shadow + L.windowPad;
    expect(tallest).toBeLessThanOrEqual(height);
    // The layout uses the same width.
    const html = renderToStaticMarkup(<SpeechBubble snapshot={{ state: 'copied', live: true, message: 'x' }} renderTranscript={() => <span />} />);
    expect(html).toContain(`w-[${L.width}px]`);
  });
});

describe('live words, then the final text', () => {
  it('a revised live word is struck where it was, and what is left equals the text inserted', () => {
    let t = applyText(createTranscript(true), 'send it to mark', 0);
    t = advance(t, 1000);
    // A later live pass heard it better.
    t = advance(applyText(t, 'send it to Marcus', 1000), 2000);
    expect(t.words.map((w) => `${w.text}:${w.state}`)).toEqual(['send:shown', 'it:shown', 'to:shown', 'Marcus:shown']);
    // The final transcription and the cleanup.
    t = applyStages(t, ['send it to Marcus today', 'Send it to Marcus today.'], 3000);
    expect(keptText(t)).toBe('Send it to Marcus today.');
    expect(t.words.filter((w) => w.state === 'struck').map((w) => w.text)).toEqual(['send', 'today']);
  });

  it('says the final text once it is in', () => {
    expect(finalText({ state: 'inserted', transcript: [{ kind: 'heard', text: 'a' }, { kind: 'punctuation', text: 'A.' }] })).toBe('A.');
    expect(finalText({ state: 'listening', partial: 'a' })).toBeUndefined();
  });
});

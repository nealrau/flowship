// A tuning control names itself, says its value in words, and offers a reset
// only when it is away from its default (docs/voices.md).
//   pnpm --filter @flowship/desktop exec vitest run voice-settings
import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it } from 'vitest';
import { TuningSlider } from './voice-settings';

const noop = () => undefined;
const tag = (html: string, pattern: RegExp) => html.match(pattern)?.[0] ?? '';
const resetButton = (html: string) => tag(html, /<button[^>]*aria-label="Reset[^>]*>/);
const slider = (html: string) => tag(html, /<[a-z]+[^>]*role="slider"[^>]*>/);

describe('a tuning control', () => {
  it('at its default has nothing to reset', () => {
    const html = renderToStaticMarkup(<TuningSlider name="pitch" value={0} onChange={noop} onCommit={noop} />);
    expect(html).toContain('Pitch');
    expect(html).toContain('Its own pitch');
    expect(resetButton(html)).toContain(' disabled=""');
    expect(slider(html)).toContain('aria-valuetext="Its own pitch"');
  });

  it('away from its default says so and can be reset', () => {
    const html = renderToStaticMarkup(<TuningSlider name="expressiveness" value={0.9} onChange={noop} onCommit={noop} />);
    expect(html).toContain('80% livelier');
    expect(resetButton(html)).not.toContain(' disabled=""');
    expect(resetButton(html)).toContain('aria-label="Reset expressiveness to as the voice is"');
    expect(slider(html)).toContain('aria-valuemin="0"');
    expect(slider(html)).toContain('aria-valuemax="1"');
  });

  it('that a voice does not have is off, with the reason in its place', () => {
    const html = renderToStaticMarkup(<TuningSlider name="expressiveness" value={0.9} disabled note="Not for the Mac voice" onChange={noop} onCommit={noop} />);
    expect(html).toContain('Not for the Mac voice');
    expect(html).not.toContain('livelier');
    expect(resetButton(html)).toContain(' disabled=""');
    expect(slider(html)).toContain('aria-disabled="true"');
  });
});
